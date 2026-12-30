#include <QtTest>
#include <QCryptographicHash>
#include <QLabel>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "seek_slider.h"
#include "thumbnail_reader.h"

class preview_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void cleanup() { window_.reset(); }
    void shows_requested_picture_data();
    void shows_requested_picture();
    void follows_stream_shape_data();
    void follows_stream_shape();
    void latest_request_wins();
    void queued_preview_is_superseded();
    void thumbnail_after_idle();
    void exact_frame_and_cancellation();
    void first_frame_handoff();
    void deferred_steps();
    void exact_seeks_change_direction();
    void exact_pixels_survive_seeks();
    void unreadable_file_is_silent();
    void same_second_follows_mouse();
    void hover_shows_picture();
    void sound_has_no_picture();

   private:
    [[nodiscard]] QString path(const QString &name) const { return directory_.filePath(name); }
    void hover(double ratio) const;
    [[nodiscard]] QLabel *preview() const { return slider()->window()->findChild<QLabel *>("seekPreview"); }
    [[nodiscard]] QSlider *slider() const { return slider_; }
    void open(const QString &name);

    QTemporaryDir directory_;
    std::unique_ptr<main_window> window_;
    QSlider *slider_ = nullptr;
};

void preview_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("off");

    // 前 10 秒红色，后 10 秒蓝色。
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "color=red:s=320x180:r=25:d=10[a];color=blue:s=320x180:r=25:d=10[b];[a][b]concat",
                               "-f",
                               "lavfi",
                               "-i",
                               "sine=duration=20",
                               "-c:v",
                               "mpeg4",
                               "-g",
                               "25",
                               "-q:v",
                               "2",
                               "-c:a",
                               "aac",
                               path("color.mkv")});
    media_fixture::run_ffmpeg({"-i", path("color.mkv"), "-c:v", "mpeg2video", "-g", "25", "-q:v", "2", "-c:a", "mp2", path("color.ts")});
    media_fixture::run_ffmpeg({"-i", path("color.mkv"), "-c", "copy", path("color.mp4")});
    media_fixture::run_ffmpeg({"-i", path("color.mkv"), "-vf", "setsar=2/1", "-c:v", "mpeg4", "-an", path("wide.mkv")});
    media_fixture::run_ffmpeg({"-i", path("color.mkv"), "-vn", "-c", "copy", path("sound.mka")});
}

void preview_tests::shows_requested_picture_data()
{
    QTest::addColumn<QString>("name");
    for (const char *name : {"color.mkv", "color.mp4", "color.ts"})
    {
        QTest::newRow(name) << name;
    }
}

void preview_tests::shows_requested_picture()
{
    QFETCH(QString, name);
    thumbnail_reader reader({path(name).toStdString(), 0, 0, {0, 1}}, {200, 200});
    QImage shown;
    connect(&reader, &thumbnail_reader::ready, &reader, [&shown](const QImage &image) { shown = image; });
    const auto color_at = [&](double seconds)
    {
        shown = {};
        reader.request(seconds);
        [&shown]() { QTRY_VERIFY(!shown.isNull()); }();
        return shown.isNull() ? QColor() : shown.pixelColor(shown.rect().center());
    };
    for (const double seconds : {0.0, 5.0, 8.0})
    {
        QVERIFY(color_at(seconds).red() > 200 && color_at(seconds).blue() < 60);
    }
    QCOMPARE(shown.size(), QSize(200, 113));
    for (const double seconds : {12.5, 18.0})
    {
        QVERIFY(color_at(seconds).blue() > 200 && color_at(seconds).red() < 60);
    }
    QVERIFY(color_at(5.0).red() > 200);
    QVERIFY(color_at(12.5).blue() > 200);
}

void preview_tests::follows_stream_shape_data()
{
    QTest::addColumn<QString>("name");
    QTest::addColumn<int>("rotation");
    QTest::addColumn<QSize>("expected");
    QTest::newRow("竖拍") << "color.mkv" << 90 << QSize(56, 100);
    QTest::newRow("像素不是方的") << "wide.mkv" << 0 << QSize(200, 56);
}

void preview_tests::follows_stream_shape()
{
    QFETCH(QString, name);
    QFETCH(int, rotation);
    QFETCH(QSize, expected);
    thumbnail_reader reader({path(name).toStdString(), 0, rotation, {0, 1}}, {200, 100});
    QImage shown;
    connect(&reader, &thumbnail_reader::ready, &reader, [&shown](const QImage &image) { shown = image; });
    reader.request(1.0);
    QTRY_COMPARE(shown.size(), expected);
}

void preview_tests::latest_request_wins()
{
    thumbnail_reader reader({path("color.mkv").toStdString(), 0, 0, {0, 1}}, {200, 200});
    QImage shown;
    connect(&reader, &thumbnail_reader::ready, &reader, [&shown](const QImage &image) { shown = image; });
    for (int count = 0; count < 200; ++count)
    {
        reader.request(count % 10);
    }
    reader.request(15.0);
    QTRY_VERIFY(!shown.isNull() && shown.pixelColor(50, 50).blue() > 200);
    QTest::qWait(200);
    QVERIFY(shown.pixelColor(50, 50).blue() > 200);
}

void preview_tests::queued_preview_is_superseded()
{
    thumbnail_reader reader({path("color.mkv").toStdString(), 0, 0, {0, 1}}, {200, 200});
    QList<QColor> colors;
    connect(&reader, &thumbnail_reader::ready, &reader, [&colors](const QImage &image) { colors.append(image.pixelColor(50, 50)); });
    reader.request(2.0);
    QTRY_COMPARE(colors.size(), 1);
    QVERIFY(colors.first().red() > 200);
    colors.clear();

    reader.request(2.0);
    QTest::qSleep(80);
    reader.request(15.0);
    QTRY_VERIFY(!colors.isEmpty());
    QCOMPARE(colors.size(), 1);
    QVERIFY(colors.first().blue() > 200);
}

void preview_tests::thumbnail_after_idle()
{
    thumbnail_reader reader({path("color.mkv").toStdString(), 0, 0, {0, 1}}, {200, 200});
    QSignalSpy ready(&reader, &thumbnail_reader::ready);
    reader.request(2.0);
    QTRY_COMPARE(ready.size(), 1);
    QTest::qWait(5200);
    // 先访问缓存，再请求一张需要重新解码的小图。
    reader.request(2.0);
    QTRY_COMPARE(ready.size(), 2);
    QCOMPARE(ready[0].first().value<QImage>(), ready[1].first().value<QImage>());
    reader.request(15.0);
    QTRY_COMPARE(ready.size(), 3);
    QVERIFY(ready[2].first().value<QImage>().pixelColor(50, 50).blue() > 200);
}

void preview_tests::first_frame_handoff()
{
    auto frame = [](int64_t pts)
    {
        auto result = std::make_shared<media_frame>();
        result->set_timestamp(pts);
        return result;
    };
    QList<qint64> shown;
    auto present = [&](const std::shared_ptr<media_frame> &picture)
    {
        shown.append(picture->timestamp());
        return true;
    };
    for (bool prepared : {true, false})
    {
        seek_preview preview;
        shown.clear();
        if (prepared)
        {
            QVERIFY(preview.publish(frame(20)));
            QVERIFY(shown.isEmpty());
        }
        preview.on_first(20, present);
        if (!prepared)
        {
            QVERIFY(preview.publish(frame(20)));
        }
        QVERIFY(preview.publish(frame(21)));
        QCOMPARE(shown, QList<qint64>{20});
        auto next = preview.take();
        QVERIFY(next);
        QCOMPARE(next->timestamp(), 21);
        preview.close();
        QVERIFY(!preview.publish(frame(22)));
    }
    shown.clear();
    seek_preview cancelled;
    cancelled.on_first(20, present);
    cancelled.close();
    QVERIFY(!cancelled.publish(frame(20)));
    seek_preview wrong;
    wrong.on_first(20, present);
    QVERIFY(!wrong.publish(frame(19)));
    QVERIFY(shown.isEmpty());
}

void preview_tests::deferred_steps()
{
    seek_preview preview(seek_preview::startup::deferred);
    auto frame = std::make_shared<media_frame>();
    frame->set_timestamp(10);
    preview.on_first(10, [](auto) { return true; });
    QVERIFY(preview.publish(frame));
    QVERIFY(preview.wait_consumed());
    auto next = std::make_shared<media_frame>();
    next->set_timestamp(11);
    QVERIFY(preview.publish(next));
    QVERIFY(!preview.publish(frame));
    preview.request_step();
    QCOMPARE(preview.wait_step(), next);
    QVERIFY(preview.wait_consumed());
    preview.close();
    QVERIFY(!preview.wait_step());
    QVERIFY(!preview.wait_consumed());
}

void preview_tests::exact_frame_and_cancellation()
{
    if (!media_fixture::has_encoder("libx264"))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    const QString clip = path("exact.mkv");
    media_fixture::run_ffmpeg({"-f",
                               "lavfi",
                               "-i",
                               "color=black:s=3840x2160:r=4:d=1[a];color=white:s=3840x2160:r=4:d=1[b];[a][b]concat",
                               "-c:v",
                               "libx264",
                               "-threads",
                               "2",
                               "-preset",
                               "ultrafast",
                               "-g",
                               "12",
                               "-bf",
                               "2",
                               "-x264-params",
                               "b-adapt=0:b-pyramid=none",
                               "-sc_threshold",
                               "0",
                               "-output_ts_offset",
                               "3",
                               clip});
    thumbnail_reader reader({clip.toStdString(), 0, 0, {0, 1}}, {200, 200});
    const auto request = [&](double seconds)
    {
        auto frames = std::make_shared<seek_preview>();
        reader.request_exact(seconds, frames);
        return frames;
    };
    const auto superseded = request(0.5);
    auto frames = request(1.25);
    const auto next = [&]()
    {
        std::shared_ptr<media_frame> picture;
        QDeadlineTimer deadline(3000);
        while (!(picture = frames->take()) && !deadline.hasExpired())
        {
            QTest::qWait(5);
        }
        return picture;
    };
    auto picture = next();
    QVERIFY(picture);
    QCOMPARE(picture->timestamp(), 1250);
    QCOMPARE(picture->raw()->width, 3840);
    QVERIFY(picture->raw()->data[0][0] > 220);
    QVERIFY(!superseded->take());

    frames = request(0.5);
    for (int pts = 500; pts <= 1750; pts += 250)
    {
        picture = next();
        QVERIFY(picture);
        QCOMPARE(picture->timestamp(), pts);
        const int luma = picture->raw()->data[0][0];
        QVERIFY(pts < 1000 ? luma < 30 : luma > 220);
    }
    frames = request(1.75);
    picture = next();
    QVERIFY(picture);
    QCOMPARE(picture->timestamp(), 1750);
    QVERIFY(picture->raw()->data[0][0] > 220);

    frames = request(0.5);
    QTest::qSleep(250);
    reader.cancel_exact();
    QVERIFY(!frames->take());
    frames = request(1.125);
    QTest::qWait(250);
    QVERIFY(!frames->take());

    QSignalSpy ready(&reader, &thumbnail_reader::ready);
    reader.request(1.25);
    frames = request(1.25);
    reader.cancel_exact();
    QTRY_COMPARE(ready.size(), 1);
    QVERIFY(ready.first().first().value<QImage>().pixelColor(50, 50).red() < 30);
}

void preview_tests::exact_seeks_change_direction()
{
    if (!media_fixture::has_encoder("libx264"))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    const QString clip = path("direction.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i",
                               "color=black:s=3840x2160:r=20:d=1[a];color=white:s=3840x2160:r=20:d=1[b];[a][b]concat",
                               "-c:v", "libx264", "-threads", "2", "-preset", "ultrafast", "-g", "20",
                               "-bf", "3", "-x264-params", "b-adapt=0:scenecut=0", "-output_ts_offset", "3", clip});
    thumbnail_reader reader({clip.toStdString(), 0, 0, {0, 1}}, {200, 200});
    const auto check = [&](int ms)
    {
        auto frames = std::make_shared<seek_preview>();
        reader.request_exact(ms / 1000.0, frames);
        std::shared_ptr<media_frame> frame;
        QTRY_VERIFY_WITH_TIMEOUT(frame || (frame = frames->take()), 3000);
        QCOMPARE(frame->timestamp(), ms);
        const int luma = frame->raw()->data[0][0];
        QVERIFY(ms < 1000 ? luma < 30 : luma > 220);
    };
    for (int ms : {0, 350, 850, 1150, 1550, 350, 350, 1150})
    {
        check(ms);
    }
    QSignalSpy ready(&reader, &thumbnail_reader::ready);
    reader.request(0.25);
    QTRY_COMPARE(ready.size(), 1);
    QVERIFY(ready.first().first().value<QImage>().pixelColor(50, 50).red() < 30);
    check(1450);
    reader.cancel_exact();
    QTest::qWait(600);
    check(1850);
}

void preview_tests::exact_pixels_survive_seeks()
{
    if (!media_fixture::has_encoder("libx264"))
    {
        QSKIP("此项需要 FFmpeg 的 libx264 编码器");
    }
    const QString clip = path("pixels.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "testsrc2=s=3890x2140:r=10:d=1.6", "-c:v", "libx264", "-threads", "2",
                               "-preset", "ultrafast", "-g", "8", "-bf", "3", "-x264-params", "b-adapt=0:scenecut=0", clip});
    const QString hashes = path("pixels.sha256");
    media_fixture::run_ffmpeg({"-threads", "2", "-i", clip, "-f", "framehash", "-hash", "sha256", hashes});
    QFile reference(hashes);
    QVERIFY(reference.open(QIODevice::ReadOnly));
    QList<QByteArray> expected;
    while (!reference.atEnd())
    {
        const auto line = reference.readLine();
        if (!line.startsWith('#'))
        {
            expected.append(line.split(',').last().trimmed());
        }
    }
    QCOMPARE(expected.size(), 16);

    QList<std::shared_ptr<media_frame>> held;
    {
        thumbnail_reader reader({clip.toStdString(), 0}, {200, 200});
        for (int index : {5, 6, 13, 2, 11, 15, 0})
        {
            auto frames = std::make_shared<seek_preview>();
            reader.request_exact(index / 10.0, frames);
            std::shared_ptr<media_frame> picture;
            QTRY_VERIFY_WITH_TIMEOUT(picture || (picture = frames->take()), 3000);
            QCOMPARE(picture->timestamp(), index * 100);
            held.append(picture);
        }
    }
    // 读头已经销毁。逐行核对可见像素，跳过解码器对齐所需的填充。
    for (const auto &picture : held)
    {
        const AVFrame *raw = picture->raw();
        QCOMPARE(raw->format, int(AV_PIX_FMT_YUV420P));
        QCOMPARE(raw->width, 3890);
        QCOMPARE(raw->height, 2140);
        QCryptographicHash hash(QCryptographicHash::Sha256);
        for (int plane = 0; plane < 3; ++plane)
        {
            const int divisor = plane == 0 ? 1 : 2;
            for (int y = 0; y < raw->height / divisor; ++y)
            {
                const auto *row = reinterpret_cast<const char *>(raw->data[plane] + y * raw->linesize[plane]);
                hash.addData(QByteArray::fromRawData(row, raw->width / divisor));
            }
        }
        QCOMPARE(hash.result().toHex(), expected.at(picture->timestamp() / 100));
    }
}

void preview_tests::unreadable_file_is_silent()
{
    thumbnail_reader reader({path("missing.mkv").toStdString(), 0, 0, {0, 1}}, {200, 200});
    QSignalSpy ready(&reader, &thumbnail_reader::ready);
    reader.request(1.0);
    QTest::qWait(100);
    reader.request(2.0);
    QTest::qWait(100);
    QVERIFY(ready.isEmpty());
}

void preview_tests::open(const QString &name)
{
    QSettings("gyl30", "VideoPlayer").clear();
    window_ = std::make_unique<main_window>();
    window_->show();
    slider_ = window_->findChild<QSlider *>("seekSlider");
    window_->open_media({QUrl::fromLocalFile(path(name))});
    QVERIFY(slider_->isEnabled());
}

void preview_tests::hover(double ratio) const
{
    const QPointF position(slider_->width() * ratio, 8);
    QMouseEvent move(QEvent::MouseMove, position, slider_->mapToGlobal(position), Qt::NoButton, Qt::NoButton, Qt::NoModifier);
    QApplication::sendEvent(slider_, &move);
}

void preview_tests::same_second_follows_mouse()
{
    open("color.mkv");
    auto *seek = qobject_cast<seek_slider *>(slider());
    QVERIFY(seek != nullptr);
    seek->set_chapters({{0.0, "第一章"}});
    QSignalSpy requested(seek, &seek_slider::time_hovered);
    hover(0.4);
    const auto *tip = window_->findChild<QLabel *>("seekTimeTip");
    QVERIFY(tip != nullptr && tip->text().contains("第一章"));
    const int left = tip->x();
    hover(0.41);
    QVERIFY(tip->x() > left);
    QCOMPARE(requested.size(), 1);
    seek->set_chapters({{0.0, "新标题"}});
    hover(0.41);
    QVERIFY(tip->text().contains("新标题"));
}

void preview_tests::hover_shows_picture()
{
    open("color.mkv");
    const auto color = [this]()
    {
        const QImage image = preview()->grab().toImage();
        return image.pixelColor(image.rect().center());
    };
    hover(0.2);
    QTRY_VERIFY(preview()->isVisible() && color().red() > 200);
    const auto *tip = window_->findChild<QLabel *>("seekTimeTip");
    QVERIFY(preview()->geometry().bottom() < tip->geometry().top());
    hover(0.8);
    QTRY_VERIFY(color().blue() > 200);
    hover(1.0);
    QVERIFY(window_->rect().contains(preview()->geometry()));

    QEvent leave(QEvent::Leave);
    QApplication::sendEvent(slider_, &leave);
    QVERIFY(!preview()->isVisible());
    QTest::qWait(200);
    QVERIFY(!preview()->isVisible());

    QTest::keyClick(window_.get(), Qt::Key_F);
    QVERIFY(window_->isFullScreen());
    QCOMPARE(slider_->window(), window_.get());
    QTest::mouseMove(window_.get(), QPoint(40, 40));
    QTest::mouseMove(window_.get(), QPoint(100, window_->height() - 20));
    QTRY_VERIFY(slider_->isVisible());
    hover(0.2);
    QTRY_VERIFY(preview()->isVisible() && color().red() > 200);
    QVERIFY(QMetaObject::invokeMethod(window_.get(), "on_stop_pressed", Qt::DirectConnection));
    QVERIFY(!preview()->isVisible());
}

void preview_tests::sound_has_no_picture()
{
    open("sound.mka");
    hover(0.5);
    QTest::qWait(300);
    QVERIFY(!preview()->isVisible());
}

QTEST_MAIN(preview_tests)
#include "preview_tests.moc"
