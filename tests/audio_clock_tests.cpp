#include <QMessageBox>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include <QtTest>
#include <algorithm>
#include <cmath>
#include <mutex>
#include <thread>
#include <vector>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playback_session.h"
#include "video_widget.h"

namespace
{
constexpr int k_sample_rate = 44100;
constexpr int k_loud = 300;

struct shown_frame
{
    double pts;
    double clock;
};

// 与主窗口相同的播放管线，但能直接观察时钟、画面与送往声卡的 PCM。
class playback
{
   public:
    explicit playback(const QString &path)
    {
        if (!source_.open(path.toStdString(), &video_packets_, &audio_packets_) ||
            !audio_decoder_.open(source_.codec_par(source_.audio_index()), &audio_packets_, &audio_frames_, "Audio") ||
            !audio_.init(&audio_frames_, &audio_packets_, source_.time_base(source_.audio_index()), &clock_))
        {
            return;
        }
        const int video = source_.video_index();
        if (video >= 0)
        {
            const AVRational time_base = source_.time_base(video);
            if (!video_decoder_.open(source_.codec_par(video), &video_packets_, &video_frames_, "Video", false))
            {
                return;
            }
            sync_ = std::make_unique<video_sync_thread>(&video_frames_, &video_packets_, time_base, &clock_, video_sync_thread::clock_source::audio);
            QObject::connect(
                sync_.get(),
                &video_sync_thread::frame_ready,
                sync_.get(),
                [this, time_base](const std::shared_ptr<media_frame> &frame)
                {
                    std::lock_guard<std::mutex> lock(shown_mutex_);
                    shown_.push_back({static_cast<double>(frame->raw()->pts) * av_q2d(time_base), clock_.get()});
                },
                Qt::DirectConnection);
            sync_->start();
            threads_.emplace_back([this]() { video_decoder_.run(); });
        }
        threads_.emplace_back([this]() { audio_decoder_.run(); });
        threads_.emplace_back([this]() { source_.run(); });
        opened_ = true;
    }

    ~playback()
    {
        video_decoder_.stop();
        audio_decoder_.stop();
        source_.stop();
        video_packets_.abort();
        audio_packets_.abort();
        video_frames_.abort();
        audio_frames_.abort();
        if (sync_ != nullptr)
        {
            sync_->stop();
            sync_->wait();
        }
        for (std::thread &thread : threads_)
        {
            thread.join();
        }
        audio_.close();
    }

    // 按真实时间观察时钟，返回期间最大的倒退量。
    double watch_clock(double seconds)
    {
        double worst = 0.0;
        double previous = clock_.get();
        QElapsedTimer elapsed;
        elapsed.start();
        while (static_cast<double>(elapsed.elapsed()) < seconds * 1000.0)
        {
            QTest::qSleep(2);
            const double current = clock_.get();
            worst = std::max(worst, previous - current);
            previous = current;
        }
        return worst;
    }

    std::vector<shown_frame> shown()
    {
        std::lock_guard<std::mutex> lock(shown_mutex_);
        return shown_;
    }

    bool opened() const { return opened_; }
    av_clock &clock() { return clock_; }
    sdl_audio_backend &audio() { return audio_; }

   private:
    bool opened_ = false;
    safe_queue<std::shared_ptr<media_packet>> video_packets_{100};
    safe_queue<std::shared_ptr<media_packet>> audio_packets_{100};
    safe_queue<std::shared_ptr<media_frame>> video_frames_{16};
    safe_queue<std::shared_ptr<media_frame>> audio_frames_{64};
    av_clock clock_;
    demuxer source_;
    decoder video_decoder_;
    decoder audio_decoder_;
    std::mutex shown_mutex_;
    std::vector<shown_frame> shown_;
    std::unique_ptr<video_sync_thread> sync_;
    std::vector<std::thread> threads_;
    sdl_audio_backend audio_;
};

int ffmpeg_errors = 0;

void count_ffmpeg_errors(void * /*context*/, int level, const char * /*format*/, va_list /*args*/)
{
    if (level <= AV_LOG_ERROR)
    {
        ++ffmpeg_errors;
    }
}
}    // namespace

class audio_clock_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void clock_does_not_go_back();
    void clock_preserves_serial_floor();
    void unmapped_channels_are_audible();
    void unsupported_format_plays_silence();
    void resume_from_buffered_sample();
    void gap_keeps_sync();
    void late_audio_keeps_opening();
    void rate_change_is_continuous_data();
    void rate_change_is_continuous();
    void rate_change_after_audio_end();
    void audio_failure_plays_video();
    void audio_failure_rejects_audio_file_data();
    void audio_failure_rejects_audio_file();

   private:
    void make_media(const QString &name, const QStringList &arguments);
    [[nodiscard]] QString path(const QString &name) const { return directory_.filePath(name); }
    // 单个声道的采样；SDL 的 disk 驱动按实时节奏把输出写入文件。
    [[nodiscard]] std::vector<int16_t> captured(int channel = 0) const;
    static void set_playlist(const QString &media);
    // 在音频驱动不可用时播放，返回是否未弹出失败提示。
    static bool open_without_audio(main_window &window);

    QTemporaryDir directory_;
};

void audio_clock_tests::make_media(const QString &name, const QStringList &arguments)
{
    media_fixture::run_ffmpeg(arguments + QStringList{path(name)});
}

std::vector<int16_t> audio_clock_tests::captured(int channel) const
{
    QFile file(path("output.pcm"));
    if (!file.open(QIODevice::ReadOnly))
    {
        return {};
    }
    const QByteArray data = file.readAll();
    const auto *samples = reinterpret_cast<const int16_t *>(data.constData());
    std::vector<int16_t> selected;
    for (qsizetype i = channel; i < data.size() / 2; i += 2)
    {
        selected.push_back(samples[i]);
    }
    return selected;
}

void audio_clock_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    // 每帧 12 个采样，仅最后一个声道有声。
    QFile raw(path("channels.raw"));
    QVERIFY(raw.open(QIODevice::WriteOnly));
    std::vector<int16_t> samples(static_cast<size_t>(k_sample_rate) * 12, 0);
    for (size_t i = 0; i < k_sample_rate; ++i)
    {
        samples[(i * 12) + 11] = static_cast<int16_t>(20000.0 * std::sin(static_cast<double>(i) * 0.0627));
    }
    raw.write(reinterpret_cast<const char *>(samples.data()), static_cast<qint64>(samples.size() * sizeof(int16_t)));
    raw.close();
    make_media("channels.wav", {"-f", "s16le", "-ar", "44100", "-ac", "12", "-guess_layout_max", "0", "-i", raw.fileName()});

    const QStringList mkv = {"-c:v", "mpeg4", "-c:a", "pcm_s16le"};
    // 空洞内的 200 个视频包足以占满视频队列并堵住解复用线程。
    make_media("gap.mkv",
               QStringList{"-f",
                           "lavfi",
                           "-i",
                           "testsrc2=size=64x48:rate=100:duration=4.5",
                           "-f",
                           "lavfi",
                           "-i",
                           "sine=duration=4.5:sample_rate=44100,volume=4,aselect='not(between(t,1,3))'"} +
                   mkv);
    make_media("late.mkv",
               QStringList{"-f",
                           "lavfi",
                           "-i",
                           "testsrc2=size=64x48:rate=25:duration=3",
                           "-itsoffset",
                           "1.5",
                           "-f",
                           "lavfi",
                           "-i",
                           "sine=duration=1.5:sample_rate=44100,volume=4"} +
                   mkv);
    make_media("short.mkv",
               QStringList{"-f", "lavfi", "-i", "testsrc2=size=64x48:rate=25:duration=6", "-f", "lavfi", "-i", "sine=duration=0.5"} + mkv);
    make_media(
        "video.mkv",
        {"-f", "lavfi", "-i", "testsrc2=size=64x48:rate=25:duration=3", "-f", "lavfi", "-i", "sine=duration=3", "-c:v", "mpeg4", "-c:a", "aac"});
    // 瞬时频率 300+200t，由音高即可读出媒体时间。
    make_media("chirp.wav", {"-f", "lavfi", "-i", "aevalsrc='0.5*sin(2*PI*(300*t+100*t*t))':s=44100:d=6"});
    make_media("tone.wav", {"-f", "lavfi", "-i", "sine=duration=1"});
    make_media("cover.png", {"-f", "lavfi", "-i", "testsrc2=size=64x48:duration=1", "-frames:v", "1"});
    make_media(
        "cover.m4a",
        {"-i", path("tone.wav"), "-i", path("cover.png"), "-map", "0", "-map", "1", "-c:a", "aac", "-c:v", "copy", "-disposition:v", "attached_pic"});
}

void audio_clock_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    QFile::remove(path("output.pcm"));
    qputenv("SDL_AUDIODRIVER", "disk");
    qputenv("SDL_DISKAUDIOFILE", path("output.pcm").toUtf8());
}

void audio_clock_tests::clock_preserves_serial_floor()
{
    av_clock clock;
    for (int serial = 0; serial < 16; ++serial)
    {
        clock.pause();
        clock.advance(0, serial);
        double expected = 0;
        for (int i = 0; i < 64; ++i)
        {
            const double pts = ((17 * i + serial) % 31) * 0.25;
            clock.set_rate(0.5 + 0.25 * (i % 7));
            clock.advance(pts, serial);
            expected = std::max(expected, pts);
            QCOMPARE(clock.get(), expected);
            QCOMPARE(clock.serial(), serial);
        }
        clock.set(0, serial);
        QCOMPARE(clock.get(), 0.);
        clock.resume();
        QTest::qSleep(2);
        const double before = clock.get();
        clock.resume();
        QVERIFY(clock.get() >= before);
    }
}

void audio_clock_tests::clock_does_not_go_back()
{
    playback player(path("tone.wav"));
    QVERIFY(player.opened());
    const double worst = player.watch_clock(1.2);
    QVERIFY2(worst <= 0.0, qPrintable(QString("倒退 %1 秒").arg(worst)));
}

void audio_clock_tests::unmapped_channels_are_audible()
{
    {
        playback player(path("channels.wav"));
        QVERIFY(player.opened());
        QTRY_VERIFY_WITH_TIMEOUT(player.audio().finished(), 3000);
        QVERIFY(player.clock().get() >= 1.0);
    }
    const std::vector<int16_t> samples = captured(1);
    const auto loud = std::count_if(samples.begin(), samples.end(), [](int16_t sample) { return std::abs(sample) > k_loud; });
    QVERIFY2(loud > k_sample_rate / 2, qPrintable(QString::number(loud)));
}

void audio_clock_tests::unsupported_format_plays_silence()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames;
    for (int i = 0; i < 40; ++i)
    {
        auto frame = std::make_shared<media_frame>();
        AVFrame *raw = frame->raw();
        raw->format = AV_SAMPLE_FMT_S16;
        raw->sample_rate = k_sample_rate;
        raw->nb_samples = 1024;
        raw->pts = static_cast<int64_t>(i) * 1024;
#if LIBAVUTIL_VERSION_MAJOR >= 57
        raw->ch_layout.order = AV_CHANNEL_ORDER_UNSPEC;
        raw->ch_layout.nb_channels = 100;
#else
        raw->channels = 100;
#endif
        QVERIFY(av_frame_get_buffer(raw, 0) >= 0);
        QVERIFY(frames.push(frame));
    }
    QVERIFY(frames.push(media_frame::create_eof()));

    ffmpeg_errors = 0;
    av_log_set_callback(count_ffmpeg_errors);
    av_clock clock;
    sdl_audio_backend audio;
    const bool opened = audio.init(&frames, &packets, AVRational{1, k_sample_rate}, &clock);
    QElapsedTimer elapsed;
    elapsed.start();
    while (opened && !audio.finished() && elapsed.elapsed() < 3000)
    {
        QTest::qSleep(5);
    }
    const qint64 duration = elapsed.elapsed();
    audio.close();
    av_log_set_callback(av_log_default_callback);

    QVERIFY(opened);
    QVERIFY2(duration > 800 && duration < 1300, qPrintable(QString::number(duration)));
    QVERIFY2(ffmpeg_errors < 10, qPrintable(QString::number(ffmpeg_errors)));
}

void audio_clock_tests::resume_from_buffered_sample()
{
    safe_queue<std::shared_ptr<media_packet>> packets;
    safe_queue<std::shared_ptr<media_frame>> frames;
    av_clock clock;
    sdl_audio_backend audio;
    QVERIFY(audio.init(&frames, &packets, AVRational{1, k_sample_rate}, &clock));
    audio.pause(true);
    clock.pause();
    for (int i = 0; i < 40; ++i)
    {
        auto frame = std::make_shared<media_frame>();
        AVFrame *raw = frame->raw();
        raw->format = AV_SAMPLE_FMT_S16;
        raw->sample_rate = k_sample_rate;
        raw->nb_samples = 1024;
        raw->pts = static_cast<int64_t>(i) * raw->nb_samples;
#if LIBAVUTIL_VERSION_MAJOR >= 57
        av_channel_layout_default(&raw->ch_layout, 2);
#else
        raw->channel_layout = AV_CH_LAYOUT_STEREO;
        raw->channels = 2;
#endif
        QVERIFY(av_frame_get_buffer(raw, 0) >= 0);
        // 90 毫秒之前为正，之后为负，分界落在一个 PCM 块内部。
        auto *samples = reinterpret_cast<int16_t *>(raw->data[0]);
        for (int j = 0; j < raw->nb_samples; ++j)
        {
            samples[2 * j] = samples[2 * j + 1] = raw->pts + j < 3969 ? 5000 : -5000;
        }
        QVERIFY(frames.push(frame));
    }
    QVERIFY(!audio.align_paused(2.0));
    QTRY_VERIFY(audio.align_paused(0.09));
    QVERIFY(!audio.align_paused(0.01));
    clock.set(0.09, packets.serial());
    clock.resume();
    audio.pause(false);
    QTest::qWait(200);
    audio.close();
    const auto samples = captured();
    QVERIFY(std::count_if(samples.begin(), samples.end(), [](int16_t v) { return v < -k_loud; }) > 2048);
    QVERIFY(std::none_of(samples.begin(), samples.end(), [](int16_t v) { return v > k_loud; }));
}

void audio_clock_tests::gap_keeps_sync()
{
    std::vector<shown_frame> shown;
    {
        playback player(path("gap.mkv"));
        QVERIFY(player.opened());
        double worst = player.watch_clock(2.0);
        const double in_gap = player.clock().get();
        worst = std::max(worst, player.watch_clock(2.0));
        const double after_gap = player.clock().get();
        QVERIFY2(std::abs(in_gap - 2.0) < 0.15, qPrintable(QString::number(in_gap)));
        QVERIFY2(std::abs(after_gap - 4.0) < 0.15, qPrintable(QString::number(after_gap)));
        QVERIFY2(worst <= 0.0, qPrintable(QString("倒退 %1 秒").arg(worst)));
        shown = player.shown();
    }

    QVERIFY2(shown.size() > 370, qPrintable(QString::number(shown.size())));
    for (const shown_frame &frame : shown)
    {
        QVERIFY2(std::abs(frame.pts - frame.clock) < 0.1, qPrintable(QString("画面 %1 时钟 %2").arg(frame.pts).arg(frame.clock)));
    }

    const std::vector<int16_t> samples = captured();
    size_t silence_begin = 0;
    size_t longest_begin = 0;
    size_t longest = 0;
    for (size_t i = 0; i < samples.size(); ++i)
    {
        if (std::abs(samples[i]) > k_loud)
        {
            if (i - silence_begin > longest)
            {
                longest = i - silence_begin;
                longest_begin = silence_begin;
            }
            silence_begin = i + 1;
        }
    }
    const double begin = static_cast<double>(longest_begin) / k_sample_rate;
    const double duration = static_cast<double>(longest) / k_sample_rate;
    QVERIFY2(std::abs(begin - 1.0) < 0.15 && std::abs(duration - 2.0) < 0.06, qPrintable(QString("静音始于 %1 长 %2").arg(begin).arg(duration)));
}

void audio_clock_tests::late_audio_keeps_opening()
{
    std::vector<shown_frame> shown;
    {
        playback player(path("late.mkv"));
        QVERIFY(player.opened());
        double worst = player.watch_clock(1.0);
        const double opening = player.clock().get();
        QVERIFY2(std::abs(opening - 1.0) < 0.15, qPrintable(QString::number(opening)));
        worst = std::max(worst, player.watch_clock(1.0));
        QVERIFY2(worst <= 0.0, qPrintable(QString("倒退 %1 秒").arg(worst)));
        shown = player.shown();
    }
    QVERIFY2(shown.size() > 45, qPrintable(QString::number(shown.size())));
    QVERIFY(shown.front().pts < 0.01);

    const std::vector<int16_t> samples = captured();
    const auto onset = std::find_if(samples.begin(), samples.end(), [](int16_t sample) { return std::abs(sample) > k_loud; });
    QVERIFY(onset != samples.end());
    const double start = static_cast<double>(onset - samples.begin()) / k_sample_rate;
    QVERIFY2(std::abs(start - 1.5) < 0.15, qPrintable(QString::number(start)));
}

void audio_clock_tests::rate_change_is_continuous_data()
{
    QTest::addColumn<double>("from");
    QTest::addColumn<double>("to");
    QTest::newRow("加速") << 1.0 << 2.0;
    QTest::newRow("减速") << 2.0 << 1.0;
}

void audio_clock_tests::rate_change_is_continuous()
{
    QFETCH(double, from);
    QFETCH(double, to);
    double advanced = 0.0;
    {
        playback player(path("chirp.wav"));
        QVERIFY(player.opened());
        player.audio().set_playback_rate(from);
        player.watch_clock(1.0);
        player.audio().set_playback_rate(to);
        player.watch_clock(0.3);
        const double settled = player.clock().get();
        player.watch_clock(0.7);
        advanced = player.clock().get() - settled;
    }
    QVERIFY2(std::abs(advanced - (0.7 * to)) < 0.12, qPrintable(QString::number(advanced)));

    // 用插值过零点测量每个窗口的频率，换算为所播内容的媒体时间。
    const std::vector<int16_t> samples = captured();
    constexpr size_t window = 2048;
    std::vector<double> heard;
    for (size_t begin = 0; begin + window < samples.size(); begin += window)
    {
        double first = -1.0;
        double last = -1.0;
        int crossings = 0;
        for (size_t i = begin; i < begin + window; ++i)
        {
            const double a = samples[i];
            const double b = samples[i + 1];
            if (a < 0.0 && b >= 0.0)
            {
                last = static_cast<double>(i) + (a / (a - b));
                first = first < 0.0 ? last : first;
                ++crossings;
            }
        }
        if (crossings > 3)
        {
            heard.push_back((((crossings - 1) * k_sample_rate / (last - first)) - 300.0) / 200.0);
        }
    }
    QVERIFY(heard.size() > 30);
    for (size_t i = 1; i < heard.size(); ++i)
    {
        const double step = heard[i] - heard[i - 1];
        QVERIFY2(step > -0.1 && step < 0.25, qPrintable(QString("内容从 %1 秒跳到 %2 秒").arg(heard[i - 1]).arg(heard[i])));
    }
}

void audio_clock_tests::rate_change_after_audio_end()
{
    playback player(path("short.mkv"));
    QVERIFY(player.opened());
    player.watch_clock(1.2);
    player.audio().set_playback_rate(2.0);
    player.watch_clock(0.3);
    const double begin = player.clock().get();
    player.watch_clock(1.0);
    const double advanced = player.clock().get() - begin;
    QVERIFY2(std::abs(advanced - 2.0) < 0.15, qPrintable(QString::number(advanced)));
}

void audio_clock_tests::set_playlist(const QString &media)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), {media});
    QSettings settings("gyl30", "VideoPlayer");
    store.save(settings);
}

bool audio_clock_tests::open_without_audio(main_window &window)
{
    qputenv("SDL_AUDIODRIVER", "invalid-test-driver");
    bool rejected = false;
    QTimer::singleShot(0,
                       &window,
                       [&rejected]()
                       {
                           if (auto *dialog = qobject_cast<QMessageBox *>(QApplication::activeModalWidget()))
                           {
                               rejected = true;
                               dialog->accept();
                           }
                       });
    QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection);
    QCoreApplication::processEvents();
    return !rejected;
}

void audio_clock_tests::audio_failure_plays_video()
{
    set_playlist(path("video.mkv"));
    main_window window;
    QElapsedTimer elapsed;
    elapsed.start();
    QVERIFY(open_without_audio(window));
    auto *slider = window.findChild<QSlider *>("seekSlider");
    QVERIFY(slider->isEnabled());
    QTRY_VERIFY_WITH_TIMEOUT(window.findChild<video_widget *>("videoSurface")->has_frame(), 1000);
    // 音频包多于队列容量，若仍入队则读取会被堵住而无法播完。
    QTRY_VERIFY_WITH_TIMEOUT(!slider->isEnabled(), 5000);
    QVERIFY2(elapsed.elapsed() > 2700, qPrintable(QString::number(elapsed.elapsed())));
}

void audio_clock_tests::audio_failure_rejects_audio_file_data()
{
    QTest::addColumn<QString>("name");
    QTest::newRow("纯音频") << "tone.wav";
    QTest::newRow("带封面") << "cover.m4a";
}

void audio_clock_tests::audio_failure_rejects_audio_file()
{
    QFETCH(QString, name);
    set_playlist(path(name));
    main_window window;
    QVERIFY(!open_without_audio(window));
    QVERIFY(!window.findChild<QSlider *>("seekSlider")->isEnabled());
}

QTEST_MAIN(audio_clock_tests)
#include "audio_clock_tests.moc"
