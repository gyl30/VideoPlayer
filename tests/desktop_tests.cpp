#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusContext>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusVariant>
#include <QProcess>
#include <QSettings>
#include <QSlider>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QtTest>
#include "log.h"
#include "main_window.h"
#include "mpris_service.h"
#include "playlist_store.h"
#include "sleep_inhibitor.h"

// 代替桌面环境的屏幕保护服务。
class fake_screen_saver : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.ScreenSaver")

   public:
    int inhibit_count = 0;
    QList<uint> held;

   public slots:
    Q_SCRIPTABLE uint Inhibit(const QString &, const QString &)
    {
        ++inhibit_count;
        held.append(static_cast<uint>(inhibit_count));
        return held.last();
    }
    Q_SCRIPTABLE void UnInhibit(uint cookie) { held.removeOne(cookie); }
};

// 代替媒体面板，记录收到的通知。
class mpris_listener : public QObject
{
    Q_OBJECT

   public:
    QVariantMap changed;
    QList<qlonglong> seeks;

   public slots:
    void on_changed(const QString &, const QVariantMap &values, const QStringList &) { changed.insert(values); }
    void on_seeked(qlonglong position) { seeks.append(position); }
};

class desktop_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void cleanupTestCase();
    void inhibits_only_while_active();
    void inhibitor_survives_quick_changes();
    void inhibitor_releases_on_destruction();
    void inhibitor_works_without_service();
    void status_reports_visible_video();
    void reports_state();
    void controls_playback();
    void changes_settings();
    void seeks();
    void opens_files();

   private:
    QVariant call(const QString &interface, const QString &method, const QVariantList &arguments = {}, bool expect_error = false);
    void player(const QString &method, const QVariantList &arguments = {}) { call(k_player, method, arguments); }
    QVariant property(const QString &name);
    void set_property(const QString &name, const QVariant &value);
    [[nodiscard]] static QString file_url(const QString &path) { return QUrl::fromLocalFile(path).toString(QUrl::FullyEncoded); }

    static constexpr const char *k_player = "org.mpris.MediaPlayer2.Player";
    QTemporaryDir directory_;
    QString video_path_;
    QString audio_path_;
    QProcess daemon_;
    QString address_;
    std::unique_ptr<main_window> window_;
    std::unique_ptr<mpris_service> service_;
    std::unique_ptr<mpris_listener> listener_;
};

void desktop_tests::initTestCase()
{
    QVERIFY(directory_.isValid());
    QSettings::setDefaultFormat(QSettings::IniFormat);
    QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, directory_.path());
    QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, directory_.path());
    QVERIFY(QSettings("gyl30", "VideoPlayer").fileName().startsWith(directory_.path()));
    set_level("err");

    // 使用私有的会话总线，不影响正在使用的桌面。
    if (QStandardPaths::findExecutable("dbus-daemon").isEmpty())
    {
        QSKIP("系统没有 dbus-daemon");
    }
    daemon_.start("dbus-daemon", {"--session", "--nofork", "--print-address"});
    QVERIFY(daemon_.waitForReadyRead());
    address_ = QString::fromUtf8(daemon_.readLine()).trimmed();
    qputenv("DBUS_SESSION_BUS_ADDRESS", address_.toUtf8());
    QVERIFY(QDBusConnection::sessionBus().isConnected());
    QVERIFY(QDBusConnection::connectToBus(address_, "client").isConnected());

    video_path_ = directory_.filePath("影片 1.mkv");
    audio_path_ = directory_.filePath("sound.wav");
    for (const QStringList &command : {QStringList{"testsrc2=size=64x48:rate=10:duration=60", "-c:v", "mpeg4", video_path_},
                                       QStringList{"sine=duration=30", audio_path_}})
    {
        QProcess ffmpeg;
        ffmpeg.start("ffmpeg", QStringList{"-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i"} + command);
        QVERIFY(ffmpeg.waitForFinished());
        QCOMPARE(ffmpeg.exitCode(), 0);
    }
}

void desktop_tests::init()
{
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
    playlist_store store;
    store.ensure_default_playlist();
    store.add_path(store.active_playlist_id(), video_path_);
    store.add_path(store.active_playlist_id(), audio_path_);
    store.save(settings);
    settings.sync();
    window_ = std::make_unique<main_window>();
    window_->show();
    service_ = std::make_unique<mpris_service>(*window_);
    listener_ = std::make_unique<mpris_listener>();
    QDBusConnection client("client");
    QVERIFY(client.connect("org.mpris.MediaPlayer2.VideoPlayer",
                           "/org/mpris/MediaPlayer2",
                           "org.freedesktop.DBus.Properties",
                           "PropertiesChanged",
                           listener_.get(),
                           SLOT(on_changed(QString, QVariantMap, QStringList))));
    QVERIFY(client.connect(
        "org.mpris.MediaPlayer2.VideoPlayer", "/org/mpris/MediaPlayer2", k_player, "Seeked", listener_.get(), SLOT(on_seeked(qlonglong))));
}

void desktop_tests::cleanup()
{
    listener_.reset();
    service_.reset();
    window_.reset();
}

void desktop_tests::cleanupTestCase()
{
    QDBusConnection::disconnectFromBus("client");
    daemon_.kill();
    daemon_.waitForFinished();
}

QVariant desktop_tests::call(const QString &interface, const QString &method, const QVariantList &arguments, bool expect_error)
{
    QDBusMessage message = QDBusMessage::createMethodCall("org.mpris.MediaPlayer2.VideoPlayer", "/org/mpris/MediaPlayer2", interface, method);
    message.setArguments(arguments);
    // 被调用的对象也在本线程，等待期间须处理事件。
    QDBusPendingCallWatcher watcher(QDBusConnection("client").asyncCall(message));
    QSignalSpy finished(&watcher, &QDBusPendingCallWatcher::finished);
    if (!watcher.isFinished())
    {
        finished.wait();
    }
    if (watcher.isError() != expect_error)
    {
        QTest::qFail(qPrintable(method + " " + watcher.error().message()), __FILE__, __LINE__);
    }
    return watcher.reply().arguments().value(0);
}

QVariant desktop_tests::property(const QString &name)
{
    const QString interface = name == "Fullscreen" || name == "Identity" ? "org.mpris.MediaPlayer2" : k_player;
    return call("org.freedesktop.DBus.Properties", "Get", {interface, name}).value<QDBusVariant>().variant();
}

void desktop_tests::set_property(const QString &name, const QVariant &value)
{
    call("org.freedesktop.DBus.Properties", "Set", {k_player, name, QVariant::fromValue(QDBusVariant(value))});
}

void desktop_tests::inhibits_only_while_active()
{
    fake_screen_saver saver;
    QDBusConnection client("client");
    QVERIFY(client.registerObject("/org/freedesktop/ScreenSaver", &saver, QDBusConnection::ExportScriptableSlots));
    QVERIFY(client.registerService("org.freedesktop.ScreenSaver"));

    sleep_inhibitor inhibitor;
    inhibitor.set_active(true);
    QTRY_COMPARE(saver.held.size(), 1);
    inhibitor.set_active(true);
    QTest::qWait(50);
    QCOMPARE(saver.inhibit_count, 1);
    inhibitor.set_active(false);
    QTRY_COMPARE(saver.held.size(), 0);
    inhibitor.set_active(true);
    QTRY_COMPARE(saver.held.size(), 1);
}

void desktop_tests::inhibitor_survives_quick_changes()
{
    fake_screen_saver saver;
    QDBusConnection client("client");
    QVERIFY(client.registerObject("/org/freedesktop/ScreenSaver", &saver, QDBusConnection::ExportScriptableSlots));
    QVERIFY(client.registerService("org.freedesktop.ScreenSaver"));

    sleep_inhibitor inhibitor;
    inhibitor.set_active(true);
    inhibitor.set_active(false);
    QTRY_COMPARE(saver.inhibit_count, 1);
    QTRY_COMPARE(saver.held.size(), 0);

    inhibitor.set_active(true);
    inhibitor.set_active(false);
    inhibitor.set_active(true);
    QTest::qWait(100);
    QCOMPARE(saver.held.size(), 1);
}

void desktop_tests::inhibitor_releases_on_destruction()
{
    fake_screen_saver saver;
    QDBusConnection client("client");
    QVERIFY(client.registerObject("/org/freedesktop/ScreenSaver", &saver, QDBusConnection::ExportScriptableSlots));
    QVERIFY(client.registerService("org.freedesktop.ScreenSaver"));

    auto inhibitor = std::make_unique<sleep_inhibitor>();
    inhibitor->set_active(true);
    QTRY_COMPARE(saver.held.size(), 1);
    QTest::qWait(50);
    inhibitor.reset();
    QTRY_COMPARE(saver.held.size(), 0);
}

void desktop_tests::inhibitor_works_without_service()
{
    QDBusConnection("client").unregisterService("org.freedesktop.ScreenSaver");
    sleep_inhibitor inhibitor;
    inhibitor.set_active(true);
    QTest::qWait(50);
    inhibitor.set_active(false);
    inhibitor.set_active(true);
}

void desktop_tests::status_reports_visible_video()
{
    QVERIFY(!window_->status().video_visible);
    window_->open_media({QUrl::fromLocalFile(video_path_)});
    QCOMPARE(window_->status().state, playback_state::playing);
    QVERIFY(window_->status().video_visible);
    window_->open_media({QUrl::fromLocalFile(audio_path_)});
    QCOMPARE(window_->status().state, playback_state::playing);
    QVERIFY(!window_->status().video_visible);
}

void desktop_tests::reports_state()
{
    QCOMPARE(property("Identity").toString(), "视频播放器");
    QCOMPARE(property("PlaybackStatus").toString(), "Stopped");
    QCOMPARE(property("CanSeek").toBool(), false);

    player("Play");
    QCOMPARE(property("PlaybackStatus").toString(), "Playing");
    QTRY_COMPARE(listener_->changed.value("PlaybackStatus").toString(), "Playing");
    QCOMPARE(property("CanGoNext").toBool(), true);
    QCOMPARE(property("CanGoPrevious").toBool(), false);

    const QVariantMap metadata = qdbus_cast<QVariantMap>(property("Metadata"));
    QCOMPARE(metadata.value("xesam:title").toString(), "影片 1");
    QCOMPARE(metadata.value("xesam:url").toString(), file_url(video_path_));
    QCOMPARE(metadata.value("mpris:length").toLongLong(), 60000000);
    QVERIFY(metadata.value("mpris:trackid").value<QDBusObjectPath>().path().startsWith("/VideoPlayer/track/"));
    QTRY_VERIFY(property("Position").toLongLong() > 0);
}

void desktop_tests::controls_playback()
{
    player("PlayPause");
    QCOMPARE(property("PlaybackStatus").toString(), "Playing");
    player("Play");
    QCOMPARE(property("PlaybackStatus").toString(), "Playing");
    player("Pause");
    player("Pause");
    QCOMPARE(property("PlaybackStatus").toString(), "Paused");
    player("Next");
    QCOMPARE(QFileInfo(window_->status().path).fileName(), "sound.wav");
    QCOMPARE(property("PlaybackStatus").toString(), "Playing");
    QCOMPARE(property("CanGoNext").toBool(), false);
    player("Next");
    QCOMPARE(QFileInfo(window_->status().path).fileName(), "sound.wav");
    player("Previous");
    QCOMPARE(window_->status().path, video_path_);
    player("Stop");
    QCOMPARE(property("PlaybackStatus").toString(), "Stopped");
    player("Pause");
    QCOMPARE(property("PlaybackStatus").toString(), "Stopped");
}

void desktop_tests::changes_settings()
{
    set_property("Volume", 0.3);
    QCOMPARE(window_->status().volume, 30);
    QTRY_COMPARE(listener_->changed.value("Volume").toDouble(), 0.3);
    set_property("Volume", -5.0);
    QCOMPARE(window_->status().volume, 0);
    set_property("Rate", 1.5);
    QCOMPARE(window_->status().rate, 1.5);
    set_property("Rate", 100.0);
    QCOMPARE(window_->status().rate, 2.0);

    set_property("LoopStatus", "Track");
    QCOMPARE(window_->status().order, play_order::repeat_one);
    set_property("LoopStatus", "Playlist");
    QCOMPARE(window_->status().order, play_order::repeat_all);
    set_property("LoopStatus", "Unknown");
    QCOMPARE(window_->status().order, play_order::repeat_all);
    set_property("Shuffle", true);
    QCOMPARE(window_->status().order, play_order::shuffle);
    QCOMPARE(property("LoopStatus").toString(), "Playlist");
    set_property("Shuffle", false);
    QCOMPARE(property("LoopStatus").toString(), "None");
}

void desktop_tests::seeks()
{
    player("Play");
    const auto track = qdbus_cast<QVariantMap>(property("Metadata")).value("mpris:trackid");
    player("SetPosition", {track, qlonglong{20000000}});
    QTRY_VERIFY(!listener_->seeks.isEmpty());
    QCOMPARE(listener_->seeks.last(), 20000000);
    player("Pause");
    player("Seek", {qlonglong{10000000}});
    QVERIFY(std::abs(property("Position").toLongLong() - 30000000) < 1000000);

    // 过时的曲目和越界的位置不起作用。
    player("SetPosition", {QVariant::fromValue(QDBusObjectPath("/VideoPlayer/track/old")), qlonglong{1000000}});
    player("SetPosition", {track, qlonglong{-1}});
    player("SetPosition", {track, qlonglong{61000000}});
    QVERIFY(std::abs(property("Position").toLongLong() - 30000000) < 1000000);

    player("Seek", {qlonglong{600000000}});
    QCOMPARE(QFileInfo(window_->status().path).fileName(), "sound.wav");
}

void desktop_tests::opens_files()
{
    player("OpenUri", {"https://example.com/a.mp4"});
    QTest::qWait(50);
    QCOMPARE(window_->status().state, playback_state::stopped);
    player("OpenUri", {file_url(audio_path_)});
    QTRY_COMPARE(window_->status().state, playback_state::playing);
    QCOMPARE(QFileInfo(window_->status().path).fileName(), "sound.wav");
}

QTEST_MAIN(desktop_tests)
#include "desktop_tests.moc"
