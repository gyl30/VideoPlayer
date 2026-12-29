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
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playback_session.h"
#include "playlist_store.h"
#include "video_widget.h"

class seek_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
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
    void paused_seek_reuses_exact_frame();
    void paused_seek_preserves_nonreference_b_frames();
    void buffered_seek_supersedes_pending_delivery();
    void resume_after_blocked_ui_data();
    void resume_after_blocked_ui();
    void all_frames_decoded();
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
    media_fixture::run_ffmpeg({"-i", media_path_, "-c", "copy", "-an", video_only_path_});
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

void seek_tests::paused_seek_reuses_exact_frame()
{
    playback_session session;
    QVERIFY(session.open(video_only_path_.toStdString(), {}));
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
    session.set_paused(false);
    QTRY_VERIFY(shown.last() > 5.0);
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
