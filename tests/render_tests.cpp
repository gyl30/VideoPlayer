#include <vector>
#include <algorithm>
#include <QAbstractButton>
#include <QApplication>
#include <QFileDialog>
#include <QLineEdit>
#include <QMessageBox>
#include <QTemporaryDir>
#include <QTimer>
#include <QScopeGuard>
#include <QtEndian>
#include <QtTest>
#include "decoder.h"
#include "deinterlacer.h"
#include "log.h"
#include "media_fixture.h"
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
    void nv12_download_buffers();
    void nv12_display_layout();
    void nv12_screen_and_capture();
    void cuda_screen_and_capture_data();
    void cuda_screen_and_capture();
    void deinterlace_repairs_moving_parts();
    void deinterlace_leaves_progressive_frame();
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
    void picture_fit_changes_screen_data();
    void picture_fit_changes_screen();

   private:
    void make_quadrants(const QString &path, const QStringList &output_options);
    void set_playlist(const QString &path);
    void play(main_window &window);
    QImage screenshot(const main_window &window);
    QTemporaryDir directory_;
};

void render_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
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

void render_tests::nv12_download_buffers()
{
    AVHWFramesContext surface{};
    surface.format = AV_PIX_FMT_CUDA;
    surface.sw_format = AV_PIX_FMT_NV12;
    surface.width = 66;
    surface.height = 50;
    media_frame held;
    {
        cuda_download_pool pool;
        media_frame frame;
        AVFrame *dst = frame.raw();
        pool.prepare(dst, surface, 64, 48);
        QVERIFY(dst->buf[0]);
        QCOMPARE(dst->width, 64);
        QCOMPARE(dst->height, 48);
        QVERIFY(dst->data[1] >= dst->data[0] + 50 * dst->linesize[0]);
        av_frame_unref(dst);
        pool.prepare(dst, surface, 68, 50);
        QVERIFY(dst->buf[0] == nullptr);
        surface.sw_format = AV_PIX_FMT_P010;
        pool.prepare(dst, surface, 66, 50);
        QVERIFY(dst->buf[0] == nullptr);

        surface.sw_format = AV_PIX_FMT_NV12;
        pool.prepare(dst, surface, 66, 50);
        QCOMPARE(dst->format, int(AV_PIX_FMT_NV12));
        QVERIFY(dst->linesize[1] >= 66);
        dst->data[1][24 * dst->linesize[1] + 65] = 212;
        QCOMPARE(av_frame_ref(held.raw(), dst), 0);
        av_frame_unref(dst);
        pool.prepare(dst, surface, 66, 50);
        QVERIFY(dst->data[0] != nullptr && dst->data[0] != held.raw()->data[0]);
        const auto *released = dst->data[0];
        av_frame_unref(dst);
        pool.prepare(dst, surface, 66, 50);
        QVERIFY(dst->data[0] == released);

        av_frame_unref(dst);
        surface.width = 320;
        pool.prepare(dst, surface, 320, 50);
        QCOMPARE(dst->width, 320);
        QVERIFY(dst->data[1] + 25 * dst->linesize[1] <= dst->buf[0]->data + dst->buf[0]->size);
    }
    QCOMPARE(held.raw()->data[1][24 * held.raw()->linesize[1] + 65], 212);
}

void render_tests::nv12_display_layout()
{
    video_scaler scaler;
    media_frame source;
    AVFrame *src = source.raw();
    src->format = AV_PIX_FMT_NV12;
    src->width = 65;
    src->height = 49;
    src->color_range = AVCOL_RANGE_JPEG;
    QCOMPARE(av_frame_get_buffer(src, 32), 0);
    for (int plane = 0; plane < 2; ++plane)
    {
        const int rows = plane == 0 ? 49 : 25;
        for (int y = 0; y < rows; ++y)
        {
            std::memset(src->data[plane] + y * src->linesize[plane], 60 + y, static_cast<size_t>(src->linesize[plane]));
        }
    }

    const auto shown = scaler.to_display_frame(src);
    QVERIFY(shown != nullptr);
    QCOMPARE(shown->raw()->format, int(AV_PIX_FMT_NV12));
    QCOMPARE(shown->raw()->color_range, AVCOL_RANGE_JPEG);
    QVERIFY(shown->raw()->data[0] == src->data[0]);
    QVERIFY(shown->raw()->data[1] == src->data[1]);
    const int stride = src->linesize[1];
    src->linesize[1] = 65;
    QVERIFY(scaler.to_display_frame(src) == nullptr);
    src->linesize[1] = stride - 1;
    const auto odd = scaler.to_display_frame(src);
    QVERIFY(odd != nullptr);
    QCOMPARE(odd->raw()->format, int(AV_PIX_FMT_YUV420P));

    src->linesize[1] = stride;
    src->data[0] += 48 * src->linesize[0];
    src->linesize[0] *= -1;
    const auto flipped = scaler.to_display_frame(src);
    QVERIFY(flipped != nullptr);
    QCOMPARE(flipped->raw()->format, int(AV_PIX_FMT_YUV420P));
    QCOMPARE(int(flipped->raw()->data[0][0]), 108);

    src->linesize[0] *= -1;
    src->data[0] -= 48 * src->linesize[0];
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(58, 7, 100)
    src->flags |= AV_FRAME_FLAG_INTERLACED;
#else
    src->interlaced_frame = 1;
#endif
    const auto interlaced = scaler.to_display_frame(src);
    QVERIFY(interlaced != nullptr);
    QCOMPARE(interlaced->raw()->format, int(AV_PIX_FMT_YUV420P));
    QVERIFY(deinterlacer::is_interlaced(interlaced->raw()));
}

void render_tests::nv12_screen_and_capture()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    video_widget surface;
    surface.resize(320, 160);
    surface.show();
    QVERIFY(QTest::qWaitForWindowExposed(&surface));
    for (const auto format : {AV_PIX_FMT_NV12, AV_PIX_FMT_YUV420P, AV_PIX_FMT_NV12, AV_PIX_FMT_YUV420P10, AV_PIX_FMT_NV12})
    {
        auto frame = std::make_shared<media_frame>();
        AVFrame *raw = frame->raw();
        raw->width = 66;
        raw->height = 50;
        raw->format = format;
        raw->colorspace = AVCOL_SPC_BT709;
        raw->color_range = AVCOL_RANGE_MPEG;
        QCOMPARE(av_frame_get_buffer(raw, 32), 0);
        const bool nv12 = format == AV_PIX_FMT_NV12;
        const int values[] = {nv12 ? 63 : 32, nv12 ? 102 : 240, nv12 ? 240 : 118};
        for (int i = 0; i < 3; ++i)
        {
            const int plane = nv12 && i == 2 ? 1 : i;
            const int width = i == 0 ? 66 : 33;
            const int height = i == 0 ? 50 : 25;
            for (int y = 0; y < height; ++y)
            {
                uint8_t *row = raw->data[plane] + y * raw->linesize[plane];
                if (format == AV_PIX_FMT_YUV420P10)
                {
                    std::fill_n(reinterpret_cast<uint16_t *>(row), width, static_cast<uint16_t>(values[i] * 4));
                }
                else
                {
                    for (int x = 0; x < width; ++x)
                    {
                        row[nv12 && i > 0 ? 2 * x + i - 1 : x] = static_cast<uint8_t>(values[i]);
                    }
                }
            }
        }
        surface.on_frame_ready(frame);
        const QColor expected = nv12 ? Qt::red : Qt::blue;
        const QImage screen = surface.grabFramebuffer();
        QVERIFY(near_color(screen.pixelColor(screen.rect().center()), expected, 4));
        const QColor margin = nv12 ? QColor(153, 0, 0) : QColor(0, 0, 153);
        QVERIFY(near_color(screen.pixelColor(2, screen.height() / 2), margin, 4));
        const QImage captured = surface.capture_frame();
        QVERIFY(near_color(captured.pixelColor(captured.rect().center()), expected, 4));
    }
}

void render_tests::cuda_screen_and_capture_data()
{
    QTest::addColumn<QSize>("visible");
    QTest::newRow("完整画面") << QSize(320, 192);
    QTest::newRow("右侧和底部留有填充") << QSize(314, 180);
    QTest::newRow("4K 画面") << QSize(3840, 2160);
}

void render_tests::cuda_screen_and_capture()
{
    QFETCH(QSize, visible);
    if (QGuiApplication::platformName() == "offscreen" || !cuda_texture::supported())
    {
        QSKIP("此项需要 CUDA 和 OpenGL 显示环境");
    }
    AVBufferRef *device = nullptr;
    if (av_hwdevice_ctx_create(&device, AV_HWDEVICE_TYPE_CUDA, nullptr, nullptr, 0) < 0)
    {
        QSKIP("未找到 CUDA 设备");
    }
    AVBufferRef *pool = av_hwframe_ctx_alloc(device);
    av_buffer_unref(&device);
    QVERIFY(pool);
    const auto release = qScopeGuard([&] { av_buffer_unref(&pool); });
    auto *frames = reinterpret_cast<AVHWFramesContext *>(pool->data);
    frames->format = AV_PIX_FMT_CUDA;
    frames->sw_format = AV_PIX_FMT_NV12;
    frames->width = (visible.width() + 15) & ~15;
    frames->height = (visible.height() + 15) & ~15;
    QVERIFY(av_hwframe_ctx_init(pool) >= 0);

    video_widget surface;
    surface.resize(480, 220);
    surface.show();
    QVERIFY(QTest::qWaitForWindowExposed(&surface));
    QSignalSpy fallback(&surface, &video_widget::cuda_output_failed);
    for (int angle : {0, 90, 180, 270})
    {
        auto host = std::make_shared<media_frame>();
        auto *src = host->raw();
        src->format = AV_PIX_FMT_NV12;
        src->width = frames->width;
        src->height = frames->height;
        src->colorspace = AVCOL_SPC_BT709;
        src->color_range = AVCOL_RANGE_MPEG;
        QVERIFY(av_frame_get_buffer(src, 32) >= 0);
        for (int plane = 0; plane < 2; ++plane)
        {
            for (int y = 0; y < (src->height >> plane); ++y)
            {
                for (int x = 0; x < src->width; ++x)
                {
                    src->data[plane][y * src->linesize[plane] + x] = static_cast<uint8_t>((angle + x + 5 * y + plane * 71) % 220 + 16);
                }
            }
        }
        auto gpu = std::make_shared<media_frame>();
        QVERIFY(av_hwframe_get_buffer(pool, gpu->raw(), 0) >= 0);
        QVERIFY(av_hwframe_transfer_data(gpu->raw(), src, 0) >= 0);
        QVERIFY(av_frame_copy_props(gpu->raw(), src) >= 0);
        gpu->raw()->width = src->width = visible.width();
        gpu->raw()->height = src->height = visible.height();
        QVERIFY(is_cuda_nv12(gpu->raw()));
        cuda_frame_pool copies;
        cuda_download_pool downloads;
        if (angle == 0 && visible.width() == 3840)
        {
            std::vector<std::shared_ptr<media_frame>> held;
            for (int i = 0; i < 5; ++i)
            {
                auto copy = copies.copy(gpu->raw(), downloads);
                QVERIFY(copy && is_cuda_nv12(copy->raw()));
                held.push_back(std::move(copy));
            }
            const auto overflow = copies.copy(gpu->raw(), downloads);
            QVERIFY(overflow);
            QCOMPARE(overflow->raw()->format, int(AV_PIX_FMT_NV12));
            held.pop_back();
            const auto recycled = copies.copy(gpu->raw(), downloads);
            QVERIFY(recycled && is_cuda_nv12(recycled->raw()));
        }
        gpu = copies.copy(gpu->raw(), downloads);
        QVERIFY(gpu);
        QCOMPARE(gpu->raw()->width, visible.width());
        QCOMPARE(gpu->raw()->height, visible.height());

        surface.set_stream_display(angle, {1, 1});
        surface.on_frame_ready(host);
        const QImage screen = surface.grabFramebuffer();
        const QImage capture = surface.capture_frame();
        QVERIFY(!screen.isNull() && !capture.isNull());
        surface.set_picture_fit(picture_fit::stretch);
        const QImage stretched = surface.grabFramebuffer();
        QVERIFY(stretched != screen);
        surface.on_frame_ready(gpu);
        QCOMPARE(surface.grabFramebuffer(), stretched);
        surface.set_picture_fit(picture_fit::original);
        QCOMPARE(surface.capture_frame(), capture);
        QCOMPARE(surface.grabFramebuffer(), screen);
        QCOMPARE(surface.grabFramebuffer(), screen);
        QCOMPARE(surface.capture_frame(), capture);
    }
    if (qEnvironmentVariableIsSet("VIDEOPLAYER_TEST_CUDA_DIRECT"))
    {
        QCOMPARE(fallback.count(), 0);
    }
    surface.clear();
    QVERIFY(!surface.has_frame());
}

void render_tests::display_frame_flips_inverted_source()
{
    video_scaler scaler;
    for (int width = 31; width <= 67; ++width)
    {
        media_frame source;
        AVFrame *src = source.raw();
        src->format = AV_PIX_FMT_YUV420P;
        src->width = width;
        src->height = 48 + width % 2;
        QCOMPARE(av_frame_get_buffer(src, 32), 0);
        const int rows[] = {src->height, (src->height + 1) / 2, (src->height + 1) / 2};
        const int cols[] = {width, (width + 1) / 2, (width + 1) / 2};
        for (int plane = 0; plane < 3; ++plane)
        {
            for (int y = 0; y < rows[plane]; ++y)
            {
                std::memset(src->data[plane] + y * src->linesize[plane], 40 + y, cols[plane]);
            }
            src->data[plane] += (rows[plane] - 1) * src->linesize[plane];
            src->linesize[plane] = -src->linesize[plane];
        }

        const auto shown = scaler.to_display_frame(src);
        QVERIFY(shown != nullptr);
        const AVFrame *raw = shown->raw();
        for (int plane = 0; plane < 3; ++plane)
        {
            QVERIFY(raw->linesize[plane] >= cols[plane]);
            for (int y = 0; y < rows[plane]; ++y)
            {
                const auto *row = raw->data[plane] + y * raw->linesize[plane];
                QCOMPARE(int(row[0]), 40 + rows[plane] - 1 - y);
                QCOMPARE(row[cols[plane] - 1], row[0]);
            }
        }
    }
}

namespace
{
std::shared_ptr<media_frame> create_gray_frame(bool interlaced)
{
    auto frame = std::make_shared<media_frame>();
    AVFrame *raw = frame->raw();
    raw->format = AV_PIX_FMT_YUV420P;
    raw->width = 64;
    raw->height = 48;
    if (av_frame_get_buffer(raw, 32) < 0)
    {
        return nullptr;
    }
    for (int plane = 0; plane < 3; ++plane)
    {
        std::memset(raw->data[plane], 128, static_cast<size_t>(raw->linesize[plane]) * (plane == 0 ? 48 : 24));
    }
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(58, 7, 100)
    raw->flags |= interlaced ? AV_FRAME_FLAG_INTERLACED : 0;
#else
    raw->interlaced_frame = interlaced ? 1 : 0;
#endif
    return frame;
}

// 在奇数行的一段区域写入另一种亮度，形成梳齿纹。
void draw_comb(const std::shared_ptr<media_frame> &frame, int left, int value)
{
    for (int y = 1; y < 48; y += 2)
    {
        std::memset(frame->raw()->data[0] + (y * frame->raw()->linesize[0]) + left, value, 16);
    }
}

int luma_at(const std::shared_ptr<media_frame> &frame, int x, int y)
{
    return frame->raw()->data[0][(y * frame->raw()->linesize[0]) + x];
}
}    // namespace

void render_tests::deinterlace_repairs_moving_parts()
{
    deinterlacer filter;
    const auto first = create_gray_frame(true);
    draw_comb(first, 0, 200);
    QVERIFY(filter.process(first) != nullptr);

    // 左侧的横纹两帧相同，是画面本身的细节；中间的横纹刚出现，是运动造成的。
    const auto second = create_gray_frame(true);
    draw_comb(second, 0, 200);
    draw_comb(second, 32, 200);
    second->raw()->pts = 9;
    const auto shown = filter.process(second);
    QCOMPARE(shown->raw()->pts, int64_t{9});
    QCOMPARE(luma_at(shown, 4, 11), 200);
    QCOMPARE(luma_at(shown, 36, 11), 128);
    QCOMPARE(luma_at(shown, 36, 10), 128);
    // 原画面可能仍是解码器的参考帧，不能改动。
    QCOMPARE(luma_at(second, 36, 11), 200);
}

void render_tests::deinterlace_leaves_progressive_frame()
{
    deinterlacer filter;
    const auto frame = create_gray_frame(false);
    draw_comb(frame, 0, 200);
    QVERIFY(filter.process(frame) == frame);
}

void render_tests::make_quadrants(const QString &path, const QStringList &output_options)
{
    media_fixture::run_ffmpeg(
        QStringList{"-filter_complex",
                    "color=red:160x120:r=10:d=3[a];color=lime:160x120:r=10:d=3[b];color=blue:160x120:r=10:d=3[c];"
                    "color=white:160x120:r=10:d=3[d];[a][b]hstack[top];[c][d]hstack[bottom];[top][bottom]vstack,format=yuv420p"} +
        output_options + QStringList{path});
}

void render_tests::set_playlist(const QString &path)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), {path});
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
    // 期望值按 PQ 和 HLG 的标准公式另行算出：较暗部分按原亮度显示，影片最亮处为白色。
    const QString hdr =
        "color=black:s=320x240:r=10:d=3,format=yuv420p10le,geq=lum=%1:cb=512:cr=512,"
        "setparams=range=tv:colorspace=bt2020nc:color_primaries=bt2020:color_trc=%2";
    const auto hdr_options = [](const QString &transfer)
    {
        return QStringList{"-c:v", "ffv1", "-color_range", "tv", "-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", transfer};
    };
    QTest::newRow("HDR10 黑") << hdr.arg(64).arg("smpte2084") << hdr_options("smpte2084") << QColor(0, 0, 0);
    QTest::newRow("HDR10 20 尼特") << hdr.arg(377).arg("smpte2084") << hdr_options("smpte2084") << QColor(89, 89, 89);
    QTest::newRow("HDR10 61 尼特") << hdr.arg(466).arg("smpte2084") << hdr_options("smpte2084") << QColor(148, 148, 148);
    QTest::newRow("HDR10 1000 尼特") << hdr.arg(723).arg("smpte2084") << hdr_options("smpte2084") << QColor(255, 255, 255);
    QTest::newRow("HLG 75%") << hdr.arg(721).arg("arib-std-b67") << hdr_options("arib-std-b67") << QColor(214, 214, 214);
    QTest::newRow("HLG 100%") << hdr.arg(940).arg("arib-std-b67") << hdr_options("arib-std-b67") << QColor(255, 255, 255);
    QTest::newRow("高清 RGB 源纯红") << QString("color=red:s=1280x720:r=10:d=3,format=bgr0") << QStringList{"-pix_fmt", "bgr0", "-c:v", "ffv1"}
                                     << QColor(255, 0, 0);
}

void render_tests::color()
{
    QFETCH(QString, source);
    QFETCH(QStringList, options);
    QFETCH(QColor, expected);
    const QString path = directory_.filePath("color.mkv");
    media_fixture::run_ffmpeg(QStringList{"-f", "lavfi", "-i", source} + options + QStringList{path});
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
    media_fixture::run_ffmpeg({"-i", path, "-frames:v", "1", reference_path});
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
        media_fixture::run_ffmpeg({"-i", square_path, "-c", "copy", "-aspect", container_aspect, path});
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
    media_fixture::run_ffmpeg(
        {"-filter_complex", "color=red:320x240:r=10:d=1[a];color=blue:320x240:r=10:d=4[b];[a][b]concat,format=yuv420p", "-c:v", "ffv1", path});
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
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "color=red:320x240:r=10:d=3", "-c:v", "ffv1", "-pix_fmt", "yuv420p", media});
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
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "color=black:s=1280x720:r=10:d=5,format=yuv420p,geq=lum=63:cb=102:cr=240,setparams=range=tv:colorspace=bt709",
                               "-c:v",
                               "ffv1",
                               "-color_range",
                               "tv",
                               "-colorspace",
                               "bt709",
                               path});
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
    media_fixture::run_ffmpeg({"-i", square_path, "-c", "copy", "-aspect", aspect, path});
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
    media_fixture::run_ffmpeg(
        {"-filter_complex", "color=red:120x480:r=10:d=5[a];color=blue:120x480:r=10:d=5[b];[a][b]hstack,format=yuv420p", "-c:v", "ffv1", path});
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

void render_tests::picture_fit_changes_screen_data()
{
    QTest::addColumn<int>("fit");
    QTest::addColumn<int>("clockwise");
    QTest::addColumn<double>("ratio");
    QTest::newRow("原始比例") << int(picture_fit::original) << 0 << 4.0 / 3.0;
    QTest::newRow("16:9") << int(picture_fit::ratio_16_9) << 0 << 16.0 / 9.0;
    QTest::newRow("旋转后 16:9") << int(picture_fit::ratio_16_9) << 90 << 16.0 / 9.0;
    QTest::newRow("2.35:1") << int(picture_fit::ratio_cinema) << 0 << 2.35;
    QTest::newRow("裁剪填满") << int(picture_fit::crop) << 0 << 0.0;
    QTest::newRow("拉伸填满") << int(picture_fit::stretch) << 0 << 0.0;
}

void render_tests::picture_fit_changes_screen()
{
    if (QGuiApplication::platformName() == "offscreen")
    {
        QSKIP("此项需要 OpenGL 显示环境，使用 xvfb-run 和 xcb 执行");
    }
    QFETCH(int, fit);
    QFETCH(int, clockwise);
    QFETCH(double, ratio);
    const QString path = directory_.filePath("fit.mp4");
    make_quadrants(path, {"-c:v", "mpeg4", "-q:v", "2"});
    QVERIFY(write_display_rotation(path, clockwise));
    set_playlist(path);
    main_window window;
    window.show();
    play(window);
    auto *surface = window.findChild<video_widget *>("videoSurface");
    surface->set_picture_fit(static_cast<picture_fit>(fit));
    const QImage screen = surface->grabFramebuffer();
    QCOMPARE(surface->grabFramebuffer(), screen);
    const QRect content = content_rect(screen);
    if (ratio == 0.0)
    {
        QCOMPARE(content, screen.rect());
        // 四个色块的交点仍在正中。
        const QPoint center = screen.rect().center();
        QVERIFY(near_color(screen.pixelColor(center - QPoint(10, 10)), Qt::red, 12));
        QVERIFY(near_color(screen.pixelColor(center + QPoint(10, 10)), Qt::white, 12));
        return;
    }
    const double actual = static_cast<double>(content.width()) / content.height();
    QVERIFY2(std::abs(actual / ratio - 1.0) < 0.02, qPrintable(QString("画面宽高比 %1，期望 %2").arg(actual).arg(ratio)));
}

QTEST_MAIN(render_tests)
#include "render_tests.moc"
