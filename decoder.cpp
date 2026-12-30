#include "decoder.h"
#include "seek_preview.h"
#include "h264_packet.h"
#include "playback_profile.h"
#include <algorithm>
#include <chrono>

extern "C"
{
#include <libavutil/cpu.h>
}

namespace
{
constexpr int k_short_queue_size = 2;

int software_threads(const AVCodecParameters &stream, AVRational rate)
{
    const bool h264 = stream.codec_id == AV_CODEC_ID_H264;
    const int64_t pixels = static_cast<int64_t>(stream.width) * stream.height;
    constexpr int k_uhd_pixels = 3840 * 2160;
    if ((h264 || stream.codec_id == AV_CODEC_ID_HEVC) && pixels > 0 && pixels <= k_uhd_pixels &&
        (stream.format == AV_PIX_FMT_YUV420P || stream.format == AV_PIX_FMT_YUV420P10LE) &&
        rate.num > 0 && rate.den > 0 && rate.num <= 30LL * rate.den)
    {
        const int limit = pixels <= 1920 * 1080 ? 4 : (h264 ? 6 : 8);
        return std::min(limit, av_cpu_count());
    }
    return h264 && pixels >= k_uhd_pixels ? std::min(8, av_cpu_count()) : 0;
}

// 裁掉目标之前的采样，使音频恰好从目标处开始。
void trim_audio_start(media_frame &frame, int64_t target, int skipped_samples)
{
    AVFrame *raw = frame.raw();
#if LIBAVUTIL_VERSION_MAJOR >= 57
    const int channels = raw->ch_layout.nb_channels;
#else
    const int channels = raw->channels;
#endif
    const auto format = static_cast<AVSampleFormat>(raw->format);
    const bool planar = av_sample_fmt_is_planar(format) != 0;
    const int planes = planar ? channels : 1;
    const ptrdiff_t offset = static_cast<ptrdiff_t>(skipped_samples) * av_get_bytes_per_sample(format) * (planar ? 1 : channels);
    for (int plane = 0; plane < planes; ++plane)
    {
        if (raw->extended_data != raw->data && plane < AV_NUM_DATA_POINTERS)
        {
            raw->data[plane] += offset;
        }
        raw->extended_data[plane] += offset;
    }
    raw->nb_samples -= skipped_samples;
    frame.set_timestamp(target);
}
}  // namespace

decoder::~decoder()
{
    LOG_INFO("decoder destroying name {}", name_);
    stop();
    close_codec_context();
    if (codec_par_ != nullptr)
    {
        avcodec_parameters_free(&codec_par_);
    }
}

void decoder::stop()
{
    std::lock_guard<std::mutex> lock(target_mutex_);
    aborted_.store(true);
    target_changed_.notify_one();
}

AVPixelFormat decoder::get_hw_format(AVCodecContext *ctx, const AVPixelFormat *pix_fmts)
{
    auto *self = static_cast<decoder *>(ctx->opaque);
    if (self == nullptr)
    {
        return AV_PIX_FMT_NONE;
    }

    for (const AVPixelFormat *fmt = pix_fmts; *fmt != AV_PIX_FMT_NONE; ++fmt)
    {
        if (*fmt == self->hw_pix_fmt_)
        {
            if (*fmt == AV_PIX_FMT_CUDA && ctx->codec_id == AV_CODEC_ID_H264)
            {
                limit_nvdec_surfaces(ctx);
            }
            return *fmt;
        }
    }

    // 不能就地改用软件格式：硬件解码的上下文只有一个线程，高分辨率影片会跟不上。
    LOG_WARN("decoder hardware pixel format not offered by codec name {}", self->name_);
    self->hw_rejected_ = true;
    return AV_PIX_FMT_NONE;
}

void decoder::close_codec_context()
{
    downloads_.reset();
    cuda_frames_.reset();
    if (codec_ctx_ != nullptr)
    {
        avcodec_free_context(&codec_ctx_);
    }
    session_.reset();
    hw_pix_fmt_ = AV_PIX_FMT_NONE;
    hw_device_type_ = AV_HWDEVICE_TYPE_NONE;
    hw_rejected_ = false;
    using_hw_decode_ = false;
    tracks_serial_ = flush_pending_ = drained_ = false;
}

nvdec_session decoder::take_device()
{
    if (!tracks_serial_ || !cuda_frames_.in_use() || !cuda_output_.load())
    {
        return {};
    }
    session_.open(codec_ctx_->hw_device_ctx);
    return std::move(session_);
}

bool decoder::open_codec_context(bool try_hardware, nvdec_session *previous)
{
    close_codec_context();

    if (codec_par_ == nullptr)
    {
        return false;
    }

    const AVCodec *codec = avcodec_find_decoder(codec_par_->codec_id);
    if (codec == nullptr)
    {
        LOG_ERROR("decoder find decoder failed name {}", name_);
        return false;
    }

    if (try_hardware && video_decoder_)
    {
        for (int index = 0;; ++index)
        {
            const AVCodecHWConfig *config = avcodec_get_hw_config(codec, index);
            if (config == nullptr)
            {
                break;
            }

            if ((config->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX) == 0)
            {
                continue;
            }

            AVBufferRef *device_ctx = config->device_type == AV_HWDEVICE_TYPE_CUDA && previous ? previous->device_ref() : nullptr;
            const bool reuse = device_ctx != nullptr;
            if (!reuse && av_hwdevice_ctx_create(&device_ctx, config->device_type, nullptr, nullptr, 0) < 0)
            {
                continue;
            }

            AVCodecContext *context = avcodec_alloc_context3(codec);
            if (context == nullptr)
            {
                av_buffer_unref(&device_ctx);
                continue;
            }

            if (avcodec_parameters_to_context(context, codec_par_) < 0)
            {
                avcodec_free_context(&context);
                av_buffer_unref(&device_ctx);
                continue;
            }

            hw_pix_fmt_ = config->pix_fmt;
            hw_device_type_ = config->device_type;
            context->pkt_timebase = time_base_;
            context->opaque = this;
            context->get_format = get_hw_format;
            context->hw_device_ctx = av_buffer_ref(device_ctx);
            if (context->hw_device_ctx == nullptr)
            {
                avcodec_free_context(&context);
                av_buffer_unref(&device_ctx);
                continue;
            }

            const bool tracks_serial = config->device_type == AV_HWDEVICE_TYPE_CUDA && codec->id == AV_CODEC_ID_H264;
#ifdef AV_CODEC_FLAG_COPY_OPAQUE
            if (tracks_serial)
            {
                context->flags |= AV_CODEC_FLAG_COPY_OPAQUE;
            }
#endif

            if (avcodec_open2(context, codec, nullptr) >= 0)
            {
                if (reuse)
                {
                    session_ = std::move(*previous);
                }
                codec_ctx_ = context;
                using_hw_decode_ = true;
                tracks_serial_ = tracks_serial;
                LOG_INFO("decoder hardware decode enabled name {} device {}", name_, av_hwdevice_get_type_name(config->device_type));
                av_buffer_unref(&device_ctx);
                return true;
            }

            avcodec_free_context(&context);
            av_buffer_unref(&device_ctx);
        }

        LOG_WARN("decoder hardware decode unavailable, falling back to software name {}", name_);
    }

    codec_ctx_ = avcodec_alloc_context3(codec);
    if (codec_ctx_ == nullptr)
    {
        LOG_ERROR("decoder alloc context failed name {}", name_);
        return false;
    }

    if (avcodec_parameters_to_context(codec_ctx_, codec_par_) < 0)
    {
        LOG_ERROR("decoder parameters to context failed name {}", name_);
        close_codec_context();
        return false;
    }

    codec_ctx_->pkt_timebase = time_base_;
    codec_ctx_->thread_count = software_threads(*codec_par_, frame_rate_);
    if (avcodec_open2(codec_ctx_, codec, nullptr) < 0)
    {
        LOG_ERROR("decoder avcodec open2 failed name {}", name_);
        close_codec_context();
        return false;
    }

    LOG_INFO("decoder software decode enabled name {} threads {}", name_, codec_ctx_->thread_count);
    return true;
}

void decoder::switch_stream(const media_packet &packet)
{
    stream_index_ = packet.raw()->stream_index;
    LOG_INFO("decoder switching stream name {} index {}", name_, stream_index_);
    if (avcodec_parameters_copy(codec_par_, packet.codec_par()) < 0 || !open_codec_context(false))
    {
        close_codec_context();
        LOG_ERROR("decoder switch stream failed name {} index {}", name_, stream_index_);
    }
}

bool decoder::reopen_software_decoder()
{
    if (!using_hw_decode_)
    {
        return false;
    }

    LOG_WARN("decoder switching to software fallback name {}", name_);
    return open_codec_context(false);
}

bool decoder::open(const AVCodecParameters *par,
                   safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                   safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                   const std::string &name,
                   bool try_hardware_decode,
                   AVRational time_base,
                   AVRational frame_rate,
                   nvdec_session *previous)
{
    packet_queue_ = packet_queue;
    frame_queue_ = frame_queue;
    name_ = name;
    time_base_ = time_base;
    frame_rate_ = frame_rate;
    video_decoder_ = (par != nullptr && par->codec_type == AVMEDIA_TYPE_VIDEO);

    if (par == nullptr)
    {
        return false;
    }
    LOG_INFO("decoder opening name {} codec id {}", name, avcodec_get_name(par->codec_id));

    if (codec_par_ == nullptr)
    {
        codec_par_ = avcodec_parameters_alloc();
    }
    if (codec_par_ == nullptr || avcodec_parameters_copy(codec_par_, par) < 0)
    {
        LOG_ERROR("decoder copy codec parameters failed name {}", name);
        return false;
    }

    if (!open_codec_context(video_decoder_ && try_hardware_decode, previous))
    {
        return false;
    }
    LOG_INFO("decoder open success name {}", name);
    return true;
}

int64_t decoder::discard_target(std::optional<double> seconds) const
{
    if (!seconds.has_value() || time_base_.num <= 0)
    {
        return AV_NOPTS_VALUE;
    }
    return av_rescale_q(static_cast<int64_t>(*seconds * AV_TIME_BASE), AV_TIME_BASE_Q, time_base_);
}

// 断裂前的声音全被丢弃时，音频输出看不到断裂，会当作真实空洞一直静音，因此在这里接上。
// 画面从断裂处或目标处接着播放，两者取后，声音再加上推后的时间才能与它对齐。
int64_t decoder::bridge_time_break(int64_t timestamp, int64_t target)
{
    timestamp -= break_offset_;
    if (discarded_end_ == AV_NOPTS_VALUE)
    {
        return timestamp;
    }
    const auto ticks = [this](double seconds) { return static_cast<int64_t>(seconds / av_q2d(time_base_)); };
    const int64_t resumed = target + audio_shift_;
    const bool forward = timestamp > target + ticks(k_max_gap_seconds);
    const bool backward = timestamp < discarded_end_ - ticks(k_max_overlap_seconds) && resumed <= discarded_end_;
    if (!forward && !backward)
    {
        return timestamp;
    }
    const int64_t position = std::max(discarded_end_, resumed);
    break_offset_ += timestamp - position;
    return position;
}

bool decoder::precedes_target(media_frame &frame, int64_t target)
{
    int64_t timestamp = frame.timestamp();
    const int sample_rate = frame.raw()->sample_rate;
    if (timestamp == AV_NOPTS_VALUE)
    {
        return false;
    }
    if (video_decoder_ || sample_rate <= 0)
    {
        return timestamp < target;
    }

    timestamp = bridge_time_break(timestamp, target);
    frame.set_timestamp(timestamp);
    if (timestamp >= target)
    {
        return false;
    }
    const AVRational sample_time{1, sample_rate};
    const int64_t skipped_samples = av_rescale_q(target - timestamp, time_base_, sample_time);
    if (skipped_samples >= frame.raw()->nb_samples)
    {
        discarded_end_ = timestamp + av_rescale_q(frame.raw()->nb_samples, sample_time, time_base_);
        return true;
    }
    trim_audio_start(frame, target, static_cast<int>(skipped_samples));
    return false;
}

std::shared_ptr<media_frame> decoder::output_frame(const std::shared_ptr<media_frame> &frame)
{
    const AVFrame *src = frame->raw();
    if (src->hw_frames_ctx == nullptr)
    {
        return frame;
    }
    if (cuda_output_.load() && is_cuda_nv12(src))
    {
        if (auto copied = cuda_frames_.copy(src, downloads_))
        {
            return copied;
        }
        LOG_WARN("decoder CUDA frame copy failed, using host transfer name {}", name_);
        cuda_output_.store(false);
    }
    if (!cuda_output_.load())
    {
        // 改走主存后不再需要这些显存，留给解码器重建使用。
        cuda_frames_.reset();
        session_.reset();
    }
    return downloads_.download(src);
}

void decoder::flush_codec()
{
    if (codec_ctx_->codec_id == AV_CODEC_ID_H264 && cuda_frames_.in_use())
    {
        session_.open(codec_ctx_->hw_device_ctx);
    }
    avcodec_flush_buffers(codec_ctx_);
    flush_pending_ = drained_ = false;
}

// 清空 H.264 会重建 NVDEC 解码器，4K 约需 40 至 50 毫秒。
void decoder::begin_flush()
{
    if (!tracks_serial_ || drained_)
    {
        flush_codec();
        return;
    }
    // 取完已解码的旧画面，否则下一个包可能送不进去。
    media_frame stale;
    int ret = 0;
    while (ret >= 0)
    {
        ret = avcodec_receive_frame(codec_ctx_, stale.raw());
    }
    if (ret != AVERROR(EAGAIN))
    {
        flush_codec();
        return;
    }
    flush_pending_ = true;
}

// IDR 不引用旧画面，可以直接接着解码，仍在排序的旧画面随后按序号丢弃。
void decoder::finish_flush(const AVPacket *packet)
{
    if (flush_pending_ && (packet == nullptr || !starts_with_idr(*packet, codec_ctx_->extradata, codec_ctx_->extradata_size)))
    {
        flush_codec();
    }
    flush_pending_ = false;
}

void decoder::mark_packet(AVPacket *packet, int serial)
{
    if (!tracks_serial_)
    {
        return;
    }
#ifdef AV_CODEC_FLAG_COPY_OPAQUE
    packet->opaque = reinterpret_cast<void *>(static_cast<intptr_t>(serial));
#else
    (void)packet;
    codec_ctx_->reordered_opaque = serial;
#endif
}

bool decoder::is_stale(const AVFrame *frame, int serial) const
{
#ifdef AV_CODEC_FLAG_COPY_OPAQUE
    return tracks_serial_ && reinterpret_cast<intptr_t>(frame->opaque) != serial;
#else
    return tracks_serial_ && frame->reordered_opaque != serial;
#endif
}

void decoder::mark_reached(int serial)
{
    if (video_decoder_)
    {
        std::lock_guard<std::mutex> lock(target_mutex_);
        reached_serial_ = serial;
        target_changed_.notify_one();
    }
}

void decoder::wait_for_video(int serial) const
{
    if (video_ == nullptr)
    {
        return;
    }
    std::unique_lock<std::mutex> lock(video_->target_mutex_);
    while (!aborted_.load() && !video_->aborted_.load() && packet_queue_->serial() == serial && video_->reached_serial_ != serial)
    {
        // 音频包积压到上限会堵住解复用，此时视频若仍缺包就到不了目标，只能先放行音频。
        if (packet_queue_->size() >= k_max_audio_backlog && video_->packet_queue_->empty())
        {
            return;
        }
        // 正常由视频出画或停止唤醒。仅换序号和队列积压需要超时复查。
        video_->target_changed_.wait_for(lock, std::chrono::milliseconds(20));
    }
}

void decoder::run()
{
    if (codec_ctx_ == nullptr || packet_queue_ == nullptr)
    {
        LOG_WARN("decoder run called with invalid state name {}", name_);
        return;
    }

    LOG_INFO("decoder loop started name {}", name_);

    std::shared_ptr<media_packet> pkt;
    int current_serial = 0;
    int64_t discard_until = AV_NOPTS_VALUE;
    int64_t latest_preroll_pts = AV_NOPTS_VALUE;
    std::shared_ptr<seek_preview> preview;
    playback_profile preroll_timer;
    // 目标之前的最后一帧视频：它在目标时刻仍在显示，片尾之后也只有它可用。
    std::shared_ptr<media_frame> held_frame;

    const size_t host_capacity = frame_queue_ ? frame_queue_->capacity() : 0;
    bool short_queue = false;
    const auto enqueue = [&](const std::shared_ptr<media_frame> &frame, bool early = false)
    {
        // 显存暂时占满时单帧借道主存，仍沿用显存队列的预读量。
        const bool limit = early || cuda_frames_.in_use();
        if (short_queue != limit)
        {
            short_queue = limit;
            frame_queue_->set_capacity(limit ? std::min<size_t>(k_short_queue_size, host_capacity) : host_capacity);
        }
        frame->set_serial(current_serial);
        return frame_queue_->push(frame);
    };

    const auto close_preview = [&]()
    {
        if (!preview)
        {
            return false;
        }
        preview->close();
        const bool sent = preview->sent();
        preview.reset();
        if (sent)
        {
            held_frame.reset();
        }
        return sent;
    };

    const auto push_held_frame = [&]()
    {
        auto frame = held_frame != nullptr ? output_frame(held_frame) : nullptr;
        held_frame.reset();
        if (frame == nullptr || frame_queue_ == nullptr)
        {
            return;
        }
        frame->retime(discard_until);
        enqueue(frame);
    };

    while (!aborted_.load() && packet_queue_->pop(pkt))
    {
        if (pkt != nullptr)
        {
            current_serial = pkt->serial();
        }
        if (current_serial != packet_queue_->serial())
        {
            continue;
        }

        if (pkt != nullptr && pkt->flush())
        {
            LOG_INFO("decoder received flush packet flushing buffers name {}", name_);
            held_frame.reset();
            if (pkt->codec_par() != nullptr && pkt->raw()->stream_index != stream_index_)
            {
                switch_stream(*pkt);
            }
            else if (codec_ctx_ != nullptr)
            {
                begin_flush();
            }
            preroll_timer = playback_profile{};
            close_preview();
            preview = pkt->take_preview();
            discard_until = discard_target(pkt->seek_target());
            latest_preroll_pts = AV_NOPTS_VALUE;
            audio_shift_ = discard_until != AV_NOPTS_VALUE ? static_cast<int64_t>(pkt->audio_shift() / av_q2d(time_base_)) : 0;
            discarded_end_ = AV_NOPTS_VALUE;
            break_offset_ = 0;
            if (discard_until == AV_NOPTS_VALUE)
            {
                mark_reached(current_serial);
            }
            if (frame_queue_ != nullptr)
            {
                frame_queue_->clear();
                auto flush_frame = media_frame::create_flush();
                flush_frame->set_serial(current_serial);
                frame_queue_->push(flush_frame);
                if (preview && discard_until != AV_NOPTS_VALUE)
                {
                    preview->on_first(discard_until, [this, serial = current_serial](std::shared_ptr<media_frame> first)
                    {
                        if (packet_queue_->serial() != serial || aborted_.load())
                        {
                            return false;
                        }
                        first->set_serial(serial);
                        // 暂停队列可能还留着刷新标记，仅首帧允许跟在标记后，无需等待硬解输出。
                        if (!frame_queue_->push(first, true))
                        {
                            return false;
                        }
                        mark_reached(serial);
                        LOG_INFO("presenting seek preview at {}", first->timestamp());
                        return true;
                    });
                    while (auto next = preview->wait_step())
                    {
                        if (next->timestamp() <= discard_until || current_serial != packet_queue_->serial() || !enqueue(next, true))
                        {
                            break;
                        }
                        discard_until = next->timestamp();
                    }
                }
            }
            continue;
        }

        AVPacket *raw_pkt = (pkt != nullptr) ? pkt->raw() : nullptr;
        bool frame_emitted_for_packet = false;

        if (codec_ctx_ == nullptr && raw_pkt != nullptr)
        {
            // 换到的流无法解码，按无声继续播放。
            continue;
        }
        if (codec_ctx_ != nullptr)
        {
            finish_flush(raw_pkt);
            drained_ = raw_pkt == nullptr;
            if (raw_pkt != nullptr)
            {
                mark_packet(raw_pkt, current_serial);
            }
        }
        const bool preroll = discard_until != AV_NOPTS_VALUE && raw_pkt && raw_pkt->pts != AV_NOPTS_VALUE &&
                             raw_pkt->pts <= discard_until && codec_ctx_->codec_id == AV_CODEC_ID_H264;
        // H.264 按解码顺序送包。只有已送入更接近目标的画面时，才可跳过更早的非参考帧。
        const bool skip_nonref = preroll && raw_pkt->pts < latest_preroll_pts;
        if (skip_nonref)
        {
            codec_ctx_->skip_frame = AVDISCARD_NONREF;
        }
        int ret = codec_ctx_ != nullptr ? avcodec_send_packet(codec_ctx_, raw_pkt) : AVERROR_EOF;
        if (skip_nonref)
        {
            codec_ctx_->skip_frame = AVDISCARD_DEFAULT;
        }
        if (preroll && ret >= 0)
        {
            latest_preroll_pts = std::max(latest_preroll_pts, raw_pkt->pts);
        }
        if ((ret < 0 || hw_rejected_) && raw_pkt != nullptr && using_hw_decode_ && reopen_software_decoder())
        {
            ret = avcodec_send_packet(codec_ctx_, raw_pkt);
        }
        if (ret < 0)
        {
            LOG_ERROR("decoder avcodec send packet failed code {} name {}", ret, name_);
            if (raw_pkt != nullptr)
            {
                continue;
            }
        }

        while (ret >= 0)
        {
            auto frame = std::make_shared<media_frame>();
            ret = avcodec_receive_frame(codec_ctx_, frame->raw());
            if (aborted_.load() || current_serial != packet_queue_->serial())
            {
                break;
            }

            const bool rejected = hw_rejected_ && raw_pkt != nullptr && !frame_emitted_for_packet;
            if (!rejected && (ret == AVERROR(EAGAIN) || ret == AVERROR_EOF))
            {
                break;
            }
            if (ret < 0)
            {
                if (raw_pkt != nullptr && using_hw_decode_ && !frame_emitted_for_packet && reopen_software_decoder())
                {
                    ret = avcodec_send_packet(codec_ctx_, raw_pkt);
                    if (ret < 0)
                    {
                        LOG_ERROR("decoder avcodec resend packet failed after fallback code {} name {}", ret, name_);
                        break;
                    }
                    continue;
                }

                LOG_ERROR("decoder avcodec receive frame failed code {} name {}", ret, name_);
                if (raw_pkt == nullptr)
                {
                    // 多线程解码时后面仍有排队的帧，坏帧不能让排空提前结束。
                    ret = 0;
                    continue;
                }
                break;
            }

            if (is_stale(frame->raw(), current_serial))
            {
                continue;
            }

            if (preview && preview->sent() && frame->timestamp() != AV_NOPTS_VALUE && frame->timestamp() < discard_until && !frame_queue_->full())
            {
                if (auto next = preview->take(); next && next->timestamp() > discard_until)
                {
                    discard_until = next->timestamp();
                    enqueue(next, true);
                }
            }
            if (discard_until != AV_NOPTS_VALUE && precedes_target(*frame, discard_until))
            {
                frame_emitted_for_packet = true;
                if (video_decoder_ && (!preview || !preview->sent()))
                {
                    held_frame = frame;
                }
                continue;
            }

            if (discard_until != AV_NOPTS_VALUE)
            {
                if (video_decoder_)
                {
                    preroll_timer.record("video_catchup");
                }
                const bool preview_sent = close_preview();
                mark_reached(current_serial);
                wait_for_video(current_serial);
                const bool exact = frame->timestamp() == discard_until;
                if (exact)
                {
                    held_frame.reset();
                }
                push_held_frame();
                discard_until = AV_NOPTS_VALUE;
                if (preview_sent && exact)
                {
                    continue;
                }
            }

            if (using_hw_decode_ && frame->raw()->format == hw_pix_fmt_)
            {
                if (frame_queue_ != nullptr && !frame_queue_->wait_for_space())
                {
                    break;
                }
                auto output = output_frame(frame);
                if (output == nullptr)
                {
                    if (raw_pkt != nullptr && !frame_emitted_for_packet && reopen_software_decoder())
                    {
                        ret = avcodec_send_packet(codec_ctx_, raw_pkt);
                        if (ret < 0)
                        {
                            LOG_ERROR("decoder avcodec resend packet failed after transfer fallback code {} name {}", ret, name_);
                            break;
                        }
                        continue;
                    }

                    LOG_ERROR("decoder hardware frame transfer failed name {}", name_);
                    if (using_hw_decode_)
                    {
                        reopen_software_decoder();
                    }
                    break;
                }

                frame = output;
            }

            frame_emitted_for_packet = true;
            if (frame_queue_ && !enqueue(frame) && aborted_.load())
            {
                LOG_INFO("decoder frame queue push failed exiting name {}", name_);
                goto end_loop;
            }
        }

        if (raw_pkt == nullptr && !aborted_.load() && current_serial == packet_queue_->serial())
        {
            close_preview();
            LOG_INFO("decoder finished draining, waiting for next command name {}", name_);
            if (discard_until != AV_NOPTS_VALUE)
            {
                mark_reached(current_serial);
                push_held_frame();
                discard_until = AV_NOPTS_VALUE;
            }
            if (frame_queue_ != nullptr)
            {
                auto eof_frame = media_frame::create_eof();
                eof_frame->set_serial(current_serial);
                frame_queue_->push(eof_frame);
            }
        }
    }

end_loop:
    close_preview();
    LOG_INFO("decoder loop ending name {}", name_);
    if (frame_queue_ != nullptr)
    {
        frame_queue_->push(nullptr);
    }
}
