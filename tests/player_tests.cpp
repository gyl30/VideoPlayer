#include <QApplication>
#include <QAction>
#include <QHBoxLayout>
#include <QLabel>
#include <QSlider>
#include <QSemaphore>
#include <QScopeGuard>
#include <QTemporaryDir>
#include <QtTest>
#include <QMessageBox>
#include "playlist_store.h"
#include "main_window.h"
#include "log.h"
#include "media_fixture.h"
#include "playback_session.h"
#include "video_widget.h"
#include "video_budget.h"

#ifdef TEST_FFMPEG_FAILURES
extern "C"
{
#include <libavutil/cpu.h>
}

namespace
{
std::atomic<bool> fail_stream_info{false};
std::atomic<bool> block_probe{false};
QSemaphore probe_entered, probe_release;
std::atomic<int> fail_codec_type{-1};
std::atomic<int> closed_inputs{0};
std::atomic<int> seek_calls{0};
std::atomic<bool> fail_seek{false};
std::atomic<bool> hold_seek{false};
QSemaphore seek_entered, seek_release;
std::atomic<int> read_error{0};
std::atomic<bool> fail_audio_device{false};
int audio_changes = -1;
thread_local int requested_threads = -1;
}

extern "C"
{
int __real_avformat_find_stream_info(AVFormatContext *, AVDictionary **);
void __real_avformat_close_input(AVFormatContext **);
int __real_avcodec_open2(AVCodecContext *, const AVCodec *, AVDictionary **);
int __real_avformat_seek_file(AVFormatContext *, int, int64_t, int64_t, int64_t, int);
int __real_av_read_frame(AVFormatContext *, AVPacket *);
SDL_AudioDeviceID __real_SDL_OpenAudioDevice(const char *, int, const SDL_AudioSpec *, SDL_AudioSpec *, int);

int __wrap_avformat_find_stream_info(AVFormatContext *context, AVDictionary **options)
{
    if (block_probe.exchange(false))
    {
        probe_entered.release();
        probe_release.tryAcquire(1, 2000);
    }
    if (fail_stream_info.load())
    {
        return AVERROR(EIO);
    }
    return __real_avformat_find_stream_info(context, options);
}

void __wrap_avformat_close_input(AVFormatContext **context)
{
    if (*context != nullptr)
    {
        ++closed_inputs;
    }
    __real_avformat_close_input(context);
}

int __wrap_avcodec_open2(AVCodecContext *context, const AVCodec *codec, AVDictionary **options)
{
    requested_threads = context->thread_count;
    if (context->codec_type == fail_codec_type.load())
    {
        return AVERROR(EINVAL);
    }
    return __real_avcodec_open2(context, codec, options);
}

int __wrap_avformat_seek_file(AVFormatContext *context, int stream, int64_t min, int64_t target, int64_t max, int flags)
{
    if (hold_seek.exchange(false))
    {
        seek_entered.release();
        seek_release.tryAcquire(1, 2000);
    }
    const int result = fail_seek.load() ? AVERROR(ENOSYS) : __real_avformat_seek_file(context, stream, min, target, max, flags);
    ++seek_calls;
    return result;
}

int __wrap_av_read_frame(AVFormatContext *context, AVPacket *packet)
{
    const int error = read_error.exchange(0);
    return error == 0 ? __real_av_read_frame(context, packet) : error;
}

SDL_AudioDeviceID __wrap_SDL_OpenAudioDevice(const char *device, int capture, const SDL_AudioSpec *wanted,
                                            SDL_AudioSpec *obtained, int changes)
{
    audio_changes = changes;
    return fail_audio_device.load() ? 0 : __real_SDL_OpenAudioDevice(device, capture, wanted, obtained, changes);
}
}
#endif

class player_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void control_layout();
    void remove_rows();
    void sync_stop_data();
    void sync_stop();
    void stop_before_decode();
    void startup_input();
    void audio_subsystem();
    void finish_playback_data();
    void finish_playback();
    void seek_after_eof();
    void stop_from_seek_callback();
    void very_low_sample_rate();
    void broken_timestamps_data();
    void broken_timestamps();
    void declared_long_frame();
    void statistics_ignore_seek_and_control_frames();
    void absurd_duration();
    void no_playable_stream();
    void negative_current_row();
    void adds_many_paths();
    void window_interaction();
#ifdef TEST_FFMPEG_FAILURES
    void slow_open_is_superseded();
    void software_decode_budget();
    void init_failure_data();
    void init_failure();
    void unsupported_audio_track();
    void stale_seek_data();
    void stale_seek();
    void seek_failure();
    void supersede_blocked_seek();
    void browse_before_file_seek_data();
    void browse_before_file_seek();
#endif

   private:
    void set_playlist(const QStringList &paths);
    QTemporaryDir directory_;
    QString audio_path_;
    QString other_audio_path_;
    QString video_path_;
    QString unknown_duration_path_;
    QString video_only_path_;
};

void player_tests::sync_stop_data()
{
    QTest::addColumn<int>("mode");
    QTest::newRow("等待空队列") << 0;
    QTest::newRow("暂停") << 1;
    QTest::newRow("等待未来帧") << 2;
}

void player_tests::sync_stop()
{
    QFETCH(int, mode);
    safe_queue<std::shared_ptr<media_frame>> frames;
    safe_queue<std::shared_ptr<media_packet>> packets;
    av_clock clock;
    clock.set(0.0, packets.serial());
    video_sync_thread sync(&frames, &packets, AVRational{1, 1}, &clock, video_sync_thread::clock_source::video);
    if (mode == 1)
    {
        sync.paused(true);
    }
    if (mode == 2)
    {
        auto frame = std::make_shared<media_frame>();
        frame->raw()->pts = 60;
        QVERIFY(frames.push(frame));
    }
    sync.start();
    QTest::qSleep(30);
    frames.abort();
    sync.stop();
    QVERIFY(sync.wait(1000));
}

void player_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("warn");

    audio_path_ = directory_.filePath("audio.wav");
    video_path_ = directory_.filePath("video.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "sine=frequency=440:duration=4", audio_path_});
    other_audio_path_ = directory_.filePath("other.wav");
    QVERIFY(QFile::copy(audio_path_, other_audio_path_));
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "testsrc2=size=64x48:rate=10:duration=1",
                               "-f",
                               "lavfi",
                               "-i",
                               "sine=duration=1",
                               "-c:v",
                               "mpeg4",
                               "-c:a",
                               "pcm_s16le",
                               video_path_});
    unknown_duration_path_ = directory_.filePath("unknown.mkv");
    media_fixture::run_ffmpeg({"-i", video_path_, "-c:v", "copy", "-c:a", "aac", "-live", "1", unknown_duration_path_});
    video_only_path_ = directory_.filePath("video-only.mkv");
    media_fixture::run_ffmpeg({"-i", video_path_, "-c:v", "copy", "-an", video_only_path_});
}

void player_tests::init()
{
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
#ifdef TEST_FFMPEG_FAILURES
    fail_stream_info.store(false);
    fail_codec_type.store(-1);
    closed_inputs.store(0);
    seek_calls.store(0);
    fail_seek.store(false);
    read_error.store(0);
    fail_audio_device.store(false);
    audio_changes = -1;
#endif
}

void player_tests::set_playlist(const QStringList &paths)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), paths);
    QSettings settings("gyl30", "VideoPlayer");
    store.save(settings);
}

void player_tests::stop_before_decode()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames;
    demuxer source;
    QVERIFY(source.open(audio_path_.toStdString(), nullptr, &packets));
    decoder audio;
    QVERIFY(audio.open(source.codec_par(source.audio_index()), &packets, &frames, "Test"));
    audio.stop();
    packets.abort();
    frames.abort();
    std::atomic<bool> finished{false};
    std::thread worker([&]() { audio.run(); finished.store(true); });
    QTest::qSleep(100);
    const bool stopped = finished.load();
    audio.stop();
    worker.join();
    QVERIFY(stopped);
}

void player_tests::audio_subsystem()
{
    SDL_QuitSubSystem(SDL_INIT_AUDIO);
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames;
    av_clock clock;
    sdl_audio_backend audio;
    QVERIFY(audio.init(&frames, &packets, AVRational{1, 44100}, &clock));
    QVERIFY(SDL_WasInit(SDL_INIT_AUDIO) != 0);
    audio.close();
    QCOMPARE(SDL_WasInit(SDL_INIT_AUDIO), Uint32(0));
#ifdef TEST_FFMPEG_FAILURES
    QCOMPARE(audio_changes, 0);
#endif
}

void player_tests::finish_playback_data()
{
    QTest::addColumn<QString>("path");
    QTest::addColumn<int>("error");
    QTest::addColumn<double>("rate");
    QTest::newRow("音视频") << video_path_ << 0 << 1.0;
    QTest::newRow("仅音频") << audio_path_ << 0 << 1.0;
    QTest::newRow("仅视频") << video_only_path_ << 0 << 1.0;
    QTest::newRow("未知时长") << unknown_duration_path_ << 0 << 1.0;
    QTest::newRow("未知时长慢放") << unknown_duration_path_ << 0 << 0.5;
#ifdef TEST_FFMPEG_FAILURES
    QTest::newRow("读取错误") << audio_path_ << AVERROR(EIO) << 1.0;
    QTest::newRow("暂时无数据") << video_path_ << AVERROR(EAGAIN) << 1.0;
#endif
}

void player_tests::finish_playback()
{
    QFETCH(QString, path);
    QFETCH(int, error);
    QFETCH(double, rate);
    if (path == unknown_duration_path_)
    {
        demuxer source;
        QVERIFY(source.open(path.toStdString(), nullptr, nullptr));
        QCOMPARE(source.duration(), 0.0);
    }
    set_playlist({path});
    main_window window;
    for (QAction *action : window.findChildren<QAction *>())
    {
        if (action->data().isValid() && action->data().toDouble() == rate)
        {
            action->trigger();
            break;
        }
    }
#ifdef TEST_FFMPEG_FAILURES
    read_error.store(error);
#endif
    QElapsedTimer elapsed;
    elapsed.start();
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    auto *slider = window.findChild<QSlider *>("seekSlider");
    QTRY_VERIFY_WITH_TIMEOUT(slider->isEnabled(), 2000);
    QTRY_VERIFY_WITH_TIMEOUT(!slider->isEnabled(), 6000);
    if (error == 0)
    {
        QVERIFY(elapsed.elapsed() >= (path == audio_path_ ? 3700 : rate == 0.5 ? 1600 : 700));
    }
}

void player_tests::startup_input()
{
    const auto path = video_only_path_.toStdString();
    playback_session prepared(path, false);
    QVERIFY(!prepared.prepared_for(path, true));
    QVERIFY(!prepared.prepared_for(audio_path_.toStdString(), false));
    QVERIFY(!prepared.open(audio_path_.toStdString(), {}));
    QSignalSpy frames(&prepared, &playback_session::frame_ready);
    QVERIFY(prepared.open(path, {}));
    QVERIFY(frames.wait(2000));
    QVERIFY(!prepared.prepared_for(path, false));

    playback_session next(path);
    QVERIFY(next.prepared_for(path, true));
    QVERIFY(next.prepared_for(path, false));
    QVERIFY(!next.open(audio_path_.toStdString(), {}));
    QSignalSpy next_frames(&next, &playback_session::frame_ready);
    QVERIFY(next.open(path, {}, prepared.release_resources()));
    QVERIFY(next_frames.wait(2000));

    playback_session missing(path + ".missing", false);
    QVERIFY(!missing.open(path + ".missing", {}));
    playback_session cancelled(path, false);
}

void player_tests::stop_from_seek_callback()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    demuxer source;
    QVERIFY(source.open(video_only_path_.toStdString(), &packets, nullptr));
    int completed = -1;
    source.set_seek_cb([&](bool success, double, int serial)
                       {
                           source.stop();
                           if (success)
                           {
                               completed = serial;
                           }
                       });
    source.seek(0.0);
    source.run();
    QCOMPARE(completed, packets.serial());
}

void player_tests::seek_after_eof()
{
    set_playlist({video_path_});
    main_window window;
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    QTest::qSleep(150);
    auto *slider = window.findChild<QSlider *>("seekSlider");
    slider->setValue(0);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_slider_released", Qt::DirectConnection));
    QTest::qWait(50);
    QVERIFY(slider->isEnabled());
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    auto *surface = window.findChild<video_widget *>("videoSurface");
    QTRY_VERIFY_WITH_TIMEOUT(surface->has_frame(), 1000);
    QTRY_VERIFY_WITH_TIMEOUT(!slider->isEnabled(), 3000);
}

void player_tests::very_low_sample_rate()
{
    const QString path = directory_.filePath("low-rate.wav");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "sine=duration=1:sample_rate=1", "-c:a", "pcm_s16le", path});
    playback_session session;
    QVERIFY(session.open(path.toStdString(), {}));
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 4000);
    // 样本太少时跳转后可能没有任何声音输出，时钟仍要走到结尾。
    session.seek(0.0);
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 4000);
}

void player_tests::broken_timestamps_data()
{
    QTest::addColumn<int>("first_offset");
    QTest::addColumn<int>("second_offset");
    QTest::addColumn<bool>("with_audio");
    for (const bool with_audio : {true, false})
    {
        const QByteArray suffix = with_audio ? " 音视频" : " 仅视频";
        QTest::newRow("向前跳" + suffix) << 0 << 5000 << with_audio;
        QTest::newRow("向后跳" + suffix) << 5000 << 0 << with_audio;
        QTest::newRow("从头重复" + suffix) << 0 << 0 << with_audio;
    }
}

void player_tests::broken_timestamps()
{
    QFETCH(int, first_offset);
    QFETCH(int, second_offset);
    QFETCH(bool, with_audio);

    // 首尾相接的两段录像，每段 1.4 秒 35 帧；回跳不足 1 秒时按重叠处理，不属于断裂。
    constexpr int segment_frames = 35;
    const QString path = directory_.filePath("joined.ts");
    QFile joined(path);
    QVERIFY(joined.open(QIODevice::WriteOnly));
    for (const int offset : {first_offset, second_offset})
    {
        const QString segment_path = directory_.filePath("segment.ts");
        QStringList arguments = {"-f", "lavfi", "-i", "testsrc2=size=64x48:rate=25:duration=1.4"};
        if (with_audio)
        {
            arguments += {"-f", "lavfi", "-i", "sine=duration=1.4", "-c:a", "mp2"};
        }
        media_fixture::run_ffmpeg(arguments + QStringList{"-c:v", "mpeg2video", "-output_ts_offset", QString::number(offset), segment_path});
        QFile segment(segment_path);
        QVERIFY(segment.open(QIODevice::ReadOnly));
        joined.write(segment.readAll());
    }
    joined.close();

    playback_session session;
    QList<qint64> frame_times;
    QElapsedTimer elapsed;
    elapsed.start();
    connect(&session, &playback_session::frame_ready, this, [&]() { frame_times.append(elapsed.elapsed()); });
    QVERIFY(session.open(path.toStdString(), {}));
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 5000);
    // 接缝处允许丢一两帧，其余都应显示，且第二段仍按正常速度播放。
    QVERIFY2(frame_times.size() >= 2 * segment_frames - 4, qPrintable(QString::number(frame_times.size())));
    const qint64 second_segment_ms = frame_times.back() - frame_times[segment_frames];
    QVERIFY2(second_segment_ms > 1100 && second_segment_ms < 1900, qPrintable(QString::number(second_segment_ms)));
}

void player_tests::declared_long_frame()
{
    // 幻灯片式视频的一帧可以合法地停留很久，不能当作时间戳断裂。
    safe_queue<std::shared_ptr<media_frame>> frames;
    safe_queue<std::shared_ptr<media_packet>> packets;
    av_clock clock;
    clock.set(0.0, packets.serial());
    video_sync_thread sync(&frames, &packets, AVRational{1, 1}, &clock, video_sync_thread::clock_source::video);
    std::atomic<int> shown{0};
    connect(&sync, &video_sync_thread::frame_ready, &sync, [&]() { ++shown; }, Qt::DirectConnection);
    for (const int64_t pts : {0, 1000})
    {
        auto frame = std::make_shared<media_frame>();
        AVFrame *raw = frame->raw();
        raw->format = AV_PIX_FMT_YUV420P;
        raw->width = 16;
        raw->height = 16;
        QVERIFY(av_frame_get_buffer(raw, 0) >= 0);
        raw->pts = pts;
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 30, 100)
        raw->duration = 1000;
#else
        raw->pkt_duration = 1000;
#endif
        QVERIFY(frames.push(frame));
    }
    sync.start();
    QTest::qSleep(300);
    const int shown_count = shown.load();
    frames.abort();
    sync.stop();
    QVERIFY(sync.wait(1000));
    QCOMPARE(shown_count, 1);
}

void player_tests::statistics_ignore_seek_and_control_frames()
{
    safe_queue<std::shared_ptr<media_frame>> frames;
    safe_queue<std::shared_ptr<media_packet>> packets;
    av_clock clock;
    clock.pause();
    clock.set(1.0, packets.serial());
    video_sync_thread sync(&frames, &packets, AVRational{1, 1}, &clock, video_sync_thread::clock_source::video);

    auto stale = std::make_shared<media_frame>();
    stale->set_serial(-1);
    QVERIFY(frames.push(stale));
    QVERIFY(frames.push(media_frame::create_flush()));
    // 时钟固定在第 1 秒，首帧迟到一秒，第二帧正常输出。
    for (int pts : {0, 1})
    {
        auto frame = std::make_shared<media_frame>();
        AVFrame *raw = frame->raw();
        raw->format = AV_PIX_FMT_YUV420P;
        raw->width = 16;
        raw->height = 16;
        raw->pts = pts;
        QVERIFY(av_frame_get_buffer(raw, 0) >= 0);
        QVERIFY(frames.push(frame));
    }
    QVERIFY(frames.push(media_frame::create_eof()));
    QVERIFY(frames.push(nullptr));
    sync.start();
    QVERIFY(sync.wait(2000));
    QCOMPARE(sync.late_frames(), 1u);
    QCOMPARE(sync.output_frames(), 1u);
}

void player_tests::absurd_duration()
{
    const QString path = directory_.filePath("absurd.avi");
    media_fixture::run_ffmpeg({"-i", video_path_, "-c", "copy", path});
    QFile media(path);
    QVERIFY(media.open(QIODevice::ReadWrite));
    // 视频流头中的 dwScale，改成每帧约 21 亿秒。
    const qsizetype header = media.readAll().indexOf("strh");
    QVERIFY(header > 0);
    QVERIFY(media.seek(header + 28));
    QCOMPARE(media.write(QByteArray::fromHex("ffffff7f01000000")), qint64(8));
    media.close();

    demuxer source;
    QVERIFY(source.open(path.toStdString(), nullptr, nullptr));
    QCOMPARE(source.duration(), 0.0);
}

void player_tests::no_playable_stream()
{
    const QString subtitle_path = directory_.filePath("text.srt");
    QFile subtitle(subtitle_path);
    QVERIFY(subtitle.open(QIODevice::WriteOnly));
    subtitle.write("1\n00:00:00,000 --> 00:00:01,000\ntext\n");
    subtitle.close();
    const QString path = directory_.filePath("subtitle-only.mkv");
    media_fixture::run_ffmpeg({"-i", subtitle_path, path});
    playback_session session;
    QVERIFY(!session.open(path.toStdString(), {}));
}

void player_tests::negative_current_row()
{
    QSettings settings(directory_.filePath("negative.ini"), QSettings::IniFormat);
    settings.setValue("playlists/order", QStringList{"test"});
    settings.setValue("playlists/test/paths", QStringList{"a", "b"});
    settings.setValue("playlists/test/current_row", -5);
    playlist_store store;
    store.load(settings);
    QCOMPARE(store.current_row("test"), -1);

    settings.clear();
    settings.setValue("playlist/paths", QStringList{"a", "b"});
    settings.setValue("playlist/currentRow", -5);
    store.load(settings);
    QCOMPARE(store.current_row(store.active_playlist_id()), -1);
}

void player_tests::adds_many_paths()
{
    playlist_store store;
    store.ensure_default_playlist();
    const QString id = store.active_playlist_id();
    QVERIFY(store.add_paths(id, {"/b", "/a", "", "/b"}));
    QCOMPARE(store.playlist_by_id(id)->paths, QStringList({"/b", "/a"}));
    QCOMPARE(store.current_row(id), 0);
    QVERIFY(!store.add_paths(id, {"/a", ""}));
    QVERIFY(!store.add_paths("missing", {"/c"}));

    QStringList paths;
    for (int index = 0; index < 50000; ++index)
    {
        paths.append(QString("/home/user/videos/a rather long folder name/episode_%1.mp4").arg(index, 6, 10, QChar('0')));
    }
    QElapsedTimer timer;
    timer.start();
    QVERIFY(store.add_paths(id, paths));
    QCOMPARE(store.playlist_by_id(id)->paths.size(), 50002);
    // 逐个扫描整个列表需要一分钟以上。
    QVERIFY(timer.elapsed() < 5000);
}

void player_tests::window_interaction()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    set_playlist({video_path_});
    main_window window;
    window.show();
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    auto *surface = window.findChild<video_widget *>("videoSurface");
    QTRY_VERIFY_WITH_TIMEOUT(surface->has_frame(), 1000);
    QVERIFY(surface->context() != nullptr && surface->context()->isValid());
    const QString screenshot = directory_.filePath("frame.png");
    QVERIFY(surface->capture_frame().save(screenshot));
    QCOMPARE(QImage(screenshot).size(), QSize(64, 48));
    const QPointer<QOpenGLContext> context = surface->context();
    for (bool fullscreen : {true, false, true, false})
    {
        QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_fullscreen", Qt::DirectConnection));
        QCoreApplication::processEvents();
        QCOMPARE(window.isFullScreen(), fullscreen);
        QCOMPARE(surface->window(), &window);
        QVERIFY(context && context->isValid());
        QCOMPARE(surface->context(), context.data());
    }
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_playlist", Qt::DirectConnection));
    QVERIFY(window.findChild<QWidget *>("playlistPanel")->isVisible());
    window.resize(960, 480);
    QCOMPARE(window.findChild<QWidget *>("controlPanel")->height(), 96);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_stop_pressed", Qt::DirectConnection));
}

#ifdef TEST_FFMPEG_FAILURES
void player_tests::slow_open_is_superseded()
{
    set_playlist({audio_path_, other_audio_path_, video_path_});
    main_window window;
    window.execute(player_command::play);
    QTRY_COMPARE(window.status().path, audio_path_);
    auto *slider = window.findChild<QSlider *>("seekSlider");
    slider->setValue(2);
    QCOMPARE(slider->value(), 2);
    block_probe.store(true);
    QElapsedTimer elapsed;
    elapsed.start();
    window.execute(player_command::next);
    QVERIFY(probe_entered.tryAcquire(1, 1000));
    QVERIFY(elapsed.elapsed() < 1000);
    QCOMPARE(slider->value(), 0);
    QCOMPARE(window.findChild<QLabel *>("durationLabel")->text(), QString("00:00:00"));
    window.execute(player_command::next);
    probe_release.release();
    QTRY_COMPARE(window.status().path, video_path_);

    block_probe.store(true);
    window.execute(player_command::previous);
    QVERIFY(probe_entered.tryAcquire(1, 1000));
    window.execute(player_command::stop);
    probe_release.release();
    QTest::qWait(150);
    QVERIFY(window.status().path.isEmpty());
    QCOMPARE(window.status().state, playback_state::stopped);
}

void player_tests::software_decode_budget()
{
    const auto check = [](AVCodecID codec, int width, AVPixelFormat format, AVRational rate, int limit)
    {
        AVCodecParameters stream{};
        stream.codec_type = AVMEDIA_TYPE_VIDEO;
        stream.codec_id = codec;
        stream.format = format;
        stream.width = width;
        stream.height = width * 9 / 16;
        stream.sample_aspect_ratio = {1, 1};
        QCOMPARE(video_budget::software_thread_limit(stream, rate), limit);
        if (!avcodec_find_decoder(codec))
        {
            QWARN("系统 FFmpeg 未提供此解码器，已验证线程上限");
            return;
        }
        decoder video;
        requested_threads = -1;
        QVERIFY(video.open(&stream, nullptr, nullptr, "Video", false, {1, 1000}, rate));
        QCOMPARE(requested_threads, std::min(limit, av_cpu_count()));
    };
    check(AV_CODEC_ID_H264, 1920, AV_PIX_FMT_YUV420P, {30000, 1001}, 4);
    check(AV_CODEC_ID_H264, 3840, AV_PIX_FMT_YUV420P, {24, 1}, 6);
    check(AV_CODEC_ID_HEVC, 3840, AV_PIX_FMT_YUV420P10LE, {30, 1}, 8);
    check(AV_CODEC_ID_H264, 3840, AV_PIX_FMT_YUV420P, {60, 1}, 8);
    check(AV_CODEC_ID_HEVC, 3840, AV_PIX_FMT_YUV420P10LE, {60000, 1001}, 0);
    check(AV_CODEC_ID_HEVC, 3840, AV_PIX_FMT_YUV420P10LE, {0, 1}, 0);
    check(AV_CODEC_ID_HEVC, 3840, AV_PIX_FMT_YUV444P10LE, {24, 1}, 0);
}

void player_tests::browse_before_file_seek_data()
{
    QTest::addColumn<bool>("resume");
    QTest::newRow("在单步位置续播") << true;
    QTest::newRow("替换旧目标和超时回退") << false;
}

void player_tests::browse_before_file_seek()
{
    QFETCH(bool, resume);
    safe_queue<std::shared_ptr<media_packet>> video(1000), audio(1000);
    demuxer source;
    QVERIFY(source.open(video_path_.toStdString(), &video, &audio));
    std::atomic<int> completed{0};
    source.set_seek_cb([&](bool success, double, int) { completed.store(success ? 1 : -1); });
    auto preview = std::make_shared<seek_preview>(seek_preview::startup::deferred);
    auto frame = std::make_shared<media_frame>();
    frame->set_timestamp(20);
    preview->on_first(20, [](auto) { return true; });
    QVERIFY(preview->publish(frame));
    source.seek(0.2, preview);
    std::thread worker([&] { source.run(); });
    const auto stop = qScopeGuard([&]
    {
        source.stop();
        video.abort();
        audio.abort();
        worker.join();
    });
    std::shared_ptr<media_packet> packet;
    QVERIFY(video.pop(packet));
    QVERIFY(packet && packet->flush());
    QVERIFY(packet->seek_target() == 0.2);
    QCOMPARE(packet->take_preview(), preview);
    QVERIFY(audio.empty());
    QCOMPARE(seek_calls.load(), 0);

    if (resume)
    {
        QVERIFY(preview->resume(0.3));
        QVERIFY(!preview->resume(0.4));
        QVERIFY(audio.pop(packet));
        QVERIFY(packet && packet->flush());
        QVERIFY(packet->seek_target() == 0.3);
        QCOMPARE(seek_calls.load(), 1);
        return;
    }

    source.seek(0.4);
    QTRY_COMPARE(completed.load(), 1);
    QCOMPARE(seek_calls.load(), 1);
    QVERIFY(!preview->browsing());

    completed.store(0);
    fail_seek.store(true);
    auto missing = std::make_shared<seek_preview>(seek_preview::startup::deferred);
    source.seek(0.6, missing);
    QTRY_COMPARE(completed.load(), -1);
    QVERIFY(!missing->browsing());
    QCOMPARE(video.serial(), 3);
    QCOMPARE(audio.serial(), video.serial());
}

void player_tests::supersede_blocked_seek()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    demuxer source;
    QVERIFY(source.open(audio_path_.toStdString(), nullptr, &packets));
    QList<double> completed;
    QSemaphore done;
    source.set_seek_cb([&](bool success, double position, int)
                       {
                           if (success)
                           {
                               completed.append(position);
                           }
                           done.release();
                       });
    hold_seek.store(true);
    source.seek(0.0);
    std::thread reader([&]() { source.run(); });
    const bool entered = seek_entered.tryAcquire(1, 2000);
    QElapsedTimer timer;
    timer.start();
    source.seek(1.0);
    const qint64 elapsed = timer.elapsed();
    seek_release.release();
    const bool finished = done.tryAcquire(1, 2000);
    source.stop();
    packets.abort();
    reader.join();
    QVERIFY(entered && finished);
    QVERIFY(elapsed < 1000);
    QCOMPARE(completed, QList<double>{1.0});
}

void player_tests::seek_failure()
{
    safe_queue<std::shared_ptr<media_packet>> packets(1000);
    demuxer source;
    QVERIFY(source.open(audio_path_.toStdString(), nullptr, &packets));
    std::atomic<int> callbacks{0};
    source.set_seek_cb([&](auto...) { ++callbacks; });
    fail_seek.store(true);
    source.seek(2.0);
    std::thread worker([&]() { source.run(); });
    QTest::qSleep(100);
    const bool recovered = packets.push(std::make_shared<media_packet>());
    const int failure_callbacks = callbacks.load();
    fail_seek.store(false);
    source.seek(0.0);
    QElapsedTimer deadline;
    deadline.start();
    while (callbacks.load() < 2 && deadline.elapsed() < 1000)
    {
        QTest::qSleep(1);
    }
    source.stop();
    packets.abort();
    worker.join();
    QVERIFY(recovered);
    QCOMPARE(failure_callbacks, 1);
    QCOMPARE(callbacks.load(), 2);
}

void player_tests::stale_seek_data()
{
    QTest::addColumn<QByteArray>("action");
    QTest::newRow("切换媒体") << QByteArray("on_play_next");
    QTest::newRow("停止媒体") << QByteArray("on_stop_pressed");
}

void player_tests::stale_seek()
{
    QFETCH(QByteArray, action);
    set_playlist({audio_path_, other_audio_path_});
    main_window window;
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    auto *slider = window.findChild<QSlider *>("seekSlider");
    QTRY_VERIFY_WITH_TIMEOUT(slider->isEnabled(), 2000);
    slider->setValue(2);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_slider_released", Qt::DirectConnection));
    QElapsedTimer deadline;
    deadline.start();
    while (seek_calls.load() == 0 && deadline.elapsed() < 1000)
    {
        QTest::qSleep(1);
    }
    QVERIFY(seek_calls.load() > 0);
    QVERIFY(QMetaObject::invokeMethod(&window, action.constData(), Qt::DirectConnection));
    QCOMPARE(slider->value(), 0);
    QCoreApplication::sendPostedEvents(&window, QEvent::MetaCall);
    QCOMPARE(slider->value(), 0);
    QCOMPARE(window.findChild<QLabel *>("timeLabel")->text().left(8), QString("00:00:00"));
}

void player_tests::unsupported_audio_track()
{
    const QString path = directory_.filePath("two-tracks.mkv");
    media_fixture::run_ffmpeg({"-i", video_path_, "-map", "0:v", "-map", "0:a", "-map", "0:a", "-c", "copy", path});
    playback_session session;
    QVERIFY(session.open(path.toStdString(), {}));
    fail_codec_type.store(AVMEDIA_TYPE_AUDIO);
    session.select_audio(session.audio_tracks()[1].stream_index);
    session.seek(0.0);
    // 换到的音轨无法解码时无声播完，不能卡住。
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 5000);

    fail_codec_type.store(-1);
    session.select_audio(session.audio_tracks()[0].stream_index);
    session.seek(0.0);
    QTRY_VERIFY(!session.finished() && session.position() > 0.3);
}

void player_tests::init_failure_data()
{
    QTest::addColumn<int>("stage");
    QTest::newRow("读取流信息") << 0;
    QTest::newRow("视频解码器") << 1;
    QTest::newRow("音频解码器") << 2;
    QTest::newRow("音频设备") << 3;
    QTest::newRow("音频驱动") << 4;
}

void player_tests::init_failure()
{
    QFETCH(int, stage);
    set_playlist({video_path_, audio_path_});
    main_window window;
    fail_stream_info.store(stage == 0);
    fail_codec_type.store(stage == 1 ? AVMEDIA_TYPE_VIDEO : stage == 2 ? AVMEDIA_TYPE_AUDIO : -1);
    SDL_QuitSubSystem(SDL_INIT_AUDIO);
    qputenv("SDL_AUDIODRIVER", stage == 4 ? "invalid-test-driver" : "dummy");
    fail_audio_device.store(stage == 3);
    QTimer::singleShot(0, []()
    {
        for (QWidget *widget : QApplication::topLevelWidgets())
        {
            if (auto *dialog = qobject_cast<QMessageBox *>(widget))
            {
                dialog->accept();
            }
        }
    });
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    fail_stream_info.store(false);
    fail_codec_type.store(-1);
    fail_audio_device.store(false);
    qputenv("SDL_AUDIODRIVER", "dummy");
    QCOMPARE(SDL_WasInit(SDL_INIT_AUDIO), Uint32(0));
    // 音频不可用时仍无声播放视频，其余阶段失败才算打开失败。
    const bool playing_video = stage >= 2;
    QCOMPARE(closed_inputs.load(), playing_video ? 0 : 1);
    QCOMPARE(window.findChild<QSlider *>("seekSlider")->isEnabled(), playing_video);
    if (playing_video)
    {
        QTRY_VERIFY_WITH_TIMEOUT(window.findChild<video_widget *>("videoSurface")->has_frame(), 1000);
    }
    else
    {
        QCOMPARE(window.findChild<QLabel *>("timeLabel")->text(), QString("00:00:00"));
        QCOMPARE(window.findChild<QLabel *>("durationLabel")->text(), QString("00:00:00"));
    }
    QVERIFY(QMetaObject::invokeMethod(&window, "on_play_next", Qt::DirectConnection));
    QTRY_VERIFY_WITH_TIMEOUT(window.findChild<QSlider *>("seekSlider")->isEnabled(), 2000);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_stop_pressed", Qt::DirectConnection));
}
#endif

void player_tests::control_layout()
{
    main_window window;
    window.show();
    auto *panel = window.findChild<QWidget *>("controlPanel");
    auto *play = window.findChild<QWidget *>("playButton");
    QVERIFY(panel != nullptr);
    QVERIFY(play != nullptr);

    // 按屏幕上从左到右的顺序列出一行中的控件。
    const auto controls_in = [&window](const char *row)
    {
        QMap<int, QString> controls;
        auto *container = window.findChild<QWidget *>(row);
        for (const auto *widget : container->findChildren<QWidget *>())
        {
            const QString name = widget->toolTip().isEmpty() ? widget->objectName() : widget->toolTip();
            if (!name.isEmpty())
            {
                controls.insert(widget->mapTo(&window, QPoint()).x(), name);
            }
        }
        return QStringList(controls.values());
    };
    for (const QSize &size : {window.minimumSize(), QSize(1080, 680), QSize(1601, 900)})
    {
        window.resize(size);
        QCoreApplication::processEvents();
        QCOMPARE(window.size(), size);
        QCOMPARE(panel->height(), 96);
        QCOMPARE(controls_in("seekRow"), QStringList({"timeLabel", "seekSlider", "durationLabel"}));
        QCOMPARE(controls_in("controlBar"),
                 QStringList({"静音",
                              "音量，用滚轮或上下键可放大到 150%",
                              "volumePercent",
                              "停止",
                              "播放上一个",
                              "快退 15 秒",
                              "播放/暂停",
                              "快进 15 秒",
                              "播放下一个",
                              "播放速度：1x",
                              "打开媒体",
                              "显示播放列表"}));
        const int center = play->mapTo(&window, play->rect().center()).x();
        QVERIFY2(std::abs(center - window.rect().center().x()) <= 1, qPrintable(QString::number(center)));
    }
}

void player_tests::remove_rows()
{
    QTemporaryDir directory;
    QVERIFY(directory.isValid());

    const QStringList paths = {"a", "b", "c", "d", "e"};
    for (int current = -1; current < paths.size(); ++current)
    {
        for (int mask = 0; mask < (1 << paths.size()); ++mask)
        {
            QSettings settings(directory.filePath("playlist.ini"), QSettings::IniFormat);
            settings.setValue("playlists/order", QStringList{"test"});
            settings.setValue("playlists/test/paths", paths);
            settings.setValue("playlists/test/current_row", current);
            playlist_store store;
            store.load(settings);

            QList<int> rows = {-1, 99};
            QStringList remaining;
            QString expected_current;
            for (int row = 0; row < paths.size(); ++row)
            {
                if ((mask & (1 << row)) != 0)
                {
                    rows.prepend(row);
                    rows.prepend(row);
                    continue;
                }
                remaining.append(paths[row]);
                if (expected_current.isEmpty() && row >= current)
                {
                    expected_current = paths[row];
                }
            }
            if (expected_current.isEmpty() && !remaining.isEmpty())
            {
                expected_current = remaining.back();
            }

            QVERIFY(!store.move_rows("test", rows, "missing"));
            QCOMPARE(store.playlist_by_id("test")->paths, paths);
            QCOMPARE(store.current_row("test"), current);

            playlist_store moved = store;
            const QString target = moved.create_playlist("target");
            moved.add_paths(target, {paths.first()});
            QCOMPARE(moved.move_rows("test", rows, target), mask != 0);
            QCOMPARE(moved.playlist_by_id("test")->paths, remaining);
            QStringList transferred = {paths.first()};
            for (const auto &path : paths)
            {
                if (path != paths.first() && !remaining.contains(path))
                {
                    transferred.append(path);
                }
            }
            QCOMPARE(moved.playlist_by_id(target)->paths, transferred);
            QCOMPARE(store.remove_rows("test", rows), mask != 0);
            const auto *entry = store.playlist_by_id("test");
            QCOMPARE(entry->paths, remaining);
            if (mask == 0)
            {
                QCOMPARE(entry->current_row, current);
            }
            else if (remaining.isEmpty())
            {
                QCOMPARE(entry->current_row, -1);
            }
            else
            {
                QCOMPARE(entry->paths.value(entry->current_row), expected_current);
            }
        }
    }
}

QTEST_MAIN(player_tests)
#include "player_tests.moc"
