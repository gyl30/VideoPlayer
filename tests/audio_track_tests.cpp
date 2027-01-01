#include <QtTest>
#include <QMenu>
#include <QPushButton>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include <cmath>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playback_session.h"
#include "playlist_store.h"

namespace
{
constexpr int k_sample_rate = 44100;
constexpr double k_steady_frequency = 3000.0;
constexpr double k_low_frequency = 150.0;

// 第二条音轨的瞬时频率随媒体时间上升，由音高即可读出播放位置。
double rising_frequency(double position) { return 300.0 + 200.0 * position; }
}    // namespace

class audio_track_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void lists_tracks();
    void switches_sound_data();
    void switches_sound();
    void switches_while_paused();
    void transfers_paused_device();
    void rapid_switches_use_last();
    void switched_track_plays_to_end();
    void menu_switches_track();
    void single_track_disables_menu();
    void delay_moves_sound_data();
    void delay_moves_sound();
    void delay_from_menu();
    void sound_survives_time_break_data();
    void sound_survives_time_break();
    void language_is_remembered();

   private:
    [[nodiscard]] QString path(const QString &name) const { return directory_.filePath(name); }
    // 最近一段输出的频率，SDL 的 disk 驱动按实时节奏把输出写入文件。
    [[nodiscard]] double heard_frequency() const;
    void open_window(const QString &media_path);
    [[nodiscard]] QMenu *audio_menu() const;

    QTemporaryDir directory_;
    std::unique_ptr<main_window> window_;
};

double audio_track_tests::heard_frequency() const
{
    QFile file(path("output.pcm"));
    constexpr qint64 frames = k_sample_rate / 5;
    if (!file.open(QIODevice::ReadOnly) || file.size() < frames * 4 || !file.seek((file.size() / 4 - frames) * 4))
    {
        return 0.0;
    }
    const QByteArray data = file.read(frames * 4);
    const auto *samples = reinterpret_cast<const int16_t *>(data.constData());
    int crossings = 0;
    for (qsizetype i = 2; i < data.size() / 2; i += 2)
    {
        crossings += samples[i - 2] < 0 && samples[i] >= 0 ? 1 : 0;
    }
    return crossings * 5.0;
}

void audio_track_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    // 三条音轨的编码、采样率和声道数都不同。
    const QStringList inputs{"-f",
                             "lavfi",
                             "-i",
                             "testsrc2=size=64x48:rate=25:duration=12",
                             "-f",
                             "lavfi",
                             "-i",
                             "aevalsrc='0.3*sin(2*PI*3000*t)|0.3*sin(2*PI*3000*t)':s=44100:d=12",
                             "-f",
                             "lavfi",
                             "-i",
                             "aevalsrc='0.5*sin(2*PI*(300*t+100*t*t))':s=48000:d=12",
                             "-f",
                             "lavfi",
                             "-i",
                             "aevalsrc='0.5*sin(2*PI*150*t)':s=32000:d=12"};
    const QStringList tracks{"-map",
                             "0",
                             "-map",
                             "1",
                             "-map",
                             "2",
                             "-map",
                             "3",
                             "-c:v",
                             "mpeg4",
                             "-c:a:0",
                             "aac",
                             "-c:a:1",
                             "ac3",
                             "-c:a:2",
                             "aac",
                             "-metadata:s:a:0",
                             "language=chi",
                             "-metadata:s:a:1",
                             "language=eng",
                             "-metadata:s:a:1",
                             "title=Q & A"};
    for (const char *name : {"tracks.mkv", "tracks.mp4", "tracks.ts"})
    {
        media_fixture::run_ffmpeg(inputs + tracks + QStringList{path(name)});
    }
    media_fixture::run_ffmpeg({"-i", path("tracks.mkv"), "-map", "0:a", "-c", "copy", path("audio.mka")});
    media_fixture::run_ffmpeg({"-i", path("tracks.mkv"), "-map", "0:a:0", "-c", "copy", path("single.mka")});
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "testsrc2=size=64x48:rate=60:duration=20",
                               "-f",
                               "lavfi",
                               "-i",
                               "aevalsrc='0.5*sin(2*PI*(300*t+100*t*t))':s=48000:d=20",
                               "-c:v",
                               "mpeg4",
                               "-g",
                               "120",
                               "-c:a",
                               "aac",
                               path("rising.mkv")});
}

void audio_track_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    QFile::remove(path("output.pcm"));
    qputenv("SDL_AUDIODRIVER", "disk");
    qputenv("SDL_DISKAUDIOFILE", path("output.pcm").toUtf8());
}

void audio_track_tests::cleanup() { window_.reset(); }

void audio_track_tests::lists_tracks()
{
    playback_session session;
    QVERIFY(session.open(path("tracks.mkv").toStdString(), {false, 1.0, 100}));
    QStringList names;
    for (const audio_track &track : session.audio_tracks())
    {
        names.append(track.description);
    }
    QCOMPARE(names, QStringList({"中文（AAC · 2 声道）", "英语 Q & A（AC3 · 1 声道）", "音轨 3（AAC · 1 声道）"}));
}

void audio_track_tests::switches_sound_data()
{
    QTest::addColumn<QString>("file");
    for (const char *name : {"tracks.mkv", "tracks.mp4", "tracks.ts", "audio.mka"})
    {
        QTest::newRow(name) << name;
    }
}

void audio_track_tests::switches_sound()
{
    QFETCH(QString, file);
    playback_session session;
    QVERIFY(session.open(path(file).toStdString(), {false, 1.0, 100}));
    const QList<audio_track> tracks = session.audio_tracks();
    QCOMPARE(tracks.size(), 3);
    // ts 不记录默认音轨，自动选中的不一定是第一条。
    if (session.media().audio_index() != tracks[0].stream_index)
    {
        session.select_audio(tracks[0].stream_index);
        session.seek(0.0);
    }
    QTRY_VERIFY(std::abs(heard_frequency() - k_steady_frequency) < 30.0);

    const double before = session.position();
    session.select_audio(tracks[1].stream_index);
    session.seek(before);
    QTRY_COMPARE(session.media().audio_index(), tracks[1].stream_index);
    QTRY_VERIFY(session.position() > before + 1.0);
    // 采样取自最近 0.2 秒，设备另有少量缓冲。
    const double expected = rising_frequency(session.position() - 0.1);
    QVERIFY2(std::abs(heard_frequency() - expected) < 40.0, qPrintable(QString("%1 %2").arg(heard_frequency()).arg(expected)));

    session.select_audio(tracks[2].stream_index);
    session.seek(session.position());
    QTRY_VERIFY(std::abs(heard_frequency() - k_low_frequency) < 15.0);
    session.select_audio(tracks[0].stream_index);
    session.seek(session.position());
    QTRY_VERIFY(std::abs(heard_frequency() - k_steady_frequency) < 30.0);
}

void audio_track_tests::transfers_paused_device()
{
    playback_resources resources;
    {
        playback_session first;
        QVERIFY(first.open(path("tracks.mkv").toStdString(), {false, 1.5, 100}));
        QTRY_VERIFY(std::abs(heard_frequency() - k_steady_frequency) < 30.0);
        first.set_paused(true);
        first.set_volume(0);
        resources = first.release_resources();
        QVERIFY(resources.audio);
    }
    playback_session next;
    QVERIFY(next.open(path("rising.mkv").toStdString(), {false, 1.0, 100}, std::move(resources)));
    QTRY_VERIFY(next.position() > 0.4 && next.position() < 1.0);
    QTRY_VERIFY(std::abs(heard_frequency() - rising_frequency(next.position() - 0.1)) < 40.0);
}

void audio_track_tests::switches_while_paused()
{
    playback_session session;
    QVERIFY(session.open(path("tracks.mkv").toStdString(), {false, 1.0, 100}));
    QTRY_VERIFY(session.position() > 0.5);
    session.set_paused(true);
    const double position = session.position();
    session.select_audio(session.audio_tracks()[2].stream_index);
    session.seek(position);
    QTest::qWait(400);
    QVERIFY(std::abs(session.position() - position) < 0.1);
    session.set_paused(false);
    QTRY_VERIFY(std::abs(heard_frequency() - k_low_frequency) < 15.0);
}

void audio_track_tests::rapid_switches_use_last()
{
    playback_session session;
    QVERIFY(session.open(path("tracks.mkv").toStdString(), {false, 1.0, 100}));
    const QList<audio_track> tracks = session.audio_tracks();
    for (int i = 0; i < 40; ++i)
    {
        session.select_audio(tracks[i % 3].stream_index);
        session.seek(1.0 + (i % 5));
        QTest::qWait(i % 4 * 7);
    }
    session.select_audio(tracks[2].stream_index);
    session.seek(2.0);
    session.seek(3.0);
    QTRY_VERIFY(session.position() > 3.5);
    QTRY_VERIFY(std::abs(heard_frequency() - k_low_frequency) < 15.0);
}

void audio_track_tests::switched_track_plays_to_end()
{
    playback_session session;
    QVERIFY(session.open(path("tracks.mkv").toStdString(), {false, 1.0, 100}));
    session.select_audio(session.audio_tracks()[1].stream_index);
    session.seek(11.0);
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 5000);
}

void audio_track_tests::open_window(const QString &media_path)
{
    QSettings settings("gyl30", "VideoPlayer");
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), {media_path});
    store.save(settings);
    settings.sync();

    window_ = std::make_unique<main_window>();
    window_->show();
    QVERIFY(!audio_menu()->isEnabled());
    QVERIFY(QMetaObject::invokeMethod(window_.get(), "on_toggle_pause", Qt::DirectConnection));
    QVERIFY(window_->findChild<QSlider *>("seekSlider")->isEnabled());
}

QMenu *audio_track_tests::audio_menu() const
{
    for (auto *menu : window_->findChildren<QMenu *>())
    {
        if (menu->title() == "音轨")
        {
            return menu;
        }
    }
    return nullptr;
}

void audio_track_tests::menu_switches_track()
{
    open_window(path("tracks.mkv"));
    QVERIFY(audio_menu()->isEnabled());
    const QList<QAction *> actions = audio_menu()->actions();
    // 三条音轨之后是调整声音时间的三项。
    QCOMPARE(actions.size(), 7);
    QVERIFY(actions[3]->isSeparator());
    QCOMPARE(actions[1]->text(), QString("英语 Q && A（AC3 · 1 声道）"));
    QVERIFY(actions[0]->isChecked());
    QTRY_VERIFY(std::abs(heard_frequency() - k_steady_frequency) < 30.0);

    actions[2]->trigger();
    QVERIFY(actions[2]->isChecked());
    QVERIFY(!actions[0]->isChecked());
    QTRY_VERIFY(std::abs(heard_frequency() - k_low_frequency) < 15.0);

    for (auto *button : window_->findChildren<QPushButton *>())
    {
        if (button->toolTip() == "停止")
        {
            button->click();
        }
    }
    QVERIFY(!audio_menu()->isEnabled());
    QVERIFY(audio_menu()->actions().isEmpty());
}

void audio_track_tests::single_track_disables_menu()
{
    open_window(path("single.mka"));
    QVERIFY(!audio_menu()->isEnabled());
}

void audio_track_tests::delay_moves_sound_data()
{
    QTest::addColumn<double>("delay");
    QTest::addColumn<int>("fps");
    for (const double delay : {-2.0, -0.5, 0.5, 2.0})
    {
        QTest::newRow(qPrintable(QString::number(delay))) << delay << 60;
    }
    QTest::newRow("提前两秒，视频包超过默认队列") << -2.0 << 90;
}

void audio_track_tests::delay_moves_sound()
{
    QFETCH(double, delay);
    QFETCH(int, fps);
    QString input = path("rising.mkv");
    if (fps != 60)
    {
        const QString converted = path("fast.mkv");
        media_fixture::run_ffmpeg({"-i", input, "-vf", QString("fps=%1").arg(fps), "-c:v", "mpeg4", "-g", "120", "-c:a", "copy", converted});
        input = converted;
    }
    playback_session session;
    QVERIFY(session.open(input.toStdString(), {false, 1.0, 100}));
    int frames = 0;
    connect(&session, &playback_session::frame_ready, [&frames]() { ++frames; });
    QTRY_VERIFY(session.position() > 0.3);
    session.set_audio_delay(delay);
    session.seek(5.0);
    QTRY_VERIFY(session.position() > 5.6 && session.position() < 6.5);

    // 声音移动后画面仍按原速播放。
    const double start = session.position();
    frames = 0;
    QElapsedTimer timer;
    timer.start();
    QTest::qWait(2000);
    const double elapsed = static_cast<double>(timer.elapsed()) / 1000.0;
    QVERIFY2(std::abs(session.position() - start - elapsed) < 0.15, qPrintable(QString::number(session.position() - start)));
    QVERIFY2(frames > fps * elapsed * 0.9, qPrintable(QString::number(frames)));
    const double expected = rising_frequency(session.position() - 0.1 - delay);
    QVERIFY2(std::abs(heard_frequency() - expected) < 40.0, qPrintable(QString("%1 %2").arg(heard_frequency()).arg(expected)));

    // 恢复后声音回到原位，片头和片尾也能正常播放。
    session.set_audio_delay(0.0);
    session.seek(10.0);
    QTRY_VERIFY(session.position() > 10.6 && session.position() < 11.5);
    QTRY_VERIFY(std::abs(heard_frequency() - rising_frequency(session.position() - 0.1)) < 40.0);
    session.set_audio_delay(delay);
    session.seek(0.0);
    QTRY_VERIFY(session.position() > 0.2 && session.position() < 3.0);
    session.seek(19.0);
    QTRY_VERIFY_WITH_TIMEOUT(session.finished(), 6000);
}

void audio_track_tests::delay_from_menu()
{
    open_window(path("rising.mkv"));
    QVERIFY(audio_menu()->isEnabled());
    const auto action = [this](const QString &text)
    {
        for (QAction *item : audio_menu()->actions())
        {
            if (item->text().startsWith(text))
            {
                return item;
            }
        }
        return static_cast<QAction *>(nullptr);
    };
    QVERIFY(!action("恢复声音时间")->isEnabled());
    for (int count = 0; count < 5; ++count)
    {
        action("声音推后")->trigger();
    }
    QVERIFY(action("恢复声音时间")->isEnabled());
    const auto offset = [this]() { return (heard_frequency() - rising_frequency(window_->position() - 0.1)) / 200.0; };
    QTRY_VERIFY2(std::abs(offset() + 0.5) < 0.2, qPrintable(QString::number(offset())));
    action("恢复声音时间")->trigger();
    QVERIFY(!action("恢复声音时间")->isEnabled());
    QTRY_VERIFY(std::abs(offset()) < 0.2);
}

void audio_track_tests::sound_survives_time_break_data()
{
    QTest::addColumn<double>("delay");
    QTest::addColumn<double>("target");
    // 目标处应听到的内容在原片中的时刻，断裂发生在第 3 秒。
    QTest::addColumn<double>("content");
    QTest::newRow("提前后断裂前的声音全被跳过") << -2.0 << 2.0 << 4.0;
    QTest::newRow("跳到断开的空白处") << 0.0 << 100.0 << 3.0;
    QTest::newRow("提前并跳到空白处") << -2.0 << 100.0 << 5.0;
}

void audio_track_tests::sound_survives_time_break()
{
    QFETCH(double, delay);
    QFETCH(double, target);
    QFETCH(double, content);
    const QString media = path("break.nut");
    const QString shift = "setpts='if(gte(T,3),PTS+1000/TB,PTS)'";
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "testsrc2=size=64x48:rate=25:duration=8," + shift,
                               "-f",
                               "lavfi",
                               "-i",
                               "aevalsrc='0.5*sin(2*PI*(300*t+100*t*t))':s=48000:d=8,a" + shift,
                               "-vsync",
                               "passthrough",
                               "-c:v",
                               "mpeg4",
                               "-bf",
                               "0",
                               "-c:a",
                               "pcm_s16le",
                               "-f",
                               "nut",
                               media});
    playback_session session;
    QVERIFY(session.open(media.toStdString(), {false, 1.0, 100}));
    session.set_audio_delay(delay);
    session.seek(target);
    QTRY_VERIFY(session.position() > target + 1.0 && session.position() < target + 2.0);
    const double expected = rising_frequency(content + session.position() - target - 0.1);
    QVERIFY2(std::abs(heard_frequency() - expected) < 40.0, qPrintable(QString("%1 %2").arg(heard_frequency()).arg(expected)));
}

void audio_track_tests::language_is_remembered()
{
    open_window(path("tracks.mkv"));
    audio_menu()->actions().at(1)->trigger();
    window_.reset();
    open_window(path("tracks.mp4"));
    QVERIFY(audio_menu()->actions().at(1)->isChecked());
    QTRY_VERIFY(heard_frequency() > 300.0 && heard_frequency() < 1200.0);

    // 选用没有标记的音轨后恢复自动选择。
    audio_menu()->actions().at(2)->trigger();
    window_.reset();
    open_window(path("tracks.mkv"));
    QVERIFY(audio_menu()->actions().at(0)->isChecked());
}

QTEST_MAIN(audio_track_tests)
#include "audio_track_tests.moc"
