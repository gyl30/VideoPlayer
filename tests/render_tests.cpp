#include <QAbstractButton>
#include <QApplication>
#include <QFileDialog>
#include <QLineEdit>
#include <QMessageBox>
#include <QProcess>
#include <QTemporaryDir>
#include <QTimer>
#include <QtEndian>
#include <QtTest>
#include "log.h"
#include "main_window.h"
#include "video_scaler.h"
#include "video_widget.h"

extern "C"
{
#include <libavutil/display.h>
}

namespace
{
bool near_color(const QColor &actual, const QColor &expected, int tolerance)
{
    return std::abs(actual.red() - expected.red()) <= tolerance && std::abs(actual.green() - expected.green()) <= tolerance &&
           std::abs(actual.blue() - expected.blue()) <= tolerance;
}

QString describe(const QColor &actual, const QColor &expected)
{
    return QString("实际 %1，期望 %2").arg(actual.name(), expected.name());
}

QColor quadrant_color(const QImage &image, const QRect &area, int index)
{
    return image.pixelColor(area.left() + area.width() * (index % 2 == 0 ? 1 : 3) / 4, area.top() + area.height() * (index < 2 ? 1 : 3) / 4);
}

QRect content_rect(const QImage &image)
{
    QRect content;
    for (int y = 0; y < image.height(); ++y)
    {
        for (int x = 0; x < image.width(); ++x)
        {
            // 四周的填充色最亮约为 153，画面中的纯色都有一个分量接近 255。
            const QColor color = image.pixelColor(x, y);
            if (std::max({color.red(), color.green(), color.blue()}) > 200)
            {
                content |= QRect(x, y, 1, 1);
            }
        }
    }
    return content;
}

// 直接改写 MP4 轨道头中的显示矩阵，不依赖 ffmpeg 各版本不同的旋转参数。
bool write_display_rotation(const QString &path, int clockwise)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadWrite))
    {
        return false;
    }
    const auto header = file.readAll().indexOf("tkhd");
    if (header < 0)
    {
        return false;
    }
    int32_t matrix[9];
    av_display_rotation_set(matrix, clockwise);
    for (int32_t &value : matrix)
    {
        value = qToBigEndian(value);
    }
    return file.seek(header + 44) && file.write(reinterpret_cast<const char *>(matrix), sizeof(matrix)) == sizeof(matrix);
}
}  // namespace

class render_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void display_frame_shares_pixels_data();
    void display_frame_shares_pixels();
    void display_frame_flips_inverted_source();
    void color_data();
    void color();
    void rotation_data();
    void rotation();
    void display_ratio_data();
    void display_ratio();
    void screenshot_moment();
    void screenshot_overwrite_data();
    void screenshot_overwrite();
    void screen_color_after_fullscreen();
    void screen_geometry_data();
    void screen_geometry();
    void margins_follow_picture_color();

   private:
    void run_ffmpeg(const QStringList &arguments);
    void make_quadrants(const QString &path, const QStringList &output_options);
    void set_playlist(const QString &path);
    void play(main_window &window);
    QImage screenshot(const main_window &window);
    QTemporaryDir directory_;
};

void render_tests::initTestCase()
{
    QVERIFY(directory_.isValid());
    QSettings::setDefaultFormat(QSettings::IniFormat);
    QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, directory_.path());
    QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, directory_.path());
    QSettings settings("gyl30", "VideoPlayer");
    QVERIFY(settings.fileName().startsWith(directory_.path()));
    set_level("warn");
}

void render_tests::display_frame_shares_pixels_data()
{
    QTest::addColumn<int>("format");
    QTest::addColumn<int>("range");
    QTest::addColumn<int>("expected_range");
    QTest::newRow("未标记范围") << int(AV_PIX_FMT_YUV420P) << int(AVCOL_RANGE_UNSPECIFIED) << int(AVCOL_RANGE_MPEG);
    QTest::newRow("标记为全范围") << int(AV_PIX_FMT_YUV420P) << int(AVCOL_RANGE_JPEG) << int(AVCOL_RANGE_JPEG);
    QTest::newRow("全范围像素格式") << int(AV_PIX_FMT_YUVJ420P) << int(AVCOL_RANGE_UNSPECIFIED) << int(AVCOL_RANGE_JPEG);
}

void render_tests::display_frame_shares_pixels()
{
    QFETCH(int, format);
    QFETCH(int, range);
    QFETCH(int, expected_range);
    media_frame source;
    AVFrame *src = source.raw();
    src->format = format;
    src->width = 64;
    src->height = 48;
    src->pts = 7;
    src->color_range = static_cast<AVColorRange>(range);
    QCOMPARE(av_frame_get_buffer(src, 32), 0);

    video_scaler scaler;
    const auto shown = scaler.to_display_frame(src);
    QVERIFY(shown != nullptr);
    QVERIFY(shown->raw()->data[0] == src->data[0]);
    QCOMPARE(shown->raw()->format, int(AV_PIX_FMT_YUV420P));
    QCOMPARE(shown->raw()->pts, int64_t{7});
    QCOMPARE(int(shown->raw()->colorspace), int(AVCOL_SPC_BT470BG));
    QCOMPARE(int(shown->raw()->color_range), expected_range);
    QCOMPARE(src->format, format);
}

void render_tests::display_frame_flips_inverted_source()
{
    media_frame source;
    AVFrame *src = source.raw();
    src->format = AV_PIX_FMT_YUV420P;
    src->width = 64;
    src->height = 48;
    QCOMPARE(av_frame_get_buffer(src, 32), 0);
    for (int plane = 0; plane < 3; ++plane)
    {
        const int rows = plane == 0 ? 48 : 24;
        for (int y = 0; y < rows; ++y)
        {
            std::memset(src->data[plane] + y * src->linesize[plane], 40 + y, plane == 0 ? 64 : 32);
        }
        src->data[plane] += (rows - 1) * src->linesize[plane];
        src->linesize[plane] = -src->linesize[plane];
    }

    video_scaler scaler;
    const auto shown = scaler.to_display_frame(src);
    QVERIFY(shown != nullptr);
    const AVFrame *raw = shown->raw();
    QVERIFY(raw->linesize[0] > 0);
    QCOMPARE(int(raw->data[0][0]), 40 + 47);
    QCOMPARE(int(raw->data[0][47 * raw->linesize[0]]), 40);
    QCOMPARE(int(raw->data[1][0]), 40 + 23);
}

void render_tests::run_ffmpeg(const QStringList &arguments)
{
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg", QStringList{"-v", "error", "-y"} + arguments);
    QVERIFY(ffmpeg.waitForFinished());
    QVERIFY2(ffmpeg.exitCode() == 0, ffmpeg.readAllStandardError().constData());
}

void render_tests::make_quadrants(const QString &path, const QStringList &output_options)
{
    run_ffmpeg(QStringList{"-filter_complex",
                           "color=red:160x120:r=10:d=3[a];color=lime:160x120:r=10:d=3[b];color=blue:160x120:r=10:d=3[c];"
                           "color=white:160x120:r=10:d=3[d];[a][b]hstack[top];[c][d]hstack[bottom];[top][bottom]vstack,format=yuv420p"} +
               output_options + QStringList{path});
}

void render_tests::set_playlist(const QString &path)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_path(store.active_playlist_id(), path);
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
    store.save(settings);
}

void render_tests::play(main_window &window)
{
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_pause", Qt::DirectConnection));
    QTRY_VERIFY_WITH_TIMEOUT(window.findChild<video_widget *>("videoSurface")->has_frame(), 2000);
}

QImage render_tests::screenshot(const main_window &window)
{
    const QString path = directory_.filePath("current.png");
    return window.findChild<video_widget *>("videoSurface")->capture_frame().save(path) ? QImage(path) : QImage();
}

void render_tests::color_data()
{
    QTest::addColumn<QString>("source");
    QTest::addColumn<QStringList>("options");
    QTest::addColumn<QColor>("expected");
    const QString yuv = "color=black:s=%1:r=10:d=3,format=%2,geq=lum=%3:cb=%4:cr=%5,setparams=range=%6:colorspace=%7";
    const QStringList bt709{"-c:v", "ffv1", "-color_range", "tv", "-colorspace", "bt709"};
    QTest::newRow("高清 BT.709 纯红") << yuv.arg("1280x720", "yuv420p", "63", "102", "240", "tv", "bt709") << bt709 << QColor(255, 0, 0);
    QTest::newRow("标清标记 BT.709 纯红") << yuv.arg("320x240", "yuv420p", "63", "102", "240", "tv", "bt709") << bt709 << QColor(255, 0, 0);
    QTest::newRow("高清未标记纯红") << yuv.arg("1280x720", "yuv420p", "63", "102", "240", "tv", "unknown") << QStringList{"-c:v", "ffv1"}
                                    << QColor(255, 0, 0);
    QTest::newRow("标清未标记纯红") << yuv.arg("320x240", "yuv420p", "81", "90", "240", "tv", "unknown") << QStringList{"-c:v", "ffv1"}
                                    << QColor(255, 0, 0);
    QTest::newRow("10 位 BT.2020 纯红") << yuv.arg("320x240", "yuv420p10le", "294", "387", "960", "tv", "bt2020nc")
                                        << QStringList{"-c:v", "ffv1", "-color_range", "tv", "-colorspace", "bt2020nc"} << QColor(255, 0, 0);
    QTest::newRow("全范围灰") << yuv.arg("320x240", "yuv420p", "64", "128", "128", "pc", "bt709")
                              << QStringList{"-c:v", "ffv1", "-color_range", "pc", "-colorspace", "bt709"} << QColor(64, 64, 64);
    QTest::newRow("10 位全范围灰") << yuv.arg("320x240", "yuv420p10le", "256", "512", "512", "pc", "bt709")
                                   << QStringList{"-c:v", "ffv1", "-color_range", "pc", "-colorspace", "bt709"} << QColor(64, 64, 64);
    QTest::newRow("JPEG 全范围灰") << QString("color=0x404040:s=320x240:r=10:d=3") << QStringList{"-pix_fmt", "yuvj420p", "-c:v", "mjpeg", "-q:v", "2"}
                                   << QColor(64, 64, 64);
    QTest::newRow("高清 RGB 源纯红") << QString("color=red:s=1280x720:r=10:d=3,format=bgr0") << QStringList{"-pix_fmt", "bgr0", "-c:v", "ffv1"}
                                     << QColor(255, 0, 0);
}

void render_tests::color()
{
    QFETCH(QString, source);
    QFETCH(QStringList, options);
    QFETCH(QColor, expected);
    const QString path = directory_.filePath("color.mkv");
    run_ffmpeg(QStringList{"-f", "lavfi", "-i", source} + options + QStringList{path});
    set_playlist(path);
    main_window window;
    if (QGuiApplication::platformName() != "offscreen")
    {
        window.show();
    }
    play(window);
    const QImage saved = screenshot(window);
    QVERIFY(!saved.isNull());
    const QColor saved_color = saved.pixelColor(saved.rect().center());
    QVERIFY2(near_color(saved_color, expected, 3), qPrintable("截图" + describe(saved_color, expected)));
    if (window.isVisible())
    {
        const QImage screen = window.findChild<video_widget *>("videoSurface")->grabFramebuffer();
        const QColor screen_color = screen.pixelColor(screen.rect().center());
        QVERIFY2(near_color(screen_color, expected, 3), qPrintable("屏幕" + describe(screen_color, expected)));
    }
}

void render_tests::rotation_data()
{
    QTest::addColumn<int>("clockwise");
    for (const int angle : {0, 90, 180, 270})
    {
        QTest::addRow("%d", angle) << angle;
    }
}

void render_tests::rotation()
{
    QFETCH(int, clockwise);
    const QString path = directory_.filePath("rotated.mp4");
    make_quadrants(path, {"-c:v", "mpeg4", "-q:v", "2"});
    QVERIFY(write_display_rotation(path, clockwise));
    // ffmpeg 命令行会按显示矩阵自动转正，作为独立的参照。
    const QString reference_path = directory_.filePath("reference.png");
    run_ffmpeg({"-i", path, "-frames:v", "1", reference_path});
    const QImage reference(reference_path);
    QCOMPARE(reference.size(), clockwise % 180 == 0 ? QSize(320, 240) : QSize(240, 320));

    set_playlist(path);
    main_window window;
    play(window);
    const QImage saved = screenshot(window);
    QCOMPARE(saved.size(), reference.size());
    for (int index = 0; index < 4; ++index)
    {
        const QColor actual = quadrant_color(saved, saved.rect(), index);
        const QColor expected = quadrant_color(reference, reference.rect(), index);
        QVERIFY2(near_color(actual, expected, 12), qPrintable(QString("象限 %1 %2").arg(index).arg(describe(actual, expected))));
    }
}

void render_tests::display_ratio_data()
{
    QTest::addColumn<QString>("container");
    QTest::addColumn<QStringList>("encode");
    QTest::addColumn<QString>("container_aspect");
    QTest::addColumn<int>("clockwise");
    QTest::addColumn<QSize>("expected");
    const QStringList mpeg4{"-c:v", "mpeg4", "-q:v", "2"};
    QTest::newRow("仅 MKV 容器") << "mkv" << QStringList{"-c:v", "ffv1"} << "8:3" << 0 << QSize(640, 240);
    QTest::newRow("仅 MP4 容器") << "mp4" << mpeg4 << "8:3" << 0 << QSize(640, 240);
    QTest::newRow("容器比例加旋转") << "mp4" << mpeg4 << "8:3" << 90 << QSize(240, 640);
    QTest::newRow("仅码流") << "ts" << QStringList{"-c:v", "mpeg2video", "-r", "25", "-aspect", "16:9"} << "" << 0 << QSize(427, 240);
}

void render_tests::display_ratio()
{
    QFETCH(QString, container);
    QFETCH(QStringList, encode);
    QFETCH(QString, container_aspect);
    QFETCH(int, clockwise);
    QFETCH(QSize, expected);
    QString path = directory_.filePath("square." + container);
    make_quadrants(path, encode);
    if (!container_aspect.isEmpty())
    {
        const QString square_path = path;
        path = directory_.filePath("wide." + container);
        run_ffmpeg({"-i", square_path, "-c", "copy", "-aspect", container_aspect, path});
    }
    if (clockwise != 0)
    {
        QVERIFY(write_display_rotation(path, clockwise));
    }
    set_playlist(path);
    main_window window;
    play(window);
    QCOMPARE(screenshot(window).size(), expected);
}

void render_tests::screenshot_moment()
{
    const QString path = directory_.filePath("change.mkv");
    run_ffmpeg({"-filter_complex",
                "color=red:320x240:r=10:d=1[a];color=blue:320x240:r=10:d=4[b];[a][b]concat,format=yuv420p",
                "-c:v",
                "ffv1",
                path});
    set_playlist(path);
    main_window window;
    play(window);
    const auto current_color = [&]() { return screenshot(window).pixelColor(10, 10); };
    QVERIFY(near_color(current_color(), Qt::red, 5));

    const QString output = directory_.filePath("moment.png");
    QTimer driver;
    connect(&driver,
            &QTimer::timeout,
            this,
            [&]()
            {
                auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget());
                if (dialog != nullptr && near_color(current_color(), Qt::blue, 5))
                {
                    dialog->findChild<QLineEdit *>("fileNameEdit")->setText(output);
                    QMetaObject::invokeMethod(dialog, "accept");
                }
            });
    driver.start(50);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_save_screenshot", Qt::DirectConnection));
    driver.stop();
    const QColor saved = QImage(output).pixelColor(10, 10);
    QVERIFY2(near_color(saved, Qt::red, 5), qPrintable(describe(saved, Qt::red)));
}

void render_tests::screenshot_overwrite_data()
{
    QTest::addColumn<QString>("typed");
    QTest::addColumn<QString>("target");
    QTest::addColumn<bool>("existing");
    QTest::addColumn<bool>("confirm");
    QTest::newRow("无扩展名且拒绝覆盖") << "shot" << "shot.png" << true << false;
    QTest::newRow("无扩展名且同意覆盖") << "shot" << "shot.png" << true << true;
    QTest::newRow("名称含点且拒绝覆盖") << "shot.v1" << "shot.v1.png" << true << false;
    QTest::newRow("带扩展名且拒绝覆盖") << "shot.png" << "shot.png" << true << false;
    QTest::newRow("无扩展名的新文件") << "shot" << "shot.png" << false << false;
}

void render_tests::screenshot_overwrite()
{
    QFETCH(QString, typed);
    QFETCH(QString, target);
    QFETCH(bool, existing);
    QFETCH(bool, confirm);
    const QString media = directory_.filePath("still.mkv");
    run_ffmpeg({"-f", "lavfi", "-i", "color=red:320x240:r=10:d=3", "-c:v", "ffv1", "-pix_fmt", "yuv420p", media});
    const QTemporaryDir output;
    const QString target_path = output.filePath(target);
    if (existing)
    {
        QFile file(target_path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("original");
    }
    set_playlist(media);
    main_window window;
    play(window);

    int confirmations = 0;
    bool submitted = false;
    QTimer driver;
    connect(&driver,
            &QTimer::timeout,
            this,
            [&]()
            {
                QWidget *modal = QApplication::activeModalWidget();
                if (auto *box = qobject_cast<QMessageBox *>(modal))
                {
                    ++confirmations;
                    box->button(confirm ? QMessageBox::Yes : QMessageBox::No)->click();
                }
                else if (auto *dialog = qobject_cast<QFileDialog *>(modal))
                {
                    if (submitted)
                    {
                        dialog->reject();
                        return;
                    }
                    submitted = true;
                    dialog->findChild<QLineEdit *>("fileNameEdit")->setText(output.filePath(typed));
                    // 对话框会在 accept 内弹出确认框，直接调用会让本定时器停摆。
                    QMetaObject::invokeMethod(dialog, "accept", Qt::QueuedConnection);
                }
            });
    driver.start(50);
    QVERIFY(QMetaObject::invokeMethod(&window, "on_save_screenshot", Qt::DirectConnection));
    driver.stop();
    QCOMPARE(confirmations, existing ? 1 : 0);
    QCOMPARE(QImage(target_path).isNull(), existing && !confirm);
}

void render_tests::screen_color_after_fullscreen()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    const QString path = directory_.filePath("fullscreen.mkv");
    run_ffmpeg({"-f", "lavfi", "-i", "color=black:s=1280x720:r=10:d=5,format=yuv420p,geq=lum=63:cb=102:cr=240", "-c:v", "ffv1",
                "-color_range", "tv", "-colorspace", "bt709", path});
    set_playlist(path);
    main_window window;
    window.show();
    play(window);
    auto *surface = window.findChild<video_widget *>("videoSurface");
    for (const char *stage : {"窗口", "全屏", "返回窗口"})
    {
        QTest::qWait(300);
        const QImage screen = surface->grabFramebuffer();
        const QColor actual = screen.pixelColor(screen.rect().center());
        QVERIFY2(near_color(actual, Qt::red, 3), qPrintable(stage + describe(actual, Qt::red)));
        QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_fullscreen", Qt::DirectConnection));
    }
    QVERIFY(QMetaObject::invokeMethod(&window, "on_toggle_fullscreen", Qt::DirectConnection));
}

void render_tests::screen_geometry_data()
{
    QTest::addColumn<QString>("aspect");
    QTest::addColumn<int>("clockwise");
    QTest::addColumn<double>("ratio");
    QTest::addColumn<QList<QColor>>("quadrants");
    const QColor red(Qt::red);
    const QColor lime(Qt::green);
    const QColor blue(Qt::blue);
    const QColor white(Qt::white);
    QTest::newRow("未旋转") << "4:3" << 0 << 4.0 / 3.0 << QList<QColor>{red, lime, blue, white};
    QTest::newRow("顺时针 90") << "4:3" << 90 << 3.0 / 4.0 << QList<QColor>{blue, red, white, lime};
    QTest::newRow("180") << "4:3" << 180 << 4.0 / 3.0 << QList<QColor>{white, blue, lime, red};
    QTest::newRow("顺时针 270") << "4:3" << 270 << 3.0 / 4.0 << QList<QColor>{lime, white, red, blue};
    QTest::newRow("容器比例") << "8:3" << 0 << 8.0 / 3.0 << QList<QColor>{red, lime, blue, white};
    QTest::newRow("容器比例加旋转") << "8:3" << 90 << 3.0 / 8.0 << QList<QColor>{blue, red, white, lime};
}

void render_tests::screen_geometry()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    QFETCH(QString, aspect);
    QFETCH(int, clockwise);
    QFETCH(double, ratio);
    QFETCH(QList<QColor>, quadrants);
    const QString square_path = directory_.filePath("screen-square.mp4");
    const QString path = directory_.filePath("screen.mp4");
    make_quadrants(square_path, {"-c:v", "mpeg4", "-q:v", "2"});
    run_ffmpeg({"-i", square_path, "-c", "copy", "-aspect", aspect, path});
    QVERIFY(write_display_rotation(path, clockwise));
    set_playlist(path);
    main_window window;
    window.show();
    play(window);
    const QImage screen = window.findChild<video_widget *>("videoSurface")->grabFramebuffer();
    const QRect content = content_rect(screen);
    const double actual_ratio = static_cast<double>(content.width()) / content.height();
    QVERIFY2(std::abs(actual_ratio / ratio - 1.0) < 0.02, qPrintable(QString("画面宽高比 %1，期望 %2").arg(actual_ratio).arg(ratio)));
    for (int index = 0; index < 4; ++index)
    {
        const QColor actual = quadrant_color(screen, content, index);
        QVERIFY2(near_color(actual, quadrants[index], 12), qPrintable(QString("象限 %1 %2").arg(index).arg(describe(actual, quadrants[index]))));
    }
}

void render_tests::margins_follow_picture_color()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    const QString path = directory_.filePath("margins.mkv");
    // 左红右蓝的竖长画面，左右两侧留白应分别偏红、偏蓝，且比画面暗。
    run_ffmpeg({"-filter_complex",
                "color=red:120x480:r=10:d=5[a];color=blue:120x480:r=10:d=5[b];[a][b]hstack,format=yuv420p",
                "-c:v",
                "ffv1",
                path});
    set_playlist(path);
    main_window window;
    window.show();
    play(window);
    auto *surface = window.findChild<video_widget *>("videoSurface");
    const QImage screen = surface->grabFramebuffer();
    const int middle = screen.height() / 2;
    const QColor left = screen.pixelColor(2, middle);
    const QColor right = screen.pixelColor(screen.width() - 3, middle);
    QVERIFY2(near_color(left, QColor(153, 0, 0), 12), qPrintable(describe(left, QColor(153, 0, 0))));
    QVERIFY2(near_color(right, QColor(0, 0, 153), 12), qPrintable(describe(right, QColor(0, 0, 153))));

    // 停止后没有画面，恢复黑色。
    surface->clear();
    QCOMPARE(surface->grabFramebuffer().pixelColor(2, middle), QColor(Qt::black));
}

QTEST_MAIN(render_tests)
#include "render_tests.moc"
