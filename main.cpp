#include <QApplication>
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QIcon>
#include <QLibraryInfo>
#include <QStandardPaths>
#include <QTimer>
#include <QTranslator>
#include "log.h"
#include "scoped_exit.h"
#include "main_window.h"
#include "launch_request.h"
#include "single_instance.h"
#include "sleep_inhibitor.h"
#ifdef VIDEOPLAYER_MPRIS
#include "mpris_service.h"
#endif

Q_DECLARE_METATYPE(std::shared_ptr<media_frame>);

static void start(const std::string& app_name) { LOG_INFO("{} start", app_name); }
static void shutdown(const std::string& app_name) { LOG_INFO("{} shutdown", app_name); }

static QString default_log_path()
{
    QString log_dir = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
    if (log_dir.isEmpty())
    {
        log_dir = QDir::currentPath();
    }

    QDir().mkpath(log_dir);
    return QDir(log_dir).filePath(QStringLiteral("VideoPlayer.log"));
}

#if defined(QT_NEEDS_QMAIN)
int qMain(int argc, char* argv[])
#else
int main(int argc, char* argv[])
#endif
{
    std::string app_name(argv[0]);
    QApplication app(argc, argv);
    // 文件选择器的列名和导航操作由 Qt 提供。部分 Linux 发行版只安装了 Qt 5 的中文翻译。
    QTranslator qt_translator;
    if (qt_translator.load("qtbase_zh_CN", QLibraryInfo::path(QLibraryInfo::TranslationsPath)) ||
        qt_translator.load("qtbase_zh_CN", "/usr/share/qt5/translations"))
    {
        app.installTranslator(&qt_translator);
    }
    QCoreApplication::setOrganizationName(QStringLiteral("gyl30"));
    QCoreApplication::setApplicationName(QStringLiteral("VideoPlayer"));
    QApplication::setApplicationDisplayName("视频播放器");
    QApplication::setWindowIcon(QIcon(":/icons/app_icon.svg"));
    init_log(default_log_path().toStdString());
    DEFER(shutdown_log());
    start(app_name);
    DEFER(shutdown(app_name));

    const QList<QUrl> urls = parse_launch_arguments(QCoreApplication::arguments().mid(1), QDir::currentPath());
    single_instance instance(single_instance::default_base_path());
    const instance_role role = instance.acquire(urls);
    if (role != instance_role::primary)
    {
        return role == instance_role::forwarded ? 0 : 1;
    }

    const QString first = urls.isEmpty() ? QString{} : urls.first().toLocalFile();
    main_window window(nullptr, !first.isEmpty() && QFileInfo(first).isFile() ? first : QString{});
    window.setWindowIcon(QIcon(":/icons/app_icon.svg"));
    QObject::connect(&instance, &single_instance::media_requested, &window, &main_window::open_media);
    file_open_filter open_filter;
    app.installEventFilter(&open_filter);
    QObject::connect(&open_filter, &file_open_filter::media_requested, &window, &main_window::open_media);
    sleep_inhibitor inhibitor;
    QObject::connect(&window,
                     &main_window::status_changed,
                     &inhibitor,
                     [&window, &inhibitor]()
                     {
                         const player_status status = window.status();
                         inhibitor.set_active(status.state == playback_state::playing && status.video_visible);
                     });
#ifdef VIDEOPLAYER_MPRIS
    const mpris_service mpris(window);
#endif
    window.show();
    if (!urls.isEmpty())
    {
        QTimer::singleShot(0, &window, [&window, &urls]() { window.open_media(urls); });
    }
    return QApplication::exec();
}
