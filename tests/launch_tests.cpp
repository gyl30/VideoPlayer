#include <QtTest>
#include <QFileOpenEvent>
#include <QDialog>
#include <QLocalSocket>
#include <QProcess>
#include <QPushButton>
#include <QScopeGuard>
#include <QSettings>
#include <QTemporaryDir>
#include <atomic>
#include <memory>
#include <thread>
#include <vector>
#include "launch_request.h"
#include "log.h"
#include "main_window.h"
#include "media_files.h"
#include "playback_session.h"
#include "playlist_store.h"
#include "single_instance.h"

class launch_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void opens_arguments();
    void forwards_to_running_window();
    void starts_together();
    void restarts_after_crash();
    void terminates_while_playing();
    void parses_arguments_data();
    void parses_arguments();
    void file_open_event();
    void forwards_request();
    void rejects_bad_peer_data();
    void rejects_bad_peer();
    void drops_silent_peer();
    void times_out_on_busy_instance();
    void recovers_unverifiable_lock();
    void restricts_socket_access();
    void waits_for_modal_dialog();
    void finds_recorded_video();

   private:
    std::unique_ptr<QProcess> start_player(const QStringList &arguments, const QString &working_directory = {}) const;
    [[nodiscard]] QStringList saved_paths() const;
    [[nodiscard]] QString last_played() const;

    QTemporaryDir media_;
    std::unique_ptr<QTemporaryDir> home_;
    QString first_path_;
    QString second_path_;
};

void launch_tests::initTestCase()
{
    QVERIFY(media_.isValid());
    QSettings::setDefaultFormat(QSettings::IniFormat);
    QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, media_.path());
    QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, media_.path());
    QSettings settings("gyl30", "VideoPlayer");
    QVERIFY(settings.fileName().startsWith(media_.path()));
    set_level("warn");

    QVERIFY(QDir(media_.path()).mkpath("影片 目录/sub"));
    first_path_ = media_.filePath("影片 目录/第一 100%#1.wav");
    second_path_ = media_.filePath("second.wav");
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg", {"-v", "error", "-f", "lavfi", "-i", "sine=duration=60", "-y", second_path_});
    QVERIFY(ffmpeg.waitForFinished());
    QCOMPARE(ffmpeg.exitCode(), 0);
    QVERIFY(QFile::copy(second_path_, first_path_));
    QVERIFY(QFile::copy(second_path_, media_.filePath("影片 目录/sub/nested.wav")));
    QFile text(media_.filePath("影片 目录/note.txt"));
    QVERIFY(text.open(QIODevice::WriteOnly));
}

void launch_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    home_ = std::make_unique<QTemporaryDir>();
    QVERIFY(home_->isValid());
    QVERIFY(QDir(home_->path()).mkdir("run"));
    QVERIFY(QFile::setPermissions(home_->filePath("run"), QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner));
}

std::unique_ptr<QProcess> launch_tests::start_player(const QStringList &arguments, const QString &working_directory) const
{
    QProcessEnvironment environment = QProcessEnvironment::systemEnvironment();
    environment.insert("HOME", home_->path());
    environment.insert("XDG_CONFIG_HOME", home_->filePath("config"));
    environment.insert("XDG_DATA_HOME", home_->filePath("data"));
    environment.insert("XDG_RUNTIME_DIR", home_->filePath("run"));
    environment.insert("QT_QPA_PLATFORM", "offscreen");
    environment.insert("SDL_AUDIODRIVER", "dummy");
    auto process = std::make_unique<QProcess>();
    process->setProcessEnvironment(environment);
    process->setStandardOutputFile(QProcess::nullDevice());
    process->setStandardErrorFile(QProcess::nullDevice());
    if (!working_directory.isEmpty())
    {
        process->setWorkingDirectory(working_directory);
    }
    process->start(VIDEO_PLAYER_EXECUTABLE, arguments);
    return process;
}

QStringList launch_tests::saved_paths() const
{
    QSettings settings(home_->filePath("config/gyl30/VideoPlayer.conf"), QSettings::IniFormat);
    playlist_store store;
    store.load(settings);
    const playlist_entry *entry = store.active_playlist();
    return entry == nullptr ? QStringList() : entry->paths;
}

QString launch_tests::last_played() const
{
    const QSettings settings(home_->filePath("config/gyl30/VideoPlayer.conf"), QSettings::IniFormat);
    return settings.value("history/order").toStringList().value(0);
}

void launch_tests::opens_arguments()
{
    const auto player = start_player(
        {"missing.wav", QUrl::fromLocalFile(first_path_).toString(QUrl::FullyEncoded), "second.wav", "影片 目录/sub"},
        media_.path());
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), first_path_, 8000);
    QCOMPARE(saved_paths(), QStringList({first_path_, second_path_, media_.filePath("影片 目录/sub/nested.wav")}));
    QCOMPARE(player->state(), QProcess::Running);
}

void launch_tests::forwards_to_running_window()
{
    const auto running = start_player({second_path_});
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), second_path_, 8000);

    // 相对路径以第二个进程的工作目录为准。
    const auto later = start_player({QFileInfo(first_path_).fileName()}, QFileInfo(first_path_).path());
    QVERIFY(later->waitForFinished(8000));
    QCOMPARE(later->exitStatus(), QProcess::NormalExit);
    QCOMPARE(later->exitCode(), 0);
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), first_path_, 8000);
    QCOMPARE(saved_paths(), QStringList({second_path_, first_path_}));
    QCOMPARE(running->state(), QProcess::Running);
}

void launch_tests::starts_together()
{
    QStringList paths;
    std::vector<std::unique_ptr<QProcess>> players;
    for (int index = 0; index < 4; ++index)
    {
        paths.append(home_->filePath(QString("%1.wav").arg(index)));
        QVERIFY(QFile::copy(second_path_, paths.last()));
    }
    for (const QString &path : paths)
    {
        players.push_back(start_player({path}));
    }

    const auto running_count = [&players]()
    {
        return std::count_if(players.begin(), players.end(), [](const auto &player) { return player->state() != QProcess::NotRunning; });
    };
    QTRY_COMPARE_WITH_TIMEOUT(running_count(), 1, 8000);
    const auto sorted_paths = [this]()
    {
        QStringList saved = saved_paths();
        saved.sort();
        return saved;
    };
    QTRY_COMPARE_WITH_TIMEOUT(sorted_paths(), paths, 8000);
    QCOMPARE(running_count(), 1);
}

void launch_tests::restarts_after_crash()
{
    const auto crashed = start_player({second_path_});
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), second_path_, 8000);
    crashed->kill();
    QVERIFY(crashed->waitForFinished());

    const auto restarted = start_player({first_path_});
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), first_path_, 4000);
    QCOMPARE(restarted->state(), QProcess::Running);
}

void launch_tests::terminates_while_playing()
{
    const auto player = start_player({first_path_});
    QTRY_COMPARE_WITH_TIMEOUT(last_played(), first_path_, 8000);
    player->terminate();
    QVERIFY(player->waitForFinished(3000));
}

void launch_tests::parses_arguments_data()
{
    QTest::addColumn<QString>("argument");
    QTest::addColumn<QString>("expected");
    const QString encoded = QUrl::fromLocalFile(first_path_).toString(QUrl::FullyEncoded);
    QTest::newRow("绝对路径") << first_path_ << first_path_;
    QTest::newRow("相对路径") << "sub/../第一 100%#1.wav" << first_path_;
    QTest::newRow("目录") << "." << QFileInfo(first_path_).path();
    QTest::newRow("编码 URL") << encoded << first_path_;
    QTest::newRow("localhost URL") << QString(encoded).replace("file://", "file://localhost") << first_path_;
    QTest::newRow("未编码 URL") << "file://" + media_.filePath("影片 目录/sub/nested.wav") << media_.filePath("影片 目录/sub/nested.wav");
    QTest::newRow("不存在") << "missing.wav" << QString();
    QTest::newRow("空参数") << "" << QString();
    QTest::newRow("选项") << "--unknown" << QString();
    QTest::newRow("网络地址") << "https://example.com/a.wav" << QString();
}

void launch_tests::parses_arguments()
{
    QFETCH(QString, argument);
    QFETCH(QString, expected);
    const QList<QUrl> urls = parse_launch_arguments({argument}, QFileInfo(first_path_).path());
    QCOMPARE(urls.size(), expected.isEmpty() ? 0 : 1);
    if (!expected.isEmpty())
    {
        QCOMPARE(urls.first().toLocalFile(), expected);
    }
}

void launch_tests::file_open_event()
{
    file_open_filter filter;
    QSignalSpy requested(&filter, &file_open_filter::media_requested);
    qApp->installEventFilter(&filter);
    QFileOpenEvent event(first_path_);
    QCoreApplication::sendEvent(qApp, &event);
    QCOMPARE(requested.size(), 1);
    QCOMPARE(requested.first().first().value<QList<QUrl>>(), QList<QUrl>({QUrl::fromLocalFile(first_path_)}));
}

void launch_tests::forwards_request()
{
    const QString base_path = home_->filePath("run/player");
    single_instance running(base_path);
    QCOMPARE(running.acquire({}), instance_role::primary);
    QSignalSpy requested(&running, &single_instance::media_requested);

    // 内容超过 socket 缓冲区，覆盖分段读写。
    const QList<QUrl> urls(5000, QUrl::fromLocalFile(first_path_));
    std::atomic<int> role{-1};
    std::thread later([&]() { role = static_cast<int>(single_instance(base_path).acquire(urls)); });
    const auto join = qScopeGuard([&]() { later.join(); });
    QTRY_COMPARE(role.load(), static_cast<int>(instance_role::forwarded));
    QTRY_COMPARE(requested.size(), 1);
    QCOMPARE(requested.first().first().value<QList<QUrl>>(), urls);
}

void launch_tests::rejects_bad_peer_data()
{
    QTest::addColumn<QByteArray>("data");
    QTest::newRow("未知协议") << QByteArray("GET / HTTP/1.1\r\n\r\n");
    QTest::newRow("超出上限") << QByteArray::fromHex("56504c31ffffffff");
    QTest::newRow("非文件 URL") << QByteArray::fromHex("56504c3100000009") + "http://a/";
    QTest::newRow("相对路径") << QByteArray::fromHex("56504c3100000006") + "file:a";
    QTest::newRow("空字符") << QByteArray::fromHex("56504c310000000c") + "file:///a%00";
}

void launch_tests::rejects_bad_peer()
{
    QFETCH(QByteArray, data);
    const QString base_path = home_->filePath("run/player");
    single_instance running(base_path);
    QCOMPARE(running.acquire({}), instance_role::primary);
    QSignalSpy requested(&running, &single_instance::media_requested);

    QLocalSocket peer;
    peer.connectToServer(base_path + ".sock");
    peer.write(data);
    QTRY_COMPARE_WITH_TIMEOUT(peer.state(), QLocalSocket::UnconnectedState, 2000);
    QVERIFY(peer.readAll().isEmpty());
    QCOMPARE(requested.size(), 0);
}

void launch_tests::drops_silent_peer()
{
    const QString base_path = home_->filePath("run/player");
    single_instance running(base_path);
    QCOMPARE(running.acquire({}), instance_role::primary);
    QLocalSocket peer;
    peer.connectToServer(base_path + ".sock");
    peer.write("VPL1");
    QTRY_COMPARE_WITH_TIMEOUT(peer.state(), QLocalSocket::UnconnectedState, 8000);
}

void launch_tests::times_out_on_busy_instance()
{
    const QString base_path = home_->filePath("run/player");
    single_instance running(base_path);
    QCOMPARE(running.acquire({}), instance_role::primary);
    QSignalSpy requested(&running, &single_instance::media_requested);

    // 本线程阻塞期间，已运行的实例无法处理事件。
    QElapsedTimer elapsed;
    elapsed.start();
    QCOMPARE(single_instance(base_path).acquire({QUrl::fromLocalFile(first_path_)}, 500), instance_role::unresponsive);
    QVERIFY(elapsed.elapsed() < 2000);

    // 恢复后仍会处理已送达的请求。
    QTRY_COMPARE(requested.size(), 1);
}

void launch_tests::recovers_unverifiable_lock()
{
    const QString base_path = home_->filePath("run/player");
    QFile lock(base_path + ".lock");
    QVERIFY(lock.open(QIODevice::WriteOnly));
    lock.write("1\nVideoPlayer\nother-host\n");
    lock.close();
    QCOMPARE(single_instance(base_path).acquire({}, 200), instance_role::primary);
}

void launch_tests::restricts_socket_access()
{
    const QString base_path = home_->filePath("run/player");
    single_instance running(base_path);
    QCOMPARE(running.acquire({}), instance_role::primary);
    const QFile::Permissions others = QFile::ReadGroup | QFile::WriteGroup | QFile::ExeGroup | QFile::ReadOther | QFile::WriteOther | QFile::ExeOther;
    QVERIFY(QFileInfo::exists(base_path + ".sock"));
    QCOMPARE(QFile::permissions(base_path + ".sock") & others, QFile::Permissions());
}

void launch_tests::waits_for_modal_dialog()
{
    main_window window;
    window.show();
    QPushButton *manage = nullptr;
    for (QPushButton *button : window.findChildren<QPushButton *>())
    {
        if (button->toolTip() == "管理播放列表")
        {
            manage = button;
        }
    }
    QVERIFY(manage != nullptr);

    QTimer::singleShot(0, &window, [&]() { window.open_media({QUrl::fromLocalFile(second_path_)}); });
    QTimer::singleShot(400, &window, []() { qobject_cast<QDialog *>(QApplication::activeModalWidget())->accept(); });
    manage->click();
    const auto last_opened = []() { return QSettings("gyl30", "VideoPlayer").value("history/order").toStringList().value(0); };
    QTRY_COMPARE(last_opened(), second_path_);

    QSettings settings("gyl30", "VideoPlayer");
    playlist_store store;
    store.load(settings);
    QCOMPARE(store.active_playlist()->paths, QStringList({second_path_}));
}

void launch_tests::finds_recorded_video()
{
    const QTemporaryDir directory;
    const QStringList names{"a.ts", "b.m2ts", "c.MTS", "d.mpg", "e.mpeg", "f.vob", "g.wmv", "h.m4v"};
    QStringList expected;
    for (const QString &name : names)
    {
        const QString path = directory.filePath(name);
        const QString codec = name.endsWith("wmv") ? "wmv2" : (name.endsWith("m4v") ? "mpeg4" : "mpeg2video");
        const QStringList container = name.endsWith("m4v") ? QStringList{"-f", "mp4"} : QStringList();
        QProcess ffmpeg;
        const QStringList source{"-v", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=1", "-c:v", codec};
        ffmpeg.start("ffmpeg", source + container + QStringList{path});
        QVERIFY(ffmpeg.waitForFinished());
        QCOMPARE(ffmpeg.exitCode(), 0);
        playback_session session;
        QVERIFY2(session.open(path.toStdString(), {}), qPrintable(name));
        QVERIFY(session.has_video());
        expected.append(path);
    }

    // 开头残缺的录像仍能认出，同扩展名的源码不算。
    QFile whole(expected.first());
    QVERIFY(whole.open(QIODevice::ReadOnly));
    QFile partial(directory.filePath("partial.ts"));
    QVERIFY(partial.open(QIODevice::WriteOnly));
    partial.write(whole.readAll().mid(100));
    partial.close();
    expected.append(partial.fileName());
    QFile source(directory.filePath("source.ts"));
    QVERIFY(source.open(QIODevice::WriteOnly));
    source.write(QByteArray("export const GREETING = 'G';\n").repeated(200));
    source.close();

    QCOMPARE(collect_media_files_from_directory(directory.path()), expected);
    QCOMPARE(local_media_files_from_urls({QUrl::fromLocalFile(directory.path())}), expected);
    QVERIFY(may_contain_media({QUrl::fromLocalFile(expected.first())}));
    QVERIFY(media_file_dialog_filter().contains("*.m2ts"));
}

QTEST_MAIN(launch_tests)
#include "launch_tests.moc"
