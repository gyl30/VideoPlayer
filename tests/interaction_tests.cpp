#include <QtTest>
#include <QMenu>
#include <QPushButton>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include "log.h"
#include "main_window.h"
#include "playlist_store.h"

class interaction_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void empty_state_follows_playback();
    void double_click_toggles_fullscreen();
    void double_click_without_video_is_ignored();
    void fullscreen_controls_hide_when_idle();
    void fullscreen_controls_stay_while_focused();
    void fullscreen_returns_controls();
    void closing_in_fullscreen();
    void more_menu_lists_actions();
    void more_menu_toggles_match_shortcuts();
    void starts_without_focused_button();
    void seek_focus_is_visible();
    void focus_is_visible_data();
    void focus_is_visible();
    void mouse_click_keeps_focus();
    void focused_button_takes_key_data();
    void focused_button_takes_key();
    void space_pauses_without_focused_button();
    void tab_follows_screen_order();
    void icon_buttons_have_names();

   private:
    void play();
    void double_click_video();
    void enter_fullscreen();
    [[nodiscard]] QPushButton *button(const QString &tool_tip) const;
    [[nodiscard]] QWidget *child(const char *name) const { return window_->findChild<QWidget *>(name); }
    [[nodiscard]] bool playing() const { return window_->findChild<QSlider *>("seekSlider")->isEnabled(); }

    QTemporaryDir directory_;
    QString video_path_;
    std::unique_ptr<main_window> window_;
    // 全屏时控制栏不再属于主窗口，提前记下。
    QWidget *panel_ = nullptr;
    QWidget *video_ = nullptr;
};

void interaction_tests::initTestCase()
{
    QVERIFY(directory_.isValid());
    QSettings::setDefaultFormat(QSettings::IniFormat);
    QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, directory_.path());
    QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, directory_.path());
    QVERIFY(QSettings("gyl30", "VideoPlayer").fileName().startsWith(directory_.path()));
    set_level("err");

    video_path_ = directory_.filePath("video.mkv");
    QProcess ffmpeg;
    ffmpeg.start("ffmpeg",
                 {"-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=64x48:rate=10:duration=60", "-c:v", "mpeg4", video_path_});
    QVERIFY(ffmpeg.waitForFinished());
    QCOMPARE(ffmpeg.exitCode(), 0);
}

void interaction_tests::init()
{
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
    playlist_store store;
    store.ensure_default_playlist();
    store.add_path(store.active_playlist_id(), video_path_);
    store.save(settings);
    settings.sync();

    window_ = std::make_unique<main_window>();
    window_->show();
    window_->activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(window_.get()));
    panel_ = child("controlPanel");
    video_ = child("videoSurface");
    QVERIFY(panel_ != nullptr);
    QVERIFY(video_ != nullptr);
}

void interaction_tests::cleanup() { window_.reset(); }

QPushButton *interaction_tests::button(const QString &tool_tip) const
{
    for (auto *candidate : window_->findChildren<QPushButton *>())
    {
        if (candidate->toolTip() == tool_tip)
        {
            return candidate;
        }
    }
    return nullptr;
}

void interaction_tests::play()
{
    QVERIFY(QMetaObject::invokeMethod(window_.get(), "on_toggle_pause", Qt::DirectConnection));
    QVERIFY(playing());
}

void interaction_tests::double_click_video()
{
    QTest::mouseDClick(video_, Qt::LeftButton);
    // mouseDClick 不发送最后一次释放。
    QTest::mouseRelease(video_, Qt::LeftButton);
}

void interaction_tests::enter_fullscreen()
{
    play();
    QTest::keyClick(window_.get(), Qt::Key_F);
    QVERIFY(!window_->isVisible());
    QVERIFY(video_->window() != window_.get());
}

void interaction_tests::empty_state_follows_playback()
{
    QWidget *guide = child("emptyState");
    QVERIFY(guide != nullptr);
    QVERIFY(guide->isVisible());
    QCOMPARE(guide->size(), child("videoFrame")->size());
    window_->resize(960, 480);
    QTRY_COMPARE(guide->size(), child("videoFrame")->size());

    play();
    QVERIFY(!guide->isVisible());
    button("停止")->click();
    QVERIFY(guide->isVisible());
}

void interaction_tests::double_click_toggles_fullscreen()
{
    play();
    double_click_video();
    QTRY_VERIFY(!window_->isVisible());
    QVERIFY(video_->isVisible());
    double_click_video();
    QTRY_VERIFY(window_->isVisible());
    QCOMPARE(video_->window(), window_.get());
}

void interaction_tests::double_click_without_video_is_ignored()
{
    double_click_video();
    QTest::qWait(100);
    QVERIFY(window_->isVisible());
}

void interaction_tests::fullscreen_controls_hide_when_idle()
{
    enter_fullscreen();
    QWidget *fullscreen = video_->window();
    QCOMPARE(panel_->window(), fullscreen);
    QVERIFY(panel_->isVisible());
    QCOMPARE(panel_->geometry().bottom(), fullscreen->rect().bottom());
    QCOMPARE(panel_->width(), fullscreen->width());

    QTest::mouseMove(fullscreen, QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 5000);
    QCOMPARE(fullscreen->cursor().shape(), Qt::BlankCursor);

    QTest::mouseMove(fullscreen, QPoint(60, 60));
    QTRY_VERIFY(panel_->isVisible());
    QVERIFY(fullscreen->cursor().shape() != Qt::BlankCursor);

    // 光标停在控制栏上时不隐藏。
    QTest::mouseMove(fullscreen, panel_->geometry().center());
    QTest::qWait(3500);
    QVERIFY(panel_->isVisible());
}

void interaction_tests::fullscreen_controls_stay_while_focused()
{
    QPushButton *stop = button("停止");
    enter_fullscreen();
    QTest::mouseMove(video_->window(), QPoint(20, 20));
    stop->setFocus(Qt::TabFocusReason);
    QVERIFY(stop->hasFocus());
    QTest::qWait(3500);
    QVERIFY(panel_->isVisible());
}

void interaction_tests::fullscreen_returns_controls()
{
    QWidget *playlist = button("显示播放列表");
    const QRect geometry = panel_->geometry();
    enter_fullscreen();
    QVERIFY(!playlist->isVisible());
    QTest::mouseMove(video_->window(), QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 5000);

    QTest::keyClick(video_->window(), Qt::Key_F);
    QVERIFY(window_->isVisible());
    QCOMPARE(panel_->window(), window_.get());
    QVERIFY(panel_->isVisible());
    QVERIFY(playlist->isVisible());
    QTRY_COMPARE(panel_->geometry(), geometry);
}

void interaction_tests::closing_in_fullscreen()
{
    enter_fullscreen();
    QPointer<QWidget> fullscreen = video_->window();
    window_.reset();
    QVERIFY(fullscreen.isNull());
}

void interaction_tests::more_menu_lists_actions()
{
    QPushButton *more = button("更多");
    QVERIFY(more != nullptr);
    more->click();
    auto *menu = qobject_cast<QMenu *>(QApplication::activePopupWidget());
    QVERIFY(menu != nullptr);
    QStringList names;
    for (const QAction *action : menu->actions())
    {
        if (!action->isSeparator())
        {
            names.append(action->text().section('\t', 0, 0));
        }
    }
    QCOMPARE(names, QStringList({"截图", "顺播", "媒体信息", "最近播放", "快捷键说明"}));
    QVERIFY(!menu->actions().front()->isEnabled());
    menu->close();
}

void interaction_tests::more_menu_toggles_match_shortcuts()
{
    QPushButton *more = button("更多");
    QVERIFY(more != nullptr);
    more->click();
    auto *menu = qobject_cast<QMenu *>(QApplication::activePopupWidget());
    QVERIFY(menu != nullptr);
    const QList<QAction *> toggles = {menu->actions().at(1), menu->actions().at(2)};
    menu->close();
    for (QAction *action : toggles)
    {
        QVERIFY(!action->isChecked());
    }

    QTest::keyClick(window_.get(), Qt::Key_L, Qt::ControlModifier);
    QTest::keyClick(window_.get(), Qt::Key_I, Qt::ControlModifier);
    more->click();
    menu->close();
    for (QAction *action : toggles)
    {
        QVERIFY2(action->isChecked(), qPrintable(action->text()));
        action->trigger();
    }
    more->click();
    menu->close();
    for (QAction *action : toggles)
    {
        QVERIFY2(!action->isChecked(), qPrintable(action->text()));
    }
}

void interaction_tests::starts_without_focused_button()
{
    QCOMPARE(QApplication::focusWidget(), window_.get());
}

void interaction_tests::seek_focus_is_visible()
{
    play();
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    QTest::keyClick(window_.get(), Qt::Key_Space);
    const QImage normal = slider->grab().toImage();
    slider->setFocus(Qt::TabFocusReason);
    const QImage focused = slider->grab().toImage();
    QVERIFY(focused != normal);
    // 只有滑块变化，轨道上方仍是背景色。
    QCOMPARE(focused.pixel(slider->width() / 2, 0), normal.pixel(slider->width() / 2, 0));
    QVERIFY(QColor(normal.pixel(slider->width() / 2, 0)) != QColor("#07c160"));
}

void interaction_tests::focus_is_visible_data()
{
    QTest::addColumn<QString>("tool_tip");
    for (const char *tool_tip : {"播放/暂停", "停止", "静音", "打开媒体", "播放速度：1x", "关闭"})
    {
        QTest::newRow(tool_tip) << QString(tool_tip);
    }
}

void interaction_tests::focus_is_visible()
{
    QFETCH(QString, tool_tip);
    QPushButton *target = button(tool_tip);
    QVERIFY(target != nullptr);
    const QImage normal = target->grab().toImage();
    target->setFocus(Qt::TabFocusReason);
    QVERIFY(target->hasFocus());
    QVERIFY(target->grab().toImage() != normal);
}

void interaction_tests::mouse_click_keeps_focus()
{
    QTest::mouseClick(button("静音"), Qt::LeftButton);
    QCOMPARE(QApplication::focusWidget(), window_.get());
}

void interaction_tests::focused_button_takes_key_data()
{
    QTest::addColumn<Qt::Key>("key");
    QTest::newRow("空格") << Qt::Key_Space;
    QTest::newRow("回车") << Qt::Key_Return;
}

void interaction_tests::focused_button_takes_key()
{
    QFETCH(Qt::Key, key);
    play();
    QPushButton *stop = button("停止");
    stop->setFocus(Qt::TabFocusReason);
    QTest::keyClick(stop, key);
    QVERIFY(!playing());
}

void interaction_tests::space_pauses_without_focused_button()
{
    play();
    QWidget *play_button = child("playButton");
    const QImage before = play_button->grab().toImage();
    QTest::keyClick(window_.get(), Qt::Key_Space);
    QVERIFY(playing());
    QVERIFY(play_button->grab().toImage() != before);
}

void interaction_tests::tab_follows_screen_order()
{
    play();
    button("停止")->setFocus(Qt::TabFocusReason);
    int previous = -1;
    for (int i = 0; i < 6; ++i)
    {
        const QWidget *focused = QApplication::focusWidget();
        QVERIFY(focused != nullptr);
        const int x = focused->mapTo(window_.get(), QPoint()).x();
        QVERIFY2(x > previous, qPrintable(focused->toolTip()));
        previous = x;
        QTest::keyClick(QApplication::focusWidget(), Qt::Key_Tab);
    }
}

void interaction_tests::icon_buttons_have_names()
{
    int count = 0;
    for (const auto *candidate : window_->findChildren<QAbstractButton *>())
    {
        if (candidate->text().isEmpty())
        {
            ++count;
            QVERIFY2(!candidate->accessibleName().isEmpty(), qPrintable(candidate->objectName() + " " + candidate->toolTip()));
        }
    }
    QVERIFY(count >= 15);

    QPushButton *mute = button("静音");
    mute->click();
    QCOMPARE(mute->accessibleName(), mute->toolTip());
    for (const char *name : {"seekSlider", "volumeMeter", "playlistView"})
    {
        QVERIFY2(!child(name)->accessibleName().isEmpty(), name);
    }
}

QTEST_MAIN(interaction_tests)
#include "interaction_tests.moc"
