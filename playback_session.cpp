#include <QFileInfo>
#include <algorithm>
#include <cmath>
#include <utility>
#include "log.h"
#include "media_files.h"
#include "playback_session.h"

extern "C"
{
#include <libavutil/imgutils.h>
}

playback_session::playback_session(const std::string &path, std::optional<bool> hardware_decode)
{
    auto ready = std::async(std::launch::async | std::launch::deferred,
                            [this, path, hardware_decode]()
                            {
                                return open_input(path) && (!hardware_decode || !has_video() || open_video(*hardware_decode, nullptr));
                            });
    startup_ = startup_input{path, hardware_decode, std::move(ready)};
}

bool playback_session::probing(std::chrono::milliseconds budget) const
{
    return startup_ && startup_->ready.wait_for(budget) == std::future_status::timeout;
}

void playback_session::cancel_probe()
{
    if (startup_)
    {
        demuxer_.stop();
        startup_->path.clear();
    }
}

bool playback_session::prepared_for(const std::string &path, bool hardware_decode) const
{
    return startup_ && startup_->path == path && (!startup_->hardware_decode || *startup_->hardware_decode == hardware_decode);
}

playback_session::~playback_session()
{
    if (startup_)
    {
        demuxer_.stop();
        startup_.reset();    // 释放最后一个 future 时等待异步探测退出。
    }
    stop_threads();
}

playback_resources playback_session::release_resources()
{
    stop_threads();
    return {video_decoder_.take_device(), std::move(audio_backend_)};
}

void playback_session::stop_threads()
{
    if (!demux_thread_.joinable() && !sync_thread_ && !audio_decoder_thread_.joinable())
    {
        return;
    }
    LOG_INFO("playback session stopping");
    prepared_picture_.reset();
    preview_reader_.reset();
    video_decoder_.stop();
    audio_decoder_.stop();
    video_packets_.abort();
    audio_packets_.abort();
    video_frames_.abort();
    audio_frames_.abort();
    demuxer_.stop();

    if (sync_thread_ != nullptr)
    {
        sync_thread_->stop();
        sync_thread_->wait();
        sync_thread_.reset();
    }
    for (std::thread *thread : {&demux_thread_, &video_decoder_thread_, &audio_decoder_thread_})
    {
        if (thread->joinable())
        {
            thread->join();
        }
    }
    if (audio_backend_)
    {
        audio_backend_->detach();
    }
    LOG_INFO("playback session stopped");
}

bool playback_session::open_input(const std::string &path)
{
    LOG_INFO("playback session opening {}", path);
    if (!demuxer_.open(path, &video_packets_, &audio_packets_))
    {
        LOG_ERROR("failed to open demuxer");
        return false;
    }
    return true;
}

bool playback_session::open(const std::string &path, const playback_options &options, playback_resources resources)
{
    bool decoder_prepared = false;
    if (startup_)
    {
        if (!prepared_for(path, options.hardware_decode))
        {
            return false;
        }
        auto input = std::exchange(startup_, std::nullopt);
        decoder_prepared = input->hardware_decode.has_value();
        if (!input->ready.get())
        {
            return false;
        }
    }
    else if (!open_input(path))
    {
        return false;
    }
    if (!decoder_prepared && has_video() && !open_video(options.hardware_decode, &resources.video))
    {
        return false;
    }
    clock_.set_rate(options.rate);
    video_decoder_.set_cuda_output(options.cuda_output);
    const QList<audio_track> audio = playable_audio_tracks();
    QList<track_label> audio_labels;
    for (const audio_track &track : audio)
    {
        audio_labels.append(track.label);
    }
    if (const int preferred = find_track(audio_labels, options.audio); preferred >= 0)
    {
        demuxer_.set_initial_audio(audio[preferred].stream_index);
    }
    if (!has_video() && demuxer_.audio_index() < 0)
    {
        LOG_ERROR("no playable stream in {}", path);
        return false;
    }
    if (demuxer_.audio_index() >= 0 && !open_audio(options, std::move(resources.audio)))
    {
        return false;
    }
    if (has_video())
    {
        open_subtitles(path);
        const int index = demuxer_.video_index();
        if (using_hardware_decode() && demuxer_.duration() > 0 && !demuxer_.is_attached_picture(index) &&
            thumbnail_reader::supports_exact(demuxer_.codec_par(index)))
        {
            preview_reader_ = std::make_unique<thumbnail_reader>(thumbnail_reader::source{path, index}, QSize{});
        }
    }
    start_threads(options);
    return true;
}

bool playback_session::open_video(bool hardware_decode, nvdec_session *previous)
{
    const int index = demuxer_.video_index();
    const auto *parameters = demuxer_.codec_par(index);
    const AVRational rate = demuxer_.frame_rate(index);
    if (!video_decoder_.open(parameters, &video_packets_, &video_frames_, "Video", hardware_decode, demuxer_.time_base(index), rate, previous))
    {
        LOG_ERROR("failed to open video decoder");
        return false;
    }
    const int frame_bytes = av_image_get_buffer_size(static_cast<AVPixelFormat>(parameters->format), parameters->width, parameters->height, 32);
    if (frame_bytes > 0)
    {
        int capacity = static_cast<int>(video_budget::host_bytes / frame_bytes);
        if (capacity < 16 && rate.num > 0 && rate.den > 0)
        {
            // 大画面最多预读约八分之一秒，低帧率仍保留四帧。
            const auto frames = av_rescale_rnd(rate.num, 1, 8LL * rate.den, AV_ROUND_UP);
            capacity = std::min(capacity, static_cast<int>(frames));
        }
        video_frames_.set_capacity(std::min(video_frames_.capacity(), static_cast<size_t>(std::max(4, capacity))));
    }
    return true;
}

bool playback_session::open_audio(const playback_options &options, std::unique_ptr<sdl_audio_backend> output)
{
    const int index = demuxer_.audio_index();
    const AVRational time_base = demuxer_.time_base(index);
    const bool has_picture_stream = has_video() && !demuxer_.is_attached_picture(demuxer_.video_index());
    audio_backend_ = output ? std::move(output) : std::make_unique<sdl_audio_backend>();
    if (audio_decoder_.open(demuxer_.codec_par(index), &audio_packets_, &audio_frames_, "Audio", false, time_base) &&
        audio_backend_->init(&audio_frames_, &audio_packets_, time_base, &clock_))
    {
        audio_backend_->set_playback_rate(options.rate);
        audio_backend_->set_volume(options.volume);
        if (has_picture_stream)
        {
            audio_decoder_.start_after(&video_decoder_);
        }
        return true;
    }
    if (!has_picture_stream)
    {
        LOG_ERROR("failed to open audio");
        return false;
    }

    LOG_WARN("audio unavailable, playing video without sound");
    audio_backend_.reset();
    demuxer_.disable_audio();
    return true;
}

void playback_session::open_subtitles(const std::string &path)
{
    ass_engine_ = ass_engine::create();
    for (int index = 0; ass_engine_ != nullptr && index < demuxer_.stream_count(); ++index)
    {
        // 影片附带的字体，字幕中的特殊字形依赖它们。
        const AVStream *stream = demuxer_.stream(index);
        const AVCodecParameters *par = stream->codecpar;
        if (par->codec_type == AVMEDIA_TYPE_ATTACHMENT && (par->codec_id == AV_CODEC_ID_TTF || par->codec_id == AV_CODEC_ID_OTF) &&
            par->extradata_size > 0)
        {
            const AVDictionaryEntry *name = av_dict_get(stream->metadata, "filename", nullptr, 0);
            ass_engine_->add_font(name != nullptr ? name->value : "font", reinterpret_cast<const char *>(par->extradata), par->extradata_size);
        }
    }
    for (const subtitle_file &file : find_subtitle_files(QString::fromStdString(path)))
    {
        if (auto track = subtitle_track::from_file(file.path, {normalize_language(file.language), file.name}, ass_engine_); track != nullptr)
        {
            subtitles_.push_back(std::move(track));
        }
    }
    for (int index = 0; index < demuxer_.stream_count(); ++index)
    {
        if (auto track = subtitle_track::from_stream(demuxer_.stream(index), ass_engine_); track != nullptr)
        {
            subtitles_.push_back(std::move(track));
        }
    }
    LOG_INFO("playback session found {} subtitles", subtitles_.size());
}

int playback_session::load_subtitle(const QString &path)
{
    const auto loaded = std::find_if(subtitles_.begin(), subtitles_.end(), [&path](const auto &track) { return track->path() == path; });
    auto track = subtitle_track::from_file(
        path, loaded != subtitles_.end() ? (*loaded)->label() : track_label{QString(), QFileInfo(path).fileName()}, ass_engine_);
    if (track == nullptr)
    {
        return -1;
    }
    const auto position = loaded - subtitles_.begin();
    if (loaded != subtitles_.end())
    {
        *loaded = std::move(track);
    }
    else
    {
        subtitles_.push_back(std::move(track));
    }
    return static_cast<int>(position);
}

void playback_session::start_threads(const playback_options &options)
{
    std::vector<subtitle_track *> embedded;
    for (const auto &track : subtitles_)
    {
        if (track->stream_index() >= 0)
        {
            embedded.push_back(track.get());
        }
    }
    demuxer_.set_subtitle_cb(
        [embedded = std::move(embedded)](AVPacket *packet)
        {
            const auto track = std::find_if(
                embedded.cbegin(), embedded.cend(), [packet](const subtitle_track *item) { return item->stream_index() == packet->stream_index; });
            if (track != embedded.cend())
            {
                (*track)->decode(packet);
            }
        });
    demuxer_.set_seek_cb(
        [this](bool success, double position, int serial)
        {
            QMetaObject::invokeMethod(this,
                                      [this, success, position, serial]()
                                      {
                                          if (pending_seek_serial_ != serial)
                                          {
                                              return;
                                          }
                                          pending_seek_serial_.reset();
                                          if (!success)
                                          {
                                              if (preview_reader_)
                                              {
                                                  preview_reader_->cancel_exact();
                                              }
                                              clock_.set(clock_.get(), -1);
                                          }
                                          emit seek_finished(success, position);
                                      });
        });

    if (has_video())
    {
        const auto source = audio_backend_ ? video_sync_thread::clock_source::audio : video_sync_thread::clock_source::video;
        sync_thread_ = std::make_unique<video_sync_thread>(&video_frames_, &video_packets_, demuxer_.time_base(demuxer_.video_index()), &clock_, source);
        connect(sync_thread_.get(), &video_sync_thread::frame_ready, this, &playback_session::queue_latest_video_frame, Qt::DirectConnection);
        sync_thread_->set_deinterlace(options.deinterlace);
        sync_thread_->start();
        video_decoder_thread_ = std::thread([this]() { video_decoder_.run(); });
    }
    if (audio_backend_ != nullptr)
    {
        audio_decoder_thread_ = std::thread([this]() { audio_decoder_.run(); });
    }
    demux_thread_ = std::thread([this]() { demuxer_.run(); });
}

void playback_session::queue_latest_video_frame(std::shared_ptr<media_frame> frame)
{
    if (!std::atomic_exchange(&pending_video_frame_, std::move(frame)))
    {
        QMetaObject::invokeMethod(this, &playback_session::deliver_video_frame, Qt::QueuedConnection);
    }
}

void playback_session::deliver_video_frame()
{
    auto frame = std::atomic_exchange(&pending_video_frame_, std::shared_ptr<media_frame>{});
    if (frame->serial() == video_packets_.serial())
    {
        // 预读命中不更换序号，队列中仍可能有上一次步进尚未显示的画面。
        if (buffered_target_ && frame->timestamp() < *buffered_target_)
        {
            return;
        }
        buffered_target_.reset();
        if (browsing_ && pending_seek_serial_ == frame->serial())
        {
            pending_seek_serial_.reset();
            emit seek_finished(true, position());
        }
        emit frame_ready(std::move(frame));
    }
}

QList<audio_track> playback_session::audio_tracks() const { return audio_backend_ != nullptr ? playable_audio_tracks() : QList<audio_track>(); }

QList<audio_track> playback_session::playable_audio_tracks() const
{
    QList<audio_track> tracks;
    int number = 0;
    for (int index = 0; index < demuxer_.stream_count(); ++index)
    {
        const AVCodecParameters *par = demuxer_.codec_par(index);
        if (par->codec_type != AVMEDIA_TYPE_AUDIO)
        {
            continue;
        }
        ++number;
        const int channels = channel_count(par);
        if (channels <= 0 || par->sample_rate <= 0 || avcodec_find_decoder(par->codec_id) == nullptr)
        {
            continue;
        }
        const track_label label = stream_label(demuxer_.stream(index));
        const QString codec = QString::fromUtf8(avcodec_get_name(par->codec_id)).toUpper();
        const QString name = label.name.isEmpty() ? QString("音轨 %1").arg(number) : label.name;
        tracks.append({index, label, QString("%1（%2 · %3 声道）").arg(name, codec).arg(channels)});
    }
    return tracks;
}

playback_statistics playback_session::statistics() const
{
    return {sync_thread_ ? sync_thread_->output_frames() : 0,
            sync_thread_ ? sync_thread_->late_frames() : 0,
            {video_frames_.size(), video_frames_.capacity()},
            {audio_frames_.size(), audio_frames_.capacity()}};
}

bool playback_session::finished() const
{
    return demuxer_.eof_reached() && (sync_thread_ == nullptr || sync_thread_->finished()) &&
           (audio_backend_ == nullptr || audio_backend_->finished());
}

void playback_session::set_paused(bool paused)
{
    if (!paused && browsing_)
    {
        if (browsing_->resume(position()) && audio_sync_ == audio_sync::video_advanced)
        {
            audio_sync_ = audio_sync::aligned;
        }
        browsing_.reset();
    }
    if (!paused && sync_thread_ && sync_thread_->rewound())
    {
        seek(position());
    }
    if (audio_backend_ != nullptr)
    {
        if (!paused && audio_sync_ == audio_sync::video_advanced)
        {
            audio_sync_ = audio_sync::aligned;
            if (!audio_backend_->align_paused(position()))
            {
                seek(position());
            }
        }
        audio_backend_->pause(paused);
    }
    paused ? clock_.pause() : clock_.resume();
    if (sync_thread_ != nullptr)
    {
        video_frames_.set_prefetch(!paused);
        sync_thread_->paused(paused);
    }
}

void playback_session::set_rate(double rate)
{
    if (audio_backend_ != nullptr)
    {
        // 时钟随声音输出切换倍速，避免与尚未播完的旧倍速声音错开。
        audio_backend_->set_playback_rate(rate);
    }
    else
    {
        clock_.set_rate(rate);
    }
    if (sync_thread_ != nullptr)
    {
        sync_thread_->clock_changed();
    }
}

void playback_session::set_volume(int percent)
{
    if (audio_backend_ != nullptr)
    {
        audio_backend_->set_volume(percent);
    }
}

void playback_session::set_deinterlace(bool enabled)
{
    if (sync_thread_ != nullptr)
    {
        sync_thread_->set_deinterlace(enabled);
    }
}

bool playback_session::replay_previous()
{
    if (sync_thread_ && audio_sync_ != audio_sync::reload)
    {
        if (auto frame = sync_thread_->replay_step(false))
        {
            buffered_target_.reset();
            queue_latest_video_frame(std::move(frame));
            return true;
        }
    }
    return false;
}

void playback_session::step_forward()
{
    if (sync_thread_ != nullptr)
    {
        if (audio_backend_ && audio_sync_ == audio_sync::aligned)
        {
            audio_sync_ = audio_sync::video_advanced;
        }
        if (auto frame = sync_thread_->replay_step(true))
        {
            queue_latest_video_frame(std::move(frame));
        }
        else
        {
            if (browsing_)
            {
                browsing_->request_step();
            }
            sync_thread_->step();
        }
    }
}

std::optional<double> playback_session::previous_frame_position() const
{
    const std::optional<double> start = sync_thread_ != nullptr ? sync_thread_->shown_frame_start() : std::nullopt;
    if (!start.has_value())
    {
        return std::nullopt;
    }
    // 至少退后一个时间单位，否则取整后仍会落在当前画面。
    const double margin = std::max(0.002, av_q2d(demuxer_.time_base(demuxer_.video_index())));
    return std::max(0.0, *start - margin);
}

void playback_session::set_audio_delay(double seconds)
{
    // 声音提前时，解复用器要先越过相应的视频包才能读到所需音频。队列仍受字节上限约束。
    const auto rate = demuxer_.frame_rate(demuxer_.video_index());
    const double fps = rate.num > 0 && rate.den > 0 ? std::min(240.0, av_q2d(rate)) : 60.0;
    const double lead = seconds < 0.0 ? std::min(-seconds, 2.0) : 0.0;
    video_packets_.set_capacity(k_video_packets + static_cast<size_t>(std::ceil(lead * fps)));
    demuxer_.set_audio_delay(seconds);
    audio_sync_ = audio_sync::reload;
}

void playback_session::prepare_preview(double target)
{
    if (preview_reader_ && using_hardware_decode() && target != position())
    {
        prepared_picture_ = prepared_picture{target, std::make_shared<seek_preview>()};
        preview_reader_->request_exact(target, prepared_picture_->frames);
    }
}

void playback_session::cancel_preparation()
{
    if (prepared_picture_)
    {
        preview_reader_->cancel_exact();
        prepared_picture_.reset();
    }
}

playback_session::seek_mode playback_session::seek(double target, seek_mode mode)
{
    buffered_target_ = sync_thread_ && audio_sync_ != audio_sync::reload ? sync_thread_->try_seek_buffered(target) : std::nullopt;
    if (buffered_target_)
    {
        cancel_preparation();
        audio_sync_ = audio_backend_ ? audio_sync::video_advanced : audio_sync::aligned;
        pending_seek_serial_.reset();
        emit seek_finished(true, target);
        return seek_mode::direct;
    }
    browsing_.reset();
    const double distance = target - position();
    std::shared_ptr<seek_preview> preview;
    bool start = false;
    if (mode == seek_mode::browse && preview_reader_ && using_hardware_decode() && audio_sync_ != audio_sync::reload && distance != 0.0)
    {
        if (prepared_picture_ && prepared_picture_->target == target && !prepared_picture_->frames->closed())
        {
            preview = std::move(prepared_picture_->frames);
        }
        else
        {
            start = true;
            const bool nearby = distance > 0 && distance <= 0.5;
            preview = std::make_shared<seek_preview>(nearby ? seek_preview::startup::deferred : seek_preview::startup::parallel);
            if (nearby)
            {
                browsing_ = preview;
            }
        }
    }
    else if (preview_reader_)
    {
        preview_reader_->cancel_exact();
    }
    prepared_picture_.reset();
    audio_sync_ = audio_sync::aligned;
    demuxer_.seek(target, preview);
    if (start)
    {
        preview_reader_->request_exact(target, preview);
    }
    if (audio_backend_ != nullptr)
    {
        audio_backend_->discard_stale_audio();
    }
    pending_seek_serial_ = video_packets_.serial();
    // 停在目标处，由跳转后最先输出的音频或画面重新驱动。
    clock_.set(target, -1);
    if (sync_thread_ != nullptr)
    {
        sync_thread_->clock_changed();
    }
    // 先中止旧包再腾出帧队列空间，此时新序号的帧可能已经入队。
    const auto discard_old_frames = [](auto &frames, int serial)
    {
        frames.discard_while([serial](const auto &frame) { return frame != nullptr && frame->serial() != serial; });
    };
    discard_old_frames(video_frames_, video_packets_.serial());
    discard_old_frames(audio_frames_, audio_packets_.serial());
    return preview ? seek_mode::browse : seek_mode::direct;
}
