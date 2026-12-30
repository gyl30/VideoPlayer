#include <algorithm>
#include <chrono>
#include "sdl_audio_backend.h"
#include "log.h"
#include "scoped_exit.h"

extern "C"
{
#include <libavfilter/buffersink.h>
#include <libavfilter/buffersrc.h>
#include <libavutil/channel_layout.h>
#include <libavutil/error.h>
#include <libavutil/mem.h>
}

namespace
{
double frame_pts_seconds(const AVFrame *frame, AVRational time_base) { return static_cast<double>(frame->pts) * av_q2d(time_base); }

constexpr double k_rate_epsilon = 0.0001;
// 小于此值的时间戳误差视为容器精度或编码抖动，平滑修正而不插入静音。
constexpr double k_gap_seconds = 0.1;
constexpr double k_timestamp_correction_ratio = 0.1;
constexpr double k_silence_tolerance_seconds = 0.02;
constexpr std::chrono::milliseconds k_starvation_poll_interval(5);
constexpr int k_max_starved_polls = 4;
// 更多声道没有公认的默认布局。
constexpr int k_max_default_layout_channels = 8;

double normalize_playback_rate(double rate)
{
    if (rate < 0.5)
    {
        return 0.5;
    }
    if (rate > 2.0)
    {
        return 2.0;
    }
    return rate;
}

void mix_samples(const uint8_t *source, int bytes, float gain, uint8_t *target)
{
    constexpr float full_scale = 32767.0F;
    // 放大后超过此值的部分平滑压到满幅以内，直接截断会有爆音。
    constexpr float knee = 0.8F;
    const auto *input = reinterpret_cast<const int16_t *>(source);
    std::transform(input,
                   input + (bytes / static_cast<int>(sizeof(int16_t))),
                   reinterpret_cast<int16_t *>(target),
                   [gain](int16_t sample)
                   {
                       float level = std::max(static_cast<float>(sample) / full_scale, -1.0F) * gain;
                       if (const float loudness = std::abs(level); gain > 1.0F && loudness > knee)
                       {
                           level = std::copysign(knee + ((1.0F - knee) * std::tanh((loudness - knee) / (1.0F - knee))), level);
                       }
                       return static_cast<int16_t>(std::lround(level * full_scale));
                   });
}

struct audio_source_format
{
    std::string buffer_args;
    int channels = 0;
    bool has_layout = false;
};

audio_source_format describe_source(const AVFrame *frame, AVRational time_base)
{
    audio_source_format format;
    std::string layout_args;
#if LIBAVUTIL_VERSION_MAJOR >= 57
    format.channels = frame->ch_layout.nb_channels;
    AVChannelLayout layout{};
    if (frame->ch_layout.order == AV_CHANNEL_ORDER_UNSPEC && format.channels <= k_max_default_layout_channels)
    {
        av_channel_layout_default(&layout, format.channels);
    }
    else
    {
        av_channel_layout_copy(&layout, &frame->ch_layout);
    }
    format.has_layout = layout.order != AV_CHANNEL_ORDER_UNSPEC;
    char description[256] = {0};
    av_channel_layout_describe(&layout, description, sizeof(description));
    av_channel_layout_uninit(&layout);
    layout_args = std::string(":channel_layout=") + description;
#else
    format.channels = frame->channels;
    uint64_t layout = frame->channel_layout;
    if (layout == 0 && format.channels <= k_max_default_layout_channels)
    {
        layout = static_cast<uint64_t>(av_get_default_channel_layout(format.channels));
    }
    format.has_layout = layout != 0;
    layout_args = ":channels=" + std::to_string(format.channels);
    if (format.has_layout)
    {
        layout_args += ":channel_layout=" + std::to_string(layout);
    }
#endif

    format.buffer_args = "time_base=" + std::to_string(time_base.num) + "/" + std::to_string(time_base.den) +
                         ":sample_rate=" + std::to_string(frame->sample_rate) + ":sample_fmt=" + std::to_string(frame->format) + layout_args;
    return format;
}

// 按声道序号下混，不依赖布局：中置与低音两侧都给，其余奇偶分到左右；“<”让 pan 归一化增益以免削波。
std::string downmix_filter(int channels)
{
    std::string left;
    std::string right;
    for (int channel = 0; channel < channels; ++channel)
    {
        const std::string term = "+c" + std::to_string(channel);
        const bool center = channel == 2 || channel == 3;
        if (center || channel % 2 == 0)
        {
            left += term;
        }
        if (center || channel % 2 == 1)
        {
            right += term;
        }
    }
    return "pan=stereo|c0<" + left.substr(1) + "|c1<" + right.substr(1) + ",";
}
}    // namespace

sdl_audio_backend::~sdl_audio_backend()
{
    LOG_INFO("sdl audio backend destroying");
    close();
}

bool sdl_audio_backend::init(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                             safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                             AVRational tb,
                             av_clock *clk)
{
    LOG_INFO("sdl audio backend initializing");
    if (audio_dev_ != 0 && SDL_GetAudioDeviceStatus(audio_dev_) == SDL_AUDIO_STOPPED)
    {
        close();
    }
    if (audio_dev_ == 0 && !open_device())
    {
        return false;
    }
    frame_queue_ = frame_queue;
    packet_queue_ = packet_queue;
    time_base_ = tb;
    clock_ = clk;
    stop_.store(false);
    finished_serial_.store(-1);
    playback_rate_.store(1.0);
    position_serial_ = -1;
    position_ = 0.0;
    gain_.store(1.0F);
    reset_timeline();

    // 媒体时间从 0 开始；不能以首个音频时间戳为起点，否则音轨晚于视频时会跳过片头。
    clock_->set(0.0, packet_queue_->serial());

    process_thread_ = std::thread([this]() { process_audio(); });

    SDL_PauseAudioDevice(audio_dev_, 0);
    return true;
}

bool sdl_audio_backend::open_device()
{
    // 程序不处理 SDL 的退出事件，SDL 接管信号后进程将无法被 SIGTERM 或 SIGINT 结束。
    SDL_SetHint(SDL_HINT_NO_SIGNAL_HANDLERS, "1");
    if (SDL_Init(SDL_INIT_AUDIO) != 0)
    {
        LOG_ERROR("sdl init audio failed");
        return false;
    }

    SDL_AudioSpec wanted_spec = {0};
    wanted_spec.freq = k_output_sample_rate;
    wanted_spec.format = AUDIO_S16SYS;
    wanted_spec.channels = static_cast<Uint8>(k_output_channels);
    wanted_spec.silence = 0;
    wanted_spec.samples = 1024;
    wanted_spec.callback = audio_callback_static;
    wanted_spec.userdata = this;

    audio_dev_ = SDL_OpenAudioDevice(nullptr, 0, &wanted_spec, nullptr, 0);
    if (audio_dev_ == 0)
    {
        LOG_ERROR("sdl open audio device failed");
        SDL_QuitSubSystem(SDL_INIT_AUDIO);
        return false;
    }

    LOG_INFO("sdl audio backend init success device id {}", audio_dev_);
    return true;
}

void sdl_audio_backend::pause(bool p) const
{
    if (audio_dev_ != 0)
    {
        SDL_PauseAudioDevice(audio_dev_, p ? 1 : 0);
    }
}

void sdl_audio_backend::set_playback_rate(double rate)
{
    const double normalized_rate = normalize_playback_rate(rate);
    const double current_rate = playback_rate_.load();
    if (std::abs(current_rate - normalized_rate) < k_rate_epsilon)
    {
        return;
    }

    LOG_INFO("sdl audio backend playback rate {} -> {}", current_rate, normalized_rate);
    playback_rate_.store(normalized_rate);
}

void sdl_audio_backend::set_volume(int percent)
{
    constexpr float minimum_gain = 1.0F / 128.0F;
    const float factor = static_cast<float>(percent) / 100.0F;
    gain_.store(percent <= 0 ? 0.0F : std::max(factor * factor * factor, minimum_gain));
}

bool sdl_audio_backend::align_paused(double target)
{
    std::lock_guard<std::mutex> lock(pcm_mutex_);
    const int serial = packet_queue_->serial();
    for (size_t index = 0; index < pcm_queue_.size(); ++index)
    {
        auto &chunk = pcm_queue_[index];
        if (chunk.serial != serial || chunk.playback_rate != playback_rate_.load())
        {
            return false;
        }
        const double sample = std::round((target - chunk.pts) * k_output_sample_rate / chunk.playback_rate);
        if (!(sample >= 0))
        {
            return false;
        }
        if (sample >= static_cast<double>(chunk.data.size() / k_output_bytes_per_frame))
        {
            continue;
        }
        const size_t offset = static_cast<size_t>(sample) * k_output_bytes_per_frame;
        if (offset < chunk.offset)
        {
            return false;
        }
        chunk.offset = offset;
        position_ = target;
        position_serial_ = serial;
        for (size_t i = 0; i < index; ++i)
        {
            queued_pcm_bytes_ -= pcm_queue_.front().data.size();
            pcm_queue_.pop_front();
        }
        pcm_cond_.notify_one();
        return true;
    }
    return false;
}

void sdl_audio_backend::discard_stale_audio()
{
    std::lock_guard<std::mutex> lock(pcm_mutex_);
    drop_stale_chunks();
    pcm_cond_.notify_all();
}

void sdl_audio_backend::close()
{
    detach();
    if (audio_dev_ != 0)
    {
        SDL_CloseAudioDevice(audio_dev_);
        audio_dev_ = 0;
        SDL_QuitSubSystem(SDL_INIT_AUDIO);
    }
}

void sdl_audio_backend::detach()
{
    if (!frame_queue_)
    {
        return;
    }
    pause(true);
    {
        std::lock_guard<std::mutex> lock(pcm_mutex_);
        stop_.store(true);
    }
    pcm_cond_.notify_all();

    frame_queue_->abort();

    if (process_thread_.joinable())
    {
        process_thread_.join();
    }

    clear_pcm_queue();
    destroy_filter_graph();
    frame_queue_ = nullptr;
    packet_queue_ = nullptr;
    clock_ = nullptr;
}

bool sdl_audio_backend::finished()
{
    std::lock_guard<std::mutex> lock(pcm_mutex_);
    return finished_serial_.load() == packet_queue_->serial() && pcm_queue_.empty() && clock_->get() >= finished_pts_.load();
}

void sdl_audio_backend::audio_callback_static(void *userdata, Uint8 *stream, int len)
{
    auto *backend = static_cast<sdl_audio_backend *>(userdata);
    backend->audio_callback(stream, len);
}

void sdl_audio_backend::audio_callback(Uint8 *stream, int len)
{
    SDL_memset(stream, 0, static_cast<size_t>(len));
    const double buffer_seconds = static_cast<double>(len) / static_cast<double>(k_output_sample_rate * k_output_bytes_per_frame);

    std::lock_guard<std::mutex> lock(pcm_mutex_);

    double rate = playback_rate_.load();
    while (len > 0)
    {
        drop_stale_chunks();
        if (pcm_queue_.empty())
        {
            if (position_serial_ != packet_queue_->serial())
            {
                // 跳转后尚无数据，时钟由跳转目标自行走时。
                clock_->set_rate(playback_rate_.load());
                return;
            }
            rate = playback_rate_.load();
            position_ += static_cast<double>(len / k_output_bytes_per_frame) / k_output_sample_rate * rate;
            break;
        }

        pcm_chunk &chunk = pcm_queue_.front();
        if (position_serial_ != chunk.serial)
        {
            locate_playback_position(chunk, buffer_seconds);
        }

        const double chunk_position =
            chunk.pts + (static_cast<double>(chunk.offset / k_output_bytes_per_frame) / k_output_sample_rate * chunk.playback_rate);
        const double silence_seconds = chunk_position - position_;
        if (silence_seconds > k_silence_tolerance_seconds)
        {
            rate = playback_rate_.load();
            const double silence_frames = std::ceil(silence_seconds / rate * k_output_sample_rate);
            const int frames = static_cast<int>(std::min(silence_frames, static_cast<double>(len / k_output_bytes_per_frame)));
            position_ += static_cast<double>(frames) / k_output_sample_rate * rate;
            stream += frames * k_output_bytes_per_frame;
            len -= frames * k_output_bytes_per_frame;
            continue;
        }

        rate = chunk.playback_rate;
        const int bytes_to_write = std::min(static_cast<int>(chunk.data.size() - chunk.offset), len);
        mix_samples(chunk.data.data() + chunk.offset, bytes_to_write, gain_.load(), stream);

        position_ = chunk_position + (static_cast<double>(bytes_to_write / k_output_bytes_per_frame) / k_output_sample_rate * rate);
        chunk.offset += static_cast<size_t>(bytes_to_write);
        stream += bytes_to_write;
        len -= bytes_to_write;

        if (chunk.offset >= chunk.data.size())
        {
            queued_pcm_bytes_ -= chunk.data.size();
            pcm_queue_.pop_front();
            pcm_cond_.notify_all();
        }
    }

    // 本次写入的末尾要再过两个设备缓冲区才会发声。
    clock_->set_rate(rate);
    clock_->advance(position_ - (2 * buffer_seconds * rate), position_serial_);
}

void sdl_audio_backend::drop_stale_chunks()
{
    while (!pcm_queue_.empty() && pcm_queue_.front().serial != packet_queue_->serial())
    {
        queued_pcm_bytes_ -= pcm_queue_.front().data.size();
        pcm_queue_.pop_front();
        pcm_cond_.notify_all();
    }
}

void sdl_audio_backend::locate_playback_position(const pcm_chunk &chunk, double buffer_seconds)
{
    const double clock_pts = clock_->get();
    // 跳转后以实际落点为准；开播时时钟可能已因等待解码走过几十毫秒，此时不倒退。
    const bool landed_early = chunk.serial > 0 && chunk.pts < clock_pts;
    if (clock_->serial() != chunk.serial || landed_early)
    {
        clock_->set(chunk.pts, chunk.serial);
        position_ = chunk.pts;
    }
    else
    {
        position_ = clock_pts + (buffer_seconds * playback_rate_.load());
    }
    position_serial_ = chunk.serial;
}

void sdl_audio_backend::process_audio()
{
    LOG_INFO("sdl audio backend process loop started");

    std::shared_ptr<media_frame> frame;
    while (!stop_.load())
    {
        wait_for_frame();
        if (!frame_queue_->pop(frame))
        {
            break;
        }
        if (frame == nullptr)
        {
            continue;
        }

        if (frame->flush())
        {
            LOG_INFO("audio process thread received flush");
            finished_serial_.store(-1);
            clear_pcm_queue();
            destroy_filter_graph();
            reset_timeline();
            continue;
        }

        if (frame->serial() != packet_queue_->serial())
        {
            continue;
        }

        if (frame->eof())
        {
            finish_stream(frame->serial());
            continue;
        }

        process_frame(frame->raw(), frame->serial());
    }

    LOG_INFO("sdl audio backend process loop finished");
}

void sdl_audio_backend::wait_for_frame()
{
    // 遇到空洞或音轨先结束时，下一帧可能很久才到，须先放出 atempo 滞留的尾音，否则它会迟到并拖住时钟。
    // 解码只是慢几毫秒时不必重建滤镜图，故断粮持续一小段时间才处理。
    int starved_polls = 0;
    while (filter_graph_ != nullptr && !stop_.load() && frame_queue_->empty())
    {
        if (starved_polls >= k_max_starved_polls)
        {
            drain_filter_graph(timeline_serial_);
            destroy_filter_graph();
            return;
        }
        std::this_thread::sleep_for(k_starvation_poll_interval);
        std::lock_guard<std::mutex> lock(pcm_mutex_);
        starved_polls = queued_pcm_bytes_ < k_starving_pcm_bytes ? starved_polls + 1 : 0;
    }
}

void sdl_audio_backend::finish_stream(int serial)
{
    drain_filter_graph(serial);
    finished_pts_.store(input_end_);
    finished_serial_.store(serial);

    std::lock_guard<std::mutex> lock(pcm_mutex_);
    if (pcm_queue_.empty() && clock_->serial() < 0 && serial == packet_queue_->serial())
    {
        // 跳转后没有任何声音输出，时钟无人驱动，须自行走到结尾。
        clock_->set(clock_->get(), serial);
    }
}

void sdl_audio_backend::process_frame(AVFrame *frame, int serial)
{
    const bool gap = advance_timeline(frame);
    if (gap || describe_source(frame, time_base_).buffer_args != filter_source_args_)
    {
        drain_filter_graph(serial);
        destroy_filter_graph();
        if (gap)
        {
            input_end_ = frame_pts_seconds(frame, time_base_);
        }
        output_end_ = input_end_;
        configure_filter_graph(frame);
    }

    timeline_serial_ = serial;
    input_end_ += static_cast<double>(frame->nb_samples) / frame->sample_rate;
    if (filter_graph_ == nullptr)
    {
        return;
    }

    const int ret = av_buffersrc_add_frame_flags(buffersrc_ctx_, frame, AV_BUFFERSRC_FLAG_KEEP_REF);
    if (ret < 0)
    {
        LOG_ERROR("audio process thread failed to feed filter graph code {}", ret);
        return;
    }
    queue_filtered_frames(serial);
}

bool sdl_audio_backend::advance_timeline(const AVFrame *frame)
{
    const bool has_pts = frame->pts != AV_NOPTS_VALUE;
    if (!timeline_valid_)
    {
        input_end_ = has_pts ? frame_pts_seconds(frame, time_base_) : clock_->get();
        output_end_ = input_end_;
        timeline_valid_ = true;
        return false;
    }
    if (!has_pts)
    {
        return false;
    }

    const double error = frame_pts_seconds(frame, time_base_) - input_end_;
    if (error > k_max_gap_seconds || error < -k_max_overlap_seconds)
    {
        return false;
    }
    if (error > k_gap_seconds)
    {
        return true;
    }

    const double correction = std::max(error, -k_gap_seconds) * k_timestamp_correction_ratio;
    input_end_ += correction;
    output_end_ += correction;
    return false;
}

void sdl_audio_backend::reset_timeline()
{
    timeline_valid_ = false;
    input_end_ = 0.0;
    output_end_ = 0.0;
}

void sdl_audio_backend::drain_filter_graph(int serial)
{
    if (filter_graph_ == nullptr)
    {
        return;
    }

    const int ret = av_buffersrc_add_frame_flags(buffersrc_ctx_, nullptr, 0);
    if (ret < 0)
    {
        LOG_ERROR("audio process thread failed to drain filter graph code {}", ret);
        return;
    }
    queue_filtered_frames(serial);
}

void sdl_audio_backend::queue_filtered_frames(int serial)
{
    AVFrame *filtered_frame = av_frame_alloc();
    if (filtered_frame == nullptr)
    {
        LOG_ERROR("audio process thread failed to allocate filtered frame");
        return;
    }

    while (!stop_.load() && serial == packet_queue_->serial())
    {
        const double playback_rate = playback_rate_.load();
        if (std::abs(filter_playback_rate_ - playback_rate) >= k_rate_epsilon)
        {
            update_filter_playback_rate(playback_rate);
        }

        const int ret = av_buffersink_get_frame(buffersink_ctx_, filtered_frame);
        if (ret < 0)
        {
            if (ret != AVERROR(EAGAIN) && ret != AVERROR_EOF)
            {
                LOG_ERROR("audio process thread failed to pull filtered frame code {}", ret);
            }
            break;
        }
        queue_pcm(filtered_frame, serial);
        av_frame_unref(filtered_frame);
    }
    av_frame_free(&filtered_frame);
}

void sdl_audio_backend::queue_pcm(const AVFrame *frame, int serial)
{
    int frames_offset = 0;
    while (frames_offset < frame->nb_samples)
    {
        const int frames = std::min(k_output_chunk_frames, frame->nb_samples - frames_offset);
        const uint8_t *source = frame->data[0] + (static_cast<ptrdiff_t>(frames_offset) * k_output_bytes_per_frame);

        pcm_chunk chunk;
        chunk.data.assign(source, source + (static_cast<ptrdiff_t>(frames) * k_output_bytes_per_frame));
        chunk.pts = output_end_;
        chunk.serial = serial;
        chunk.playback_rate = filter_playback_rate_;

        std::unique_lock<std::mutex> lock(pcm_mutex_);
        const auto stale = [this, serial]() { return stop_.load() || serial != packet_queue_->serial(); };
        pcm_cond_.wait(lock, [&]() { return stale() || queued_pcm_bytes_ + chunk.data.size() <= k_max_pcm_queue_bytes; });
        if (stale())
        {
            return;
        }

        queued_pcm_bytes_ += chunk.data.size();
        pcm_queue_.push_back(std::move(chunk));
        output_end_ += static_cast<double>(frames) / k_output_sample_rate * filter_playback_rate_;
        frames_offset += frames;
    }
}

void sdl_audio_backend::clear_pcm_queue()
{
    std::lock_guard<std::mutex> lock(pcm_mutex_);
    pcm_queue_.clear();
    queued_pcm_bytes_ = 0;
    pcm_cond_.notify_all();
}

void sdl_audio_backend::destroy_filter_graph()
{
    buffersrc_ctx_ = nullptr;
    buffersink_ctx_ = nullptr;
    avfilter_graph_free(&filter_graph_);
    filter_source_args_.clear();
}

void sdl_audio_backend::configure_filter_graph(const AVFrame *frame)
{
    const audio_source_format source = describe_source(frame, time_base_);
    const bool configured = (source.has_layout && create_filter_graph(source.buffer_args, "")) ||
                            (source.channels > 2 && create_filter_graph(source.buffer_args, downmix_filter(source.channels)));
    if (!configured)
    {
        LOG_ERROR("audio format unsupported, playing silence: {}", source.buffer_args);
    }
    // 失败时也记下格式，同一格式的后续帧不再重试和报错。
    filter_source_args_ = source.buffer_args;
}

bool sdl_audio_backend::create_filter_graph(const std::string &source_args, const std::string &filters)
{
    const double playback_rate = playback_rate_.load();
    // atempo 遇到过低的采样率会触发断言终止进程，因此先统一采样率。
    // atempo 前切成小块，使超长音频帧处理途中也能及时响应倍速变化。
    const std::string sample_rate = std::to_string(k_output_sample_rate);
    const std::string description = filters + "aresample=" + sample_rate + ",asetnsamples=n=512:p=0,atempo=" + std::to_string(playback_rate) +
                                    ",aformat=sample_fmts=s16:sample_rates=" + sample_rate + ":channel_layouts=stereo";

    AVFilterInOut *outputs = avfilter_inout_alloc();
    AVFilterInOut *inputs = avfilter_inout_alloc();
    filter_graph_ = avfilter_graph_alloc();
    DEFER({
        avfilter_inout_free(&outputs);
        avfilter_inout_free(&inputs);
    });

    int ret = AVERROR(ENOMEM);
    if (outputs != nullptr && inputs != nullptr && filter_graph_ != nullptr)
    {
        // 重采样、分块和变速均按顺序消费音频，无需为每个逻辑核创建滤镜线程。
        filter_graph_->nb_threads = 1;
        ret = avfilter_graph_create_filter(&buffersrc_ctx_, avfilter_get_by_name("abuffer"), "in", source_args.c_str(), nullptr, filter_graph_);
    }
    if (ret >= 0)
    {
        ret = avfilter_graph_create_filter(&buffersink_ctx_, avfilter_get_by_name("abuffersink"), "out", nullptr, nullptr, filter_graph_);
    }
    if (ret >= 0)
    {
        outputs->name = av_strdup("in");
        outputs->filter_ctx = buffersrc_ctx_;
        inputs->name = av_strdup("out");
        inputs->filter_ctx = buffersink_ctx_;
        ret = avfilter_graph_parse_ptr(filter_graph_, description.c_str(), &inputs, &outputs, nullptr);
    }
    if (ret >= 0)
    {
        ret = avfilter_graph_config(filter_graph_, nullptr);
    }
    if (ret < 0)
    {
        LOG_WARN("audio filter graph failed to configure code {} source {} filters {}", ret, source_args, description);
        destroy_filter_graph();
        return false;
    }

    filter_playback_rate_ = playback_rate;
    LOG_INFO("audio filter graph configured playback rate {}", playback_rate);
    return true;
}

void sdl_audio_backend::update_filter_playback_rate(double playback_rate)
{
    const std::string tempo = std::to_string(playback_rate);
    const int ret = avfilter_graph_send_command(filter_graph_, "atempo", "tempo", tempo.c_str(), nullptr, 0, 0);
    if (ret < 0)
    {
        LOG_ERROR("audio filter graph failed to update atempo code {}", ret);
        return;
    }

    filter_playback_rate_ = playback_rate;
    LOG_INFO("audio filter graph updated playback rate {}", playback_rate);
}
