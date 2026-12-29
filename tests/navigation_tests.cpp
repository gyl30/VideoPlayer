#include <QMenu>
#include <QMouseEvent>
#include <QLabel>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include <QtTest>
#include <cmath>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "video_widget.h"

class navigation_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void steps_one_frame_data();
    void steps_one_frame();
    void stepping_pauses_playback();
    void paused_slider_key_updates_frame();
    void paused_slider_move_supersedes_nearby_seek();
    void stepping_stops_at_edges();
    void resumes_from_stepped_frame_data();
    void resumes_from_stepped_frame();
    void repeats_marked_part();
    void loop_covers_end_of_file();
    void loop_marks_are_checked();
    void chapters_are_listed();
    void chapters_keys_move_between();
    void media_without_chapters();

   private:
    void open(const QString &path);
    void press(Qt::Key key) { QTest::keyClick(window_.get(), key); }
    void seek(double seconds);
    [[nodiscard]] int frame() const;
    [[nodiscard]] QMenu *menu(const QString &title) const;

    QTemporaryDir directory_;
    QString media_path_;
    QString video_only_path_;
    QString variable_path_;
    QString offset_path_;
    QString chapter_path_;
    std::unique_ptr<main_window> window_;
};

void navigation_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    media_path_ = directory_.filePath("media.mkv");
    video_only_path_ = directory_.filePath("video-only.mkv");
    variable_path_ = directory_.filePath("variable.mkv");
    offset_path_ = directory_.filePath("offset.ts");
    chapter_path_ = directory_.filePath("chapters.mkv");
    const QString metadata_path = directory_.filePath("chapters.txt");
    QFile metadata(metadata_path);
    QVERIFY(metadata.open(QIODevice::WriteOnly));
    metadata.write(";FFMETADATA1\n"
                   "[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=4000\ntitle=开场 & 介绍\n"
                   "[CHAPTER]\nTIMEBASE=1/1000\nSTART=4000\nEND=8000\n"
                   "[CHAPTER]\nTIMEBASE=1/1000\nSTART=8000\nEND=12000\ntitle=<b>结尾</b>\n");
    metadata.close();

    // 亮度随帧号递增，由画面即可读出帧号；关键帧相隔 10 秒。
    const QStringList video = {"-f", "lavfi", "-i", "color=black:size=64x48:rate=10:duration=12,format=yuv420p,geq=lum='16+1.75*N':cb=128:cr=128"};
    const QStringList audio = {"-f", "lavfi", "-i", "sine=duration=12"};
    const QStringList encode = {"-c:v", "mpeg4", "-q:v", "1", "-g", "100", "-bf", "2", "-sc_threshold", "1000000000"};
    const QList<QStringList> commands = {
        // AAC 会使整个文件的时间后移二十毫秒，这里需要帧恰好落在整数时刻。
        video + audio + encode + QStringList{"-c:a", "flac", media_path_},
        QStringList{"-i", media_path_, "-c", "copy", "-an", video_only_path_},
        // 奇数帧之后的间隔是偶数帧之后的三倍。
        video + encode + QStringList{"-vf", "setpts='4*floor(N/2)+mod(N\\,2)'", "-vsync", "vfr", variable_path_},
        video + audio + encode + QStringList{"-c:a", "mp2", "-output_ts_offset", "100", offset_path_},
        QStringList{"-i", media_path_, "-i", metadata_path, "-map", "0", "-map_chapters", "1", "-c", "copy", chapter_path_},
    };
    for (const QStringList &command : commands)
    {
        media_fixture::run_ffmpeg(command);
    }
}

void navigation_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    window_ = std::make_unique<main_window>();
    window_->show();
    window_->activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(window_.get()));
}

void navigation_tests::cleanup() { window_.reset(); }

void navigation_tests::open(const QString &path)
{
    window_->open_media({QUrl::fromLocalFile(path)});
    QCOMPARE(window_->status().state, playback_state::playing);
    QTRY_VERIFY(frame() >= 0);
}

void navigation_tests::seek(double seconds)
{
    QSignalSpy finished(window_.get(), &main_window::seeked);
    window_->seek_to(seconds);
    QVERIFY(finished.wait());
}

int navigation_tests::frame() const
{
    const QImage image = window_->findChild<video_widget *>("videoSurface")->capture_frame();
    if (image.isNull())
    {
        return -1;
    }
    // 生成素材时亮度向下取整，还原时补上平均误差。
    const double luma = std::round(qGray(image.pixel(32, 24)) * 219.0 / 255.0);
    return static_cast<int>(std::lround((luma + 0.375) / 1.75));
}

QMenu *navigation_tests::menu(const QString &title) const
{
    for (QMenu *candidate : window_->findChildren<QMenu *>())
    {
        if (candidate->title() == title)
        {
            return candidate;
        }
    }
    return nullptr;
}

void navigation_tests::steps_one_frame_data()
{
    QTest::addColumn<QString>("path");
    QTest::newRow("音视频") << media_path_;
    QTest::newRow("仅视频") << video_only_path_;
    QTest::newRow("变帧率") << variable_path_;
    QTest::newRow("起始时间不为零") << offset_path_;
}

void navigation_tests::steps_one_frame()
{
    QFETCH(QString, path);
    open(path);
    window_->execute(player_command::pause);
    seek(5.07);
    QTRY_VERIFY(frame() > 10);
    QTest::qWait(150);
    int current = frame();

    for (int count = 0; count < 5; ++count)
    {
        press(Qt::Key_Period);
        ++current;
        QTRY_COMPARE(frame(), current);
        QTest::qWait(30);
        QCOMPARE(frame(), current);
    }
    for (int count = 0; count < 8; ++count)
    {
        press(Qt::Key_Comma);
        --current;
        QTRY_COMPARE(frame(), current);
        QTest::qWait(30);
        QCOMPARE(frame(), current);
    }
    press(Qt::Key_Period);
    QTRY_COMPARE(frame(), current + 1);
    QCOMPARE(window_->status().state, playback_state::paused);
}

void navigation_tests::paused_slider_key_updates_frame()
{
    open(video_only_path_);
    window_->execute(player_command::pause);
    seek(3.0);
    QTRY_COMPARE(frame(), 30);
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    slider->setFocus(Qt::TabFocusReason);
    QTest::keyClick(slider, Qt::Key_Home);
    QTRY_COMPARE_WITH_TIMEOUT(frame(), 0, 1000);
    QCOMPARE(slider->value(), 0);
    QCOMPARE(window_->position(), 0.0);
    QCOMPARE(window_->status().state, playback_state::paused);
}

void navigation_tests::paused_slider_move_supersedes_nearby_seek()
{
    open(video_only_path_);
    window_->execute(player_command::pause);
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    window_->seek_to(5.75);
    slider->triggerAction(QAbstractSlider::SliderSingleStepAdd);
    QTRY_COMPARE(frame(), 60);
    QCOMPARE(window_->position(), 6.0);
    QCOMPARE(window_->status().state, playback_state::paused);
}

void navigation_tests::stepping_pauses_playback()
{
    open(media_path_);
    press(Qt::Key_Period);
    QCOMPARE(window_->status().state, playback_state::paused);
    QTest::qWait(150);
    const int current = frame();
    QTest::qWait(300);
    QCOMPARE(frame(), current);
}

void navigation_tests::stepping_stops_at_edges()
{
    open(video_only_path_);
    window_->execute(player_command::pause);
    seek(0.0);
    QTRY_COMPARE(frame(), 0);
    press(Qt::Key_Comma);
    QTest::qWait(200);
    QCOMPARE(frame(), 0);

    seek(11.7);
    QTRY_COMPARE(frame(), 117);
    for (int count = 0; count < 6; ++count)
    {
        press(Qt::Key_Period);
        QTest::qWait(60);
    }
    QTest::qWait(500);
    QCOMPARE(frame(), 119);
    QCOMPARE(window_->status().state, playback_state::paused);
    press(Qt::Key_Comma);
    QTRY_COMPARE(frame(), 118);
}

void navigation_tests::resumes_from_stepped_frame_data()
{
    QTest::addColumn<bool>("audio");
    QTest::newRow("恢复时对齐音轨") << true;
    QTest::newRow("无声视频直接继续") << false;
}

void navigation_tests::resumes_from_stepped_frame()
{
    QFETCH(bool, audio);
    open(audio ? media_path_ : video_only_path_);
    window_->execute(player_command::pause);
    seek(3.0);
    QTRY_COMPARE(frame(), 30);
    for (int count = 1; count <= 15; ++count)
    {
        press(Qt::Key_Period);
        QTRY_COMPARE(frame(), 30 + count);
    }
    QVERIFY(std::abs(window_->position() - 4.5) < 0.05);

    QSignalSpy jumps(window_.get(), &main_window::seeked);
    press(Qt::Key_Space);
    QTRY_VERIFY_WITH_TIMEOUT(frame() > 47, 1000);
    QVERIFY(window_->position() >= 4.5);
    QCOMPARE(jumps.count(), audio ? 1 : 0);
}

void navigation_tests::repeats_marked_part()
{
    open(media_path_);
    window_->execute(player_command::pause);
    seek(2.0);
    press(Qt::Key_L);
    seek(3.0);
    press(Qt::Key_L);
    seek(2.8);
    QSignalSpy jumps(window_.get(), &main_window::seeked);
    press(Qt::Key_Space);
    QTRY_VERIFY_WITH_TIMEOUT(jumps.size() >= 2, 4000);
    for (const auto &jump : jumps)
    {
        QCOMPARE(jump.first().toDouble(), 2.0);
    }
    QVERIFY(window_->position() < 3.2);

    press(Qt::Key_L);
    jumps.clear();
    QTRY_VERIFY_WITH_TIMEOUT(window_->position() > 3.5, 4000);
    QVERIFY(jumps.isEmpty());
}

void navigation_tests::loop_covers_end_of_file()
{
    open(media_path_);
    window_->execute(player_command::pause);
    seek(11.0);
    press(Qt::Key_L);
    seek(11.95);
    press(Qt::Key_L);
    QSignalSpy jumps(window_.get(), &main_window::seeked);
    press(Qt::Key_Space);
    QTRY_VERIFY_WITH_TIMEOUT(jumps.size() >= 2, 5000);
    QCOMPARE(window_->status().state, playback_state::playing);
}

void navigation_tests::loop_marks_are_checked()
{
    QMenu *order_menu = menu("播放顺序");
    QVERIFY(order_menu != nullptr);
    const auto text = [order_menu]() { return order_menu->actions().last()->text().section('\t', 0, 0); };
    press(Qt::Key_L);
    QCOMPARE(text(), "设置 AB 循环起点");

    open(media_path_);
    window_->execute(player_command::pause);
    seek(5.0);
    press(Qt::Key_L);
    QCOMPARE(text(), "设置 AB 循环终点");
    // 终点不能在起点之前，也不能紧挨着。
    press(Qt::Key_L);
    seek(3.0);
    press(Qt::Key_L);
    QCOMPARE(text(), "设置 AB 循环终点");
    seek(6.0);
    order_menu->actions().last()->trigger();
    QCOMPARE(text(), "取消 AB 循环");

    // 换文件后不保留。
    open(video_only_path_);
    QCOMPARE(text(), "设置 AB 循环起点");
}

void navigation_tests::chapters_are_listed()
{
    open(chapter_path_);
    window_->execute(player_command::pause);
    QMenu *chapters = menu("章节");
    QVERIFY(chapters != nullptr);
    QVERIFY(chapters->isEnabled());
    QStringList names;
    for (const QAction *action : chapters->actions())
    {
        names.append(action->text());
    }
    QCOMPARE(names, QStringList({"00:00:00  开场 && 介绍", "00:00:04  章节 2", "00:00:08  <b>结尾</b>"}));

    QSignalSpy finished(window_.get(), &main_window::seeked);
    chapters->actions().at(1)->trigger();
    QVERIFY(finished.wait());
    QTRY_COMPARE(frame(), 40);
    chapters->popup(QPoint(0, 0));
    QVERIFY(chapters->actions().at(1)->isChecked());
    chapters->close();

    auto *slider = window_->findChild<QSlider *>("seekSlider");
    const QPointF position(slider->width() * 0.8, 8);
    QMouseEvent move(QEvent::MouseMove, position, slider->mapToGlobal(position), Qt::NoButton, Qt::NoButton, Qt::NoModifier);
    QApplication::sendEvent(slider, &move);
    const auto *tip = window_->findChild<QLabel *>("seekTimeTip");
    QVERIFY(tip != nullptr);
    QCOMPARE(tip->text(), "00:00:10  <b>结尾</b>");
    QCOMPARE(tip->textFormat(), Qt::PlainText);
}

void navigation_tests::chapters_keys_move_between()
{
    open(chapter_path_);
    window_->execute(player_command::pause);
    const auto expect_frame = [this](int expected) { QTRY_COMPARE(frame(), expected); QTest::qWait(50); };
    press(Qt::Key_PageDown);
    expect_frame(40);
    press(Qt::Key_PageDown);
    expect_frame(80);
    press(Qt::Key_PageDown);
    expect_frame(80);
    press(Qt::Key_PageUp);
    expect_frame(40);
    seek(7.5);
    // 已进入本章一段时间，先回到本章开头。
    press(Qt::Key_PageUp);
    expect_frame(40);
    press(Qt::Key_PageUp);
    expect_frame(0);
    press(Qt::Key_PageUp);
    expect_frame(0);
}

void navigation_tests::media_without_chapters()
{
    QMenu *chapters = menu("章节");
    QVERIFY(!chapters->isEnabled());
    press(Qt::Key_PageDown);
    open(chapter_path_);
    QVERIFY(chapters->isEnabled());
    open(media_path_);
    QVERIFY(!chapters->isEnabled());
    press(Qt::Key_PageDown);
    QVERIFY(window_->position() < 3.0);
}

QTEST_MAIN(navigation_tests)
#include "navigation_tests.moc"
