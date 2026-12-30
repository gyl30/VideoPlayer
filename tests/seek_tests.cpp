#include <QApplication>
#include <QDeadlineTimer>
#include <QLabel>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include <QtTest>
#include <algorithm>
#include <cmath>
#include <thread>
#include "frame_history.h"
#include "h264_packet.h"
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playback_session.h"
#include "playlist_store.h"
#include "seek_scheduler.h"
#include "video_widget.h"

class seek_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void navigation_coalesces_until_dispatch();
    void history_evicts_by_bytes();
    void shared_frame_budget();
    void seek_is_exact_data();
    void seek_is_exact();
    void seek_to_end_finishes_data();
    void seek_to_end_finishes();
    void offset_starts_at_zero();
    void paused_seek_updates_picture_data();
    void paused_seek_updates_picture();
    void low_frame_rate_keeps_up();
    void video_read_ahead();
    void paused_seek_read_ahead();
    void paused_seek_reuses_exact_frame_data();
    void paused_seek_reuses_exact_frame();
    void resume_after_buffered_audio_seek();
    void rewind_and_resume();
    void paused_seek_preserves_nonreference_b_frames();
    void buffered_seek_supersedes_pending_delivery();
    void resume_after_blocked_ui_data();
    void resume_after_blocked_ui();
    void all_frames_decoded();
    void held_cuda_frames_keep_hardware_decode_data();
    void held_cuda_frames_keep_hardware_decode();
    void cuda_seek_matches_software_data();
    void cuda_seek_matches_software();
    void idr_detection_is_conservative();
    void audio_starts_at_target();

   private:
    void set_media(const QString &path);
    void toggle_pause(main_window &window);
    void seek(main_window &window, int seconds);
    [[nodiscard]] int picture_level(main_window &window) const;
    [[nodiscard]] double picture_time(main_window &window) const;

   private:
    QTemporaryDir directory_;
    QString media_path_;
    QString video_only_path_;
    QString pcm_path_;
    QString offset_path_;
    QString low_rate_path_;
    QString ramp_path_;
};

namespace
{
constexpr double k_frame_seconds = 0.1;
constexpr double k_last_level = 242.0;
constexpr int k_frame_count = 120;
constexpr int k_duration = 12;

int label_seconds(main_window &window)
{
    const QString text = window.findChild<QLabel *>("timeLabel")->text().left(8);
    return QTime(0, 0).secsTo(QTime::fromString(text, "HH:mm:ss"));
}

// 与 decoder 相同，取第一个能打开的设备。
AVHWDeviceType preferred_h264_device()
{
    const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_H264);
    for (int index = 0; const AVCodecHWConfig *config = codec != nullptr ? avcodec_get_hw_config(codec, index) : nullptr; ++index)
    {
        AVBufferRef *device = nullptr;
        if ((config->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX) != 0 &&
            av_hwdevice_ctx_create(&device, config->device_type, nullptr, nullptr, 0) >= 0)
        {
            av_buffer_unref(&device);
            return config->device_type;
        }
    }
    return AV_HWDEVICE_TYPE_NONE;
}
}  // namespace

void seek_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    media_path_ = directory_.filePath("media.mkv");
    video_only_path_ = directory_.filePath("video-only.mkv");
    offset_path_ = directory_.filePath("offset.ts");
    low_rate_path_ = directory_.filePath("low-rate.mkv");
    ramp_path_ = directory_.filePath("ramp.mka");

    // 亮度随帧号递增，由画面即可读出它在片中的时间；关键帧相隔 10 秒。
    const QStringList video = {"-f", "lavfi", "-i", "color=black:size=64x48:rate=10:duration=12,format=yuv420p,geq=lum='16+1.75*N':cb=128:cr=128"};
    const QStringList audio = {"-f", "lavfi", "-i", "sine=duration=12"};
    const QStringList encode = {"-c:v", "mpeg4", "-q:v", "1", "-g", "100", "-bf", "2", "-sc_threshold", "1000000000"};
    media_fixture::run_ffmpeg(video + audio + encode + QStringList{"-c:a", "aac", media_path_});
    // AAC 编码延迟可能推后视频时间，精确帧命中用无延迟的 PCM 另测。
    pcm_path_ = directory_.filePath("pcm.mkv");
    media_fixture::run_ffmpeg(video + audio + encode + QStringList{"-c:a", "pcm_s16le", pcm_path_});
    media_fixture::run_ffmpeg(video + encode + QStringList{video_only_path_});
    media_fixture::run_ffmpeg(video + audio + encode + QStringList{"-c:a", "mp2", "-output_ts_offset", "100", offset_path_});
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "color=black:size=64x48:rate=1:duration=30,format=yuv420p,geq=lum='16+7*N':cb=128:cr=128",
                               "-f",
                               "lavfi",
                               "-i",
                               "sine=duration=30",
                               "-c:v",
                               "mpeg4",
                               "-q:v",
                               "1",
                               "-c:a",
                               "aac",
                               low_rate_path_});
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "aevalsrc=t/20:sample_rate=44100:duration=10",
                               "-c:a",
                               "flac",
                               "-sample_fmt",
                               "s16",
                               "-frame_size",
                               "4096",
                               ramp_path_});
}

void seek_tests::set_media(const QString &path)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), {path});
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
    store.save(settings);
}

void seek_tests::toggle_pause(main_window &window)
{
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
}

void seek_tests::seek(main_window &window, int seconds)
{
    window.findChild<QSlider *>("seekSlider")->setValue(seconds);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_slider_released", Qt::DirectConnection));
}

int seek_tests::picture_level(main_window &window) const
{
    const QString path = directory_.filePath("frame.png");
    if (!window.findChild<video_widget *>("videoSurface")->capture_frame().save(path))
    {
        return -1;
    }
    return qGray(QImage(path).pixel(32, 24));
}

double seek_tests::picture_time(main_window &window) const
{
    const int level = picture_level(window);
    return level < 0 ? -1.0 : level / k_last_level * (k_frame_count - 1) * k_frame_seconds;
}

void seek_tests::seek_is_exact_data()
{
    QTest::addColumn<QString>("path");
    QTest::newRow("音视频") << media_path_;
    QTest::newRow("仅视频") << video_only_path_;
    QTest::newRow("起始时间不为零") << offset_path_;
}

void seek_tests::seek_is_exact()
{
    QFETCH(QString, path);
    set_media(path);
    main_window window;
    toggle_pause(window);
    QTRY_VERIFY_WITH_TIMEOUT(picture_time(window) >= 0.0, 2000);
    seek(window, 5);

    int distinct = 0;
    double last = -1.0;
    QElapsedTimer elapsed;
    elapsed.start();
    while (elapsed.elapsed() < 1500)
    {
        QTest::qWait(5);
        const int label = label_seconds(window);
        QVERIFY2(label == 5 || label == 6, qPrintable(QString("进度显示 %1 秒").arg(label)));
        const double picture = picture_time(window);
        if (last < 0.0 && picture < 1.0)
        {
            continue;
        }
        QVERIFY2(picture > 4.8 && picture < 6.8, qPrintable(QString("画面位于 %1 秒").arg(picture)));
        QVERIFY2(picture > last - 0.15, qPrintable(QString("画面从 %1 退回 %2").arg(last).arg(picture)));
        distinct += picture > last ? 1 : 0;
        last = picture;
    }
    QVERIFY2(last > 6.0, qPrintable(QString("画面停在 %1 秒").arg(last)));
    QVERIFY2(distinct >= 10, qPrintable(QString("只显示了 %1 帧").arg(distinct)));
}

void seek_tests::seek_to_end_finishes_data()
{
    QTest::addColumn<QString>("path");
    QTest::newRow("音视频") << media_path_;
    QTest::newRow("仅视频") << video_only_path_;
}

void seek_tests::seek_to_end_finishes()
{
    QFETCH(QString, path);
    set_media(path);
    main_window window;
    toggle_pause(window);
    QTRY_VERIFY_WITH_TIMEOUT(picture_time(window) >= 0.0, 2000);
    seek(window, k_duration);
    QTRY_VERIFY_WITH_TIMEOUT(!window.findChild<QSlider *>("seekSlider")->isEnabled(), 2000);
    QCOMPARE(label_seconds(window), k_duration);
}

void seek_tests::offset_starts_at_zero()
{
    set_media(offset_path_);
    main_window window;
    toggle_pause(window);
    QTRY_VERIFY_WITH_TIMEOUT(picture_time(window) > 0.3, 2000);
    QCOMPARE(label_seconds(window), 0);
    QTRY_COMPARE_WITH_TIMEOUT(label_seconds(window), 1, 2000);
    QVERIFY(picture_time(window) < 1.5);
}

void seek_tests::paused_seek_updates_picture_data()
{
    QTest::addColumn<QString>("path");
    QTest::newRow("音视频") << media_path_;
    QTest::newRow("仅视频") << video_only_path_;
    QTest::newRow("无索引") << offset_path_;
}

void seek_tests::paused_seek_updates_picture()
{
    QFETCH(QString, path);
    set_media(path);
    main_window window;
    toggle_pause(window);
    QTRY_VERIFY_WITH_TIMEOUT(picture_time(window) >= 0.0, 2000);
    toggle_pause(window);
    // 等解码器把帧队列填满并堵住。
    QTest::qWait(200);

    for (const int target : {5, 8, 3, 12, 0, 7})
    {
        seek(window, target);
        const double expected = std::min(static_cast<double>(target), (k_frame_count - 1) * k_frame_seconds);
        QTRY_VERIFY2_WITH_TIMEOUT(std::abs(picture_time(window) - expected) < 0.2,
                                  qPrintable(QString("目标 %1 秒，画面位于 %2 秒").arg(target).arg(picture_time(window))),
                                  2000);
        QCOMPARE(label_seconds(window), target);
    }

    for (const int target : {2, 9, 4, 10, 6})
    {
        seek(window, target);
    }
    QTRY_VERIFY_WITH_TIMEOUT(std::abs(picture_time(window) - 6.0) < 0.2, 2000);
    const int level = picture_level(window);
    QTest::qWait(400);
    QCOMPARE(picture_level(window), level);
    QCOMPARE(label_seconds(window), 6);

    toggle_pause(window);
    QTest::qWait(500);
    const double resumed = picture_time(window);
    QVERIFY2(resumed > 6.2 && resumed < 7.0, qPrintable(QString("恢复后画面位于 %1 秒").arg(resumed)));
    QCOMPARE(label_seconds(window), 6);
}

void seek_tests::low_frame_rate_keeps_up()
{
    set_media(low_rate_path_);
    main_window window;
    toggle_pause(window);
    const auto picture_second = [&]() { return static_cast<int>(std::lround((picture_level(window) - 0.5) * 219.0 / 255.0 / 7.0)); };
    QTest::qWait(3500);
    QVERIFY2(std::abs(picture_second() - 3) <= 1, qPrintable(QString("3.5 秒时显示第 %1 帧").arg(picture_second())));
    seek(window, 15);
    QTest::qWait(1500);
    QVERIFY2(std::abs(picture_second() - 16) <= 1, qPrintable(QString("跳转到 15 秒后 1.5 秒显示第 %1 帧").arg(picture_second())));
}

void seek_tests::video_read_ahead()
{
    const QString path = directory_.filePath("4k.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "color=size=3840x2160:rate=60", "-frames:v", "2", "-c:v", "mpeg4", path});
    playback_session small;
    QVERIFY(small.open(video_only_path_.toStdString(), {}));
    QCOMPARE(small.statistics().video.capacity, size_t{16});

    playback_session large;
    QVERIFY(large.open(path.toStdString(), {}));
    const size_t capacity = large.statistics().video.capacity;
    QVERIFY(capacity >= 4);
    QVERIFY(capacity * 3840 * 2160 * 3 / 2 <= 96 * 1024 * 1024);
    const QString film = directory_.filePath("4k-film.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "color=size=3840x2160:rate=24", "-frames:v", "2", "-c:v", "mpeg4", film});
    playback_session slow;
    QVERIFY(slow.open(film.toStdString(), {}));
    QCOMPARE(slow.statistics().video.capacity, size_t{4});
    QVERIFY(slow.statistics().video.capacity < capacity);
    QTRY_COMPARE(slow.statistics().output_frames, 2);
    QTRY_COMPARE(large.statistics().output_frames, 2);
}

void seek_tests::paused_seek_read_ahead()
{
    double shown = -1.0;
    playback_session session;
    QVERIFY(session.open(video_only_path_.toStdString(), {}));
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    connect(&session, &playback_session::frame_ready, this, [&](const std::shared_ptr<media_frame> &frame) { shown = frame->timestamp() * tick; });

    const size_t capacity = session.statistics().video.capacity;
    QTRY_COMPARE(session.statistics().video.count, capacity);
    session.set_paused(true);
    QVERIFY(session.statistics().video.count > 1);
    session.seek(8.0);
    session.seek(3.0);
    QTRY_COMPARE(shown, 3.0);
    QTRY_COMPARE(session.statistics().video.count, size_t{1});

    session.step_forward();
    QTRY_COMPARE(shown, 3.0 + k_frame_seconds);
    QTRY_COMPARE(session.statistics().video.count, size_t{1});
    session.set_paused(false);
    QTRY_COMPARE(session.statistics().video.count, capacity);
    QTRY_VERIFY(shown > 3.0 + k_frame_seconds);
}

void seek_tests::paused_seek_reuses_exact_frame_data()
{
    QTest::addColumn<QString>("path");
    QTest::newRow("仅视频") << video_only_path_;
    QTest::newRow("音视频") << pcm_path_;
}

void seek_tests::paused_seek_reuses_exact_frame()
{
    QFETCH(QString, path);
    playback_session session;
    QVERIFY(session.open(path.toStdString(), {}));
    session.set_paused(true);
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    QList<double> shown;
    int serial = -1;
    connect(&session,
            &playback_session::frame_ready,
            this,
            [&](const std::shared_ptr<media_frame> &frame)
            {
                shown.append(frame->timestamp() * tick);
                serial = frame->serial();
            });

    session.seek(3.0);
    QTRY_VERIFY(!shown.empty());
    QCOMPARE(shown.last(), 3.0);
    QTRY_COMPARE(session.statistics().video.count, size_t{1});
    const int original_serial = serial;
    session.seek(3.1);
    QTRY_COMPARE(shown.last(), 3.1);
    QCOMPARE(serial, original_serial);
    QCOMPARE(session.position(), 3.1);

    session.seek(3.15);
    QTRY_COMPARE(shown.last(), 3.15);
    QVERIFY(serial != original_serial);
    session.step_forward();
    QTRY_COMPARE(shown.last(), 3.2);
    QTRY_COMPARE(session.statistics().video.count, size_t{1});

    shown.clear();
    session.seek(3.3);
    session.seek(5.0);
    QTRY_VERIFY(!shown.empty());
    QCOMPARE(shown.size(), 1);
    QCOMPARE(shown.first(), 5.0);
    QTRY_COMPARE(session.statistics().video.count, size_t{1});
    const int before = serial;
    if (path == pcm_path_)
    {
        session.set_audio_delay(0.2);
    }
    session.seek(5.1);
    QTRY_VERIFY(qFuzzyCompare(shown.last(), 5.1));
    QCOMPARE(serial != before, path == pcm_path_);
    session.set_paused(false);
    QTRY_VERIFY(shown.last() > 5.1);
}

void seek_tests::navigation_coalesces_until_dispatch()
{
    seek_scheduler scheduler;
    using mode = seek_scheduler::mode;
    QSignalSpy ready(&scheduler.timer(), &QTimer::timeout);
    QVERIFY(scheduler.submit(15, mode::navigation));
    QVERIFY(scheduler.dispatch() == mode::navigation);
    QVERIFY(!scheduler.submit(30, mode::navigation));
    QVERIFY(!scheduler.complete());
    QVERIFY(!scheduler.submit(45, mode::navigation));
    QVERIFY(ready.wait(2000));
    QCOMPARE(ready.count(), 1);
    QVERIFY(scheduler.target() == 45);
    QVERIFY(scheduler.dispatch() == mode::navigation);
    QVERIFY(scheduler.complete());
    QVERIFY(!scheduler.target());

    QVERIFY(!scheduler.submit(12, mode::remote));
    QVERIFY(scheduler.submit(8, mode::slider));
    QVERIFY(!scheduler.timer().isActive());
    QVERIFY(scheduler.dispatch() == mode::slider);
    QVERIFY(!scheduler.submit(4, mode::audio_delay));
    scheduler.reset();
    QVERIFY(!scheduler.timer().isActive());
    QVERIFY(!scheduler.target());
    QVERIFY(scheduler.submit(15, mode::navigation));
}

void seek_tests::history_evicts_by_bytes()
{
    frame_history history;
    const auto append = [&](int pts, size_t bytes)
    {
        auto frame = std::make_shared<media_frame>();
        frame->set_serial(7);
        frame->set_timestamp(pts);
        history.append({std::move(frame), double(pts), double(pts), bytes});
    };
    constexpr auto half = video_budget::history_bytes / 2;
    append(1, half);
    append(2, half);
    QVERIFY(!history.seek(1, 8));
    QVERIFY(history.seek(1, 7));
    QVERIFY(history.step(true, 7));
    append(3, 1);
    QVERIFY(!history.seek(1, 7));
    QVERIFY(history.seek(2, 7));
    append(4, video_budget::history_bytes + 1);
    QVERIFY(history.empty());
    QVERIFY(!history.rewound());
}

void seek_tests::shared_frame_budget()
{
    using namespace video_budget;
    safe_queue<std::shared_ptr<media_frame>> queue(16, host_bytes, host_size);
    auto frame = std::make_shared<media_frame>();
    frame->raw()->buf[0] = av_buffer_alloc(4096);
    QVERIFY(frame->raw()->buf[0]);
    QVERIFY(queue.push(frame));
    QCOMPARE(queue.queued_bytes(), size_t{4096});
    QVERIFY(queue.pop(frame));
    QCOMPARE(queue.queued_bytes(), size_t{0});
    QCOMPARE(history_limit(0, host_bytes / 4), host_bytes / 2);
    QCOMPARE(history_limit(host_bytes - 1024, 4096), size_t{1024});
    QCOMPARE(history_limit(host_bytes + 1, 4096), size_t{0});
    QCOMPARE(history_limit(0, 4096), history_bytes);
}

void seek_tests::rewind_and_resume()
{
    playback_session session;
    QVERIFY(session.open(pcm_path_.toStdString(), {}));
    session.set_paused(true);
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    int serial = -1;
    double shown = -1;
    connect(&session, &playback_session::frame_ready, this, [&](const std::shared_ptr<media_frame> &frame)
            {
                shown = frame->timestamp() * tick;
                serial = frame->serial();
            });
    session.seek(3.0);
    QTRY_COMPARE(shown, 3.0);
    const int original = serial;
    for (int i = 31; i <= 35; ++i)
    {
        session.step_forward();
        QTRY_VERIFY(qFuzzyCompare(shown, i / 10.0));
    }
    for (int i = 34; i >= 32; --i)
    {
        QVERIFY(session.replay_previous());
        QTRY_VERIFY(qFuzzyCompare(shown, i / 10.0));
        QCOMPARE(serial, original);
        QCOMPARE(session.position(), shown);
    }
    QVERIFY(!session.replay_previous());
    session.step_forward();
    QTRY_VERIFY(qFuzzyCompare(shown, 3.3));
    QCOMPARE(serial, original);
    session.seek(3.5);
    QTRY_VERIFY(qFuzzyCompare(shown, 3.5));
    QCOMPARE(serial, original);
    session.seek(3.3);
    QTRY_VERIFY(qFuzzyCompare(shown, 3.3));
    QCOMPARE(serial, original);
    session.seek(3.5);
    QVERIFY(session.replay_previous());
    QTRY_VERIFY(qFuzzyCompare(shown, 3.4));
    QVERIFY(session.replay_previous());
    QTRY_VERIFY(qFuzzyCompare(shown, 3.3));
    QCOMPARE(serial, original);
    session.set_paused(false);
    QTRY_VERIFY(serial != original && shown > 3.3);
    QVERIFY(std::abs(session.position() - shown) < 0.2);
    QVERIFY(!session.replay_previous());
}

void seek_tests::resume_after_buffered_audio_seek()
{
    playback_session session;
    QVERIFY(session.open(pcm_path_.toStdString(), {false, 1.0, 100}));
    session.set_paused(true);
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    double shown = -1.0;
    int serial = -1;
    connect(&session, &playback_session::frame_ready, this, [&](const auto &frame)
            {
                shown = frame->timestamp() * tick;
                serial = frame->serial();
            });

    session.seek(3.0);
    QTRY_COMPARE(shown, 3.0);
    const int original_serial = serial;
    for (int frame = 31; frame <= 34; ++frame)
    {
        QTRY_COMPARE(session.statistics().video.count, size_t{1});
        const double target = frame / 10.0;
        session.seek(target);
        QTRY_VERIFY(qFuzzyCompare(shown, target));
        QCOMPARE(serial, original_serial);
    }
    // 连续命中的距离已超出声音队列，恢复时应重新定位，不能从旧声音继续播。
    session.set_paused(false);
    QTRY_VERIFY(shown > 3.5 && session.position() > 3.5);
    QVERIFY(serial != original_serial);
    QVERIFY(std::abs(shown - session.position()) < 0.2);
}

void seek_tests::paused_seek_preserves_nonreference_b_frames()
{
    QProcess encoders;
    encoders.start("ffmpeg", {"-hide_banner", "-encoders"});
    QVERIFY(encoders.waitForFinished());
    if (!encoders.readAllStandardOutput().contains("libx264 "))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    const QString path = directory_.filePath("b-frames.mkv");
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "color=size=64x48:rate=10:duration=2,geq=lum='16+10*N':cb=128:cr=128",
                               "-c:v",
                               "libx264",
                               "-qp",
                               "8",
                               "-x264-params",
                               "bframes=2:b-adapt=0:b-pyramid=none:scenecut=0",
                               path});

    std::shared_ptr<media_frame> shown;
    playback_session session;
    QVERIFY(session.open(path.toStdString(), {}));
    session.set_paused(true);
    connect(&session, &playback_session::frame_ready, this, [&](const auto &frame) { shown = frame; });

    // 900 和 1200 毫秒的 P 帧之间有两张非参考 B 帧，亮度分别为 116 和 126。
    for (const int target : {1050, 1000})
    {
        session.seek(target / 1000.0);
        QTRY_VERIFY_WITH_TIMEOUT(shown && shown->timestamp() == target, 2000);
        QCOMPARE(shown->raw()->pict_type, AV_PICTURE_TYPE_B);
        QVERIFY(std::abs(shown->raw()->data[0][0] - 116) <= 2);

        session.step_forward();
        QTRY_COMPARE_WITH_TIMEOUT(shown->timestamp(), 1100, 2000);
        QCOMPARE(shown->raw()->pict_type, AV_PICTURE_TYPE_B);
        QVERIFY(std::abs(shown->raw()->data[0][0] - 126) <= 2);
    }
}

void seek_tests::buffered_seek_supersedes_pending_delivery()
{
    QList<double> pictures;
    QList<double> completed;
    playback_session session;
    QVERIFY(session.open(video_only_path_.toStdString(), {}));
    session.set_paused(true);
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    connect(&session, &playback_session::frame_ready, this,
            [&](const std::shared_ptr<media_frame> &frame) { pictures.append(frame->timestamp() * tick); });
    connect(&session, &playback_session::seek_finished, this, [&](bool success, double time)
            {
                QVERIFY(success);
                completed.append(time);
            });

    session.seek(2.9);
    QDeadlineTimer deadline(2000);
    while ((!session.previous_frame_position().has_value() || session.statistics().video.count == 0) && !deadline.hasExpired())
    {
        QTest::qSleep(2);
    }
    QVERIFY(!deadline.hasExpired());
    QVERIFY(pictures.empty());
    session.seek(3.0);
    QTRY_VERIFY(!pictures.empty());
    QTRY_VERIFY(!completed.empty());
    QCOMPARE(pictures, QList<double>{3.0});
    QCOMPARE(completed, QList<double>{3.0});
}

void seek_tests::resume_after_blocked_ui_data()
{
    QTest::addColumn<bool>("jump");
    QTest::newRow("恢复时仅交付最新画面") << false;
    QTest::newRow("跳转后不交付旧画面") << true;
}

void seek_tests::resume_after_blocked_ui()
{
    QFETCH(bool, jump);
    QList<double> times;
    playback_session session;
    QVERIFY(session.open(video_only_path_.toStdString(), {}));
    const double tick = av_q2d(session.media().time_base(session.media().video_index()));
    connect(
        &session,
        &playback_session::frame_ready,
        this,
        [&](const std::shared_ptr<media_frame> &frame)
        {
            QCOMPARE(QThread::currentThread(), session.thread());
            times.append(frame->timestamp() * tick);
        },
        Qt::DirectConnection);

    session.seek(k_duration - 0.75);
    QDeadlineTimer deadline(3000);
    while (!session.finished() && !deadline.hasExpired())
    {
        QTest::qSleep(5);
    }
    QVERIFY(session.finished());
    QVERIFY(session.statistics().output_frames >= 6);
    QVERIFY(times.empty());
    if (jump)
    {
        session.set_paused(true);
        session.seek(5.0);
    }
    QTRY_VERIFY(!times.empty());
    QCOMPARE(times.size(), 1);
    QCOMPARE(times.first(), jump ? 5.0 : (k_frame_count - 1) * k_frame_seconds);
}

void seek_tests::all_frames_decoded()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames(1000);
    demuxer source;
    QVERIFY(source.open(video_only_path_.toStdString(), &packets, nullptr));
    decoder video;
    QVERIFY(video.open(source.codec_par(source.video_index()), &packets, &frames, "Test", false));
    std::thread demux_thread([&]() { source.run(); });
    std::thread decode_thread([&]() { video.run(); });
    const auto count_until_eof = [&]()
    {
        int count = 0;
        std::shared_ptr<media_frame> frame;
        while (frames.pop(frame) && frame != nullptr && !frame->eof())
        {
            count += frame->flush() ? 0 : 1;
        }
        return count;
    };
    const int first_pass = count_until_eof();
    source.seek(0.0);
    const int second_pass = count_until_eof();
    source.stop();
    video.stop();
    packets.abort();
    frames.abort();
    demux_thread.join();
    decode_thread.join();
    QCOMPARE(first_pass, k_frame_count);
    QCOMPARE(second_pass, k_frame_count);
}

// 硬解输出 NV12，软解输出 YUV420P。
static bool same_picture(const AVFrame &nv12, const AVFrame &yuv)
{
    bool same = nv12.format == AV_PIX_FMT_NV12 && nv12.width == yuv.width && nv12.height == yuv.height;
    for (int y = 0; same && y < yuv.height; ++y)
    {
        const uint8_t *luma = yuv.data[0] + y * yuv.linesize[0];
        same = std::equal(luma, luma + yuv.width, nv12.data[0] + y * nv12.linesize[0]);
        for (int x = 0; same && x < yuv.width; ++x)
        {
            const uint8_t *chroma = yuv.data[1 + x % 2] + y / 2 * yuv.linesize[1 + x % 2];
            same = nv12.data[1][y / 2 * nv12.linesize[1] + x] == chroma[x / 2];
        }
    }
    return same;
}

// 把 SPS 声明的重排数量由 2 改为 1，与实际画面不符。两者的编码等长。
static bool understate_reordering(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadWrite))
    {
        return false;
    }
    QByteArray data = file.readAll();
    for (qsizetype i = 5; i + 4 < data.size(); ++i)
    {
        const qsizetype size = static_cast<uint8_t>(data[i + 1]) << 8 | static_cast<uint8_t>(data[i + 2]);
        if (static_cast<uint8_t>(data[i]) != 0xE1 || data[i - 5] != 1 || data[i + 3] != 0x67 || i + 3 + size > data.size())
        {
            continue;
        }
        qsizetype bit = (i + 3 + size) * 8 - 1;
        const auto at = [&data](qsizetype index) { return data[index / 8] >> (7 - index % 8) & 1; };
        while (at(bit) == 0)
        {
            --bit;
        }
        // 末尾依次为重排数量 011、缓冲数量 00101 和停止位。
        const qsizetype start = bit - 8;
        const int tail[] = {0, 1, 1, 0, 0, 1, 0, 1, 1};
        for (int k = 0; k < 9; ++k)
        {
            if (at(start + k) != tail[k])
            {
                return false;
            }
        }
        const qsizetype changed = start + 2;
        data[changed / 8] = static_cast<char>(data[changed / 8] & ~(1 << (7 - changed % 8)));
        return file.seek(0) && file.write(data) == data.size();
    }
    return false;
}

void seek_tests::held_cuda_frames_keep_hardware_decode_data()
{
    QTest::addColumn<int>("b_frames");
    QTest::addColumn<QString>("size");
    QTest::newRow("无 B 帧") << 0 << "320x192";
    QTest::newRow("带 B 帧") << 3 << "320x192";
    QTest::newRow("填充底部") << 0 << "320x180";
    QTest::newRow("填充右侧和底部") << 3 << "314x180";
}

// 画面若仍占用解码表面，持有的数量超过表面数后硬解会失败并退回软解。
void seek_tests::held_cuda_frames_keep_hardware_decode()
{
    QFETCH(int, b_frames);
    QFETCH(QString, size);
    if (!media_fixture::has_encoder("libx264"))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    if (preferred_h264_device() != AV_HWDEVICE_TYPE_CUDA)
    {
        QSKIP("此项需要由 CUDA 解码 H.264");
    }
    constexpr int k_frames = 40;
    const QString path = directory_.filePath(QString("cuda%1.mkv").arg(b_frames));
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", QString("testsrc2=size=%1:rate=20").arg(size), "-frames:v", QString::number(k_frames), "-c:v", "libx264",
                               "-pix_fmt", "yuv420p", "-refs", "1", "-bf", QString::number(b_frames), "-g", "20", path});
    const auto decode_twice = [&path](bool hardware)
    {
        safe_queue<std::shared_ptr<media_packet>> packets;
        safe_queue<std::shared_ptr<media_frame>> frames(1000);
        std::vector<std::shared_ptr<media_frame>> held;
        demuxer source;
        decoder video;
        if (!source.open(path.toStdString(), &packets, nullptr) ||
            !video.open(source.codec_par(source.video_index()), &packets, &frames, "Test", hardware))
        {
            return held;
        }
        video.set_cuda_output(true);
        std::thread demux_thread([&]() { source.run(); });
        std::thread decode_thread([&]() { video.run(); });
        for (int pass = 0; pass < 2; ++pass)
        {
            std::shared_ptr<media_frame> frame;
            while (frames.pop(frame) && frame != nullptr && !frame->eof())
            {
                if (!frame->flush())
                {
                    held.push_back(frame);
                }
            }
            if (pass == 0)
            {
                source.seek(0.0);
            }
        }
        source.stop();
        video.stop();
        packets.abort();
        frames.abort();
        demux_thread.join();
        decode_thread.join();
        return held;
    };

    const auto expected = decode_twice(false);
    const auto actual = decode_twice(true);
    QCOMPARE(expected.size(), size_t{2 * k_frames});
    QCOMPARE(actual.size(), expected.size());
    cuda_download_pool downloads;
    for (size_t i = 0; i < actual.size(); ++i)
    {
        QVERIFY2(is_cuda_nv12(actual[i]->raw()), qPrintable(QString("第 %1 帧不是显存画面").arg(i)));
        QCOMPARE(actual[i]->timestamp(), expected[i]->timestamp());
        const auto host = downloads.download(actual[i]->raw());
        QVERIFY(host != nullptr);
        const bool same = same_picture(*host->raw(), *expected[i]->raw());
        QVERIFY2(same, qPrintable(QString("第 %1 帧与软解不一致").arg(i)));
    }
}

void seek_tests::cuda_seek_matches_software_data()
{
    QTest::addColumn<QString>("name");
    QTest::addColumn<QStringList>("options");
    QTest::addColumn<bool>("exact");
    QTest::addColumn<bool>("understated");
    const auto x264 = [](const QString &params) { return QStringList{"-c:v", "libx264", "-g", "20", "-x264-params", params}; };
    QTest::newRow("无 B 帧") << "plain.mkv" << x264("bframes=0:ref=1:scenecut=0") << true << false;
    QTest::newRow("带 B 帧") << "bframes.mkv" << x264("bframes=3:ref=4:b-adapt=0:scenecut=0") << true << false;
    QTest::newRow("最多参考帧") << "refs.mkv" << x264("bframes=3:ref=16:b-adapt=0:scenecut=0") << true << false;
    QTest::newRow("多分片的 TS") << "slices.ts" << x264("bframes=3:ref=4:slices=4:scenecut=0") << true << false;
    QTest::newRow("关键帧不是 IDR") << "open.mkv" << x264("bframes=3:ref=4:b-adapt=0:open-gop=1:scenecut=0") << true << false;
    QTest::newRow("隔行") << "interlaced.mkv" << x264("bframes=3:ref=4:interlaced=1:scenecut=0") << true << false;
    QTest::newRow("少报重排数量") << "understated.mkv" << x264("bframes=3:ref=4:b-adapt=0:scenecut=0") << true << true;
    QTest::newRow("MPEG-2") << "mpeg2.mkv" << QStringList{"-c:v", "mpeg2video", "-q:v", "3", "-g", "20", "-bf", "2"} << false << false;
}

// 播放中途反复跳转，解码器里还留有旧画面，输出须与软解逐帧一致。
void seek_tests::cuda_seek_matches_software()
{
    QFETCH(QString, name);
    QFETCH(QStringList, options);
    QFETCH(bool, exact);
    QFETCH(bool, understated);
    if (!media_fixture::has_encoder("libx264"))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    if (preferred_h264_device() != AV_HWDEVICE_TYPE_CUDA)
    {
        QSKIP("此项需要由 CUDA 解码 H.264");
    }
    const QString path = directory_.filePath("seek-" + name);
    media_fixture::run_ffmpeg(QStringList{"-f", "lavfi", "-i", "testsrc2=size=320x192:rate=20", "-frames:v", "100", "-pix_fmt", "yuv420p"} + options +
                              QStringList{path});
    QVERIFY(!understated || understate_reordering(path));

    struct result
    {
        std::vector<std::shared_ptr<media_frame>> frames;
        bool hardware = false;
        bool finished = false;
    };
    const auto decode = [&path](bool hardware)
    {
        result output;
        safe_queue<std::shared_ptr<media_packet>> packets;
        safe_queue<std::shared_ptr<media_frame>> frames(3);
        demuxer source;
        decoder video;
        if (!source.open(path.toStdString(), &packets, nullptr) ||
            !video.open(source.codec_par(source.video_index()), &packets, &frames, "Test", hardware, source.time_base(source.video_index())))
        {
            return output;
        }
        video.set_cuda_output(true);
        std::thread demux_thread([&]() { source.run(); });
        std::thread decode_thread([&]() { video.run(); });
        std::shared_ptr<media_frame> frame;
        const auto collect = [&](size_t count)
        {
            const int serial = packets.serial();
            for (size_t received = 0; received < count && frames.pop(frame) && frame != nullptr;)
            {
                if (frame->serial() != serial || frame->flush())
                {
                    continue;
                }
                if (frame->eof())
                {
                    output.finished = true;
                    return;
                }
                output.frames.push_back(frame);
                ++received;
            }
        };
        collect(7);
        // 依次为向后、向前、同一组内、连续跳转，最后播完再跳转一次。
        for (const double target : {2.55, 0.35, 1.2, 1.45, 3.0})
        {
            source.seek(target);
            collect(6);
        }
        source.seek(0.5);
        source.seek(4.2);
        output.finished = false;
        collect(1000);
        const bool drained = output.finished;
        output.finished = false;
        source.seek(3.95);
        collect(1000);
        output.finished = output.finished && drained;
        source.stop();
        video.stop();
        packets.abort();
        frames.abort();
        demux_thread.join();
        decode_thread.join();
        output.hardware = video.using_hardware_decode();
        return output;
    };

    const result expected = decode(false);
    const result actual = decode(true);
    QVERIFY(expected.finished);
    QVERIFY(actual.finished);
    QVERIFY(actual.hardware);
    QVERIFY(expected.frames.size() > 50);
    QCOMPARE(actual.frames.size(), expected.frames.size());
    cuda_download_pool downloads;
    for (size_t i = 0; i < actual.frames.size(); ++i)
    {
        QCOMPARE(actual.frames[i]->timestamp(), expected.frames[i]->timestamp());
        const AVFrame *raw = actual.frames[i]->raw();
        const auto host = raw->hw_frames_ctx != nullptr ? downloads.download(raw) : actual.frames[i];
        QVERIFY(host != nullptr);
        QVERIFY2(!exact || same_picture(*host->raw(), *expected.frames[i]->raw()), qPrintable(QString("第 %1 帧与软解不一致").arg(i)));
    }
}

void seek_tests::idr_detection_is_conservative()
{
    const QByteArray avcc = QByteArray::fromHex("01640028ffe100");
    const auto detect = [](QByteArray data, const QByteArray &extradata, int flags = 0, bool new_extradata = false)
    {
        AVPacket *packet = av_packet_alloc();
        const bool ready = av_new_packet(packet, static_cast<int>(data.size())) >= 0 &&
                           (!new_extradata || av_packet_new_side_data(packet, AV_PKT_DATA_NEW_EXTRADATA, 8) != nullptr);
        bool found = false;
        if (ready)
        {
            std::copy(data.cbegin(), data.cend(), packet->data);
            packet->flags |= flags;
            found = starts_with_idr(*packet, reinterpret_cast<const uint8_t *>(extradata.constData()), static_cast<int>(extradata.size()));
        }
        av_packet_free(&packet);
        return found;
    };
    const auto hex = [](const char *text) { return QByteArray::fromHex(text); };
    // SEI 之后是两个 IDR 分片。
    const QByteArray idr = hex("0000000206050000000265880000000265b8");
    QVERIFY(detect(idr, avcc));
    QVERIFY(!detect(idr, avcc, AV_PKT_FLAG_CORRUPT));
    QVERIFY(!detect(idr, avcc, 0, true));
    QVERIFY(!detect(idr.chopped(1), avcc));
    QVERIFY(!detect(idr + hex("00"), avcc));
    QVERIFY(!detect(idr + hex("00000000"), avcc));
    QVERIFY(!detect(idr + hex("ffffffff65"), avcc));
    QVERIFY(!detect(idr + hex("000000024188"), avcc));
    QVERIFY(!detect(hex("000000024188"), avcc));
    QVERIFY(!detect(hex("000000020605"), avcc));
    QVERIFY(!detect(hex(""), avcc));

    QVERIFY(detect(hex("00000001091000000001674d000001658880"), {}));
    QVERIFY(!detect(hex("0000000109100000014188800000016588"), {}));
    QVERIFY(!detect(hex("0000010605"), {}));
    QVERIFY(!detect(hex("000001"), {}));
    AVPacket *empty = av_packet_alloc();
    QVERIFY(!starts_with_idr(*empty, nullptr, 0));
    av_packet_free(&empty);
}

void seek_tests::audio_starts_at_target()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames;
    demuxer source;
    QVERIFY(source.open(ramp_path_.toStdString(), nullptr, &packets));
    decoder audio;
    const int index = source.audio_index();
    QVERIFY(audio.open(source.codec_par(index), &packets, &frames, "Test", false, source.time_base(index)));
    constexpr double target = 5.01;
    source.seek(target);
    std::thread demux_thread([&]() { source.run(); });
    std::thread decode_thread([&]() { audio.run(); });
    std::shared_ptr<media_frame> frame;
    bool popped = frames.pop(frame);
    while (popped && frame != nullptr && frame->flush())
    {
        popped = frames.pop(frame);
    }
    source.stop();
    audio.stop();
    packets.abort();
    frames.abort();
    demux_thread.join();
    decode_thread.join();
    QVERIFY(popped && frame != nullptr && !frame->eof());
    // 采样值等于时间除以 20，直接反映声音内容的位置。
    const double content = static_cast<double>(*reinterpret_cast<const int16_t *>(frame->raw()->data[0])) / 32768.0 * 20.0;
    QVERIFY2(std::abs(content - target) < 0.002, qPrintable(QString("声音内容位于 %1 秒").arg(content)));
    const double timestamp = static_cast<double>(frame->raw()->pts) * av_q2d(source.time_base(index));
    QVERIFY2(std::abs(timestamp - target) < 0.002, qPrintable(QString("时间戳为 %1 秒").arg(timestamp)));
}

QTEST_MAIN(seek_tests)
#include "seek_tests.moc"
