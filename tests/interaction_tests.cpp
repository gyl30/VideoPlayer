#include <QtTest>
#include <QContextMenuEvent>
#include <QDialog>
#include <QHelpEvent>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPushButton>
#include <QScopeGuard>
#include <QScrollArea>
#include <QScrollBar>
#include <QSettings>
#include <QSlider>
#include <QSplitter>
#include <QTemporaryDir>
#include <QToolTip>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playlist_store.h"
#include "shortcuts_help_dialog.h"
#include "theme.h"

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
    void fullscreen_controls_only_at_bottom();
    void fullscreen_controls_ignore_edge_jitter();
    void fullscreen_controls_keep_visible_between_widgets();
    void fullscreen_button_tip_stays_above_controls();
    void fullscreen_volume_feedback();
    void fullscreen_seek_drag_keeps_controls();
    void fullscreen_returns_controls();
    void fullscreen_keeps_window_and_layout();
    void fullscreen_playlist_slides_in();
    void playlist_width_is_remembered();
    void edge_cursor_is_restored();
    void closing_in_fullscreen();
    void playback_context_menu();
    void playback_menu_lists_actions();
    void playback_menu_toggles_match_shortcuts();
    void shortcuts_help_search_and_navigation();
    void shortcuts_help_stays_within_window();
    void media_info_tracks_playback();
    void starts_without_focused_button();
    void seek_focus_is_visible();
    void seek_shows_hovered_time();
    void seek_drag_commits_once();
    void focus_is_visible_data();
    void focus_is_visible();
    void mouse_click_keeps_focus();
    void focused_button_takes_key_data();
    void focused_button_takes_key();
    void space_pauses_without_focused_button();
    void tab_follows_screen_order();
    void icon_buttons_have_names();
    void window_stays_on_top();

   private:
    void play();
    void double_click_video();
    static QMenu *open_context_menu(QWidget *target);
    void enter_fullscreen();
    void hover_fullscreen_controls();
    [[nodiscard]] QPushButton *button(const QString &tool_tip) const;
    [[nodiscard]] QWidget *child(const char *name) const { return window_->findChild<QWidget *>(name); }
    [[nodiscard]] bool playing() const { return window_->findChild<QSlider *>("seekSlider")->isEnabled(); }

    QTemporaryDir directory_;
    QString video_path_;
    std::unique_ptr<main_window> window_;
    QWidget *panel_ = nullptr;
    QWidget *video_ = nullptr;
};

void interaction_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    video_path_ = directory_.filePath("video.mkv");
    media_fixture::run_ffmpeg({"-f", "lavfi", "-i", "testsrc2=size=64x48:rate=10:duration=60", "-c:v", "mpeg4", video_path_});
}

void interaction_tests::init()
{
    QSettings settings("gyl30", "VideoPlayer");
    settings.clear();
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), {video_path_});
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
    QVERIFY(window_->isFullScreen());
    QCOMPARE(video_->window(), window_.get());
}

void interaction_tests::hover_fullscreen_controls()
{
    // 上一个用例的光标可能仍停在底栏内，先移入画面，确保触发真实的跨区移动。
    QTest::mouseMove(window_.get(), QPoint(40, 40));
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 500);
    QTest::mouseMove(window_.get(), panel_->geometry().center());
    QTRY_VERIFY_WITH_TIMEOUT(panel_->isVisible(), 500);
}

void interaction_tests::empty_state_follows_playback()
{
    QWidget *guide = child("emptyState");
    QVERIFY(guide != nullptr);
    QVERIFY(guide->isVisible());
    QCOMPARE(guide->size(), child("videoFrame")->size());
    window_->resize(window_->minimumSize());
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
    QTRY_VERIFY(window_->isFullScreen());
    QVERIFY(video_->isVisible());
    double_click_video();
    QTRY_VERIFY(!window_->isFullScreen());
    QCOMPARE(video_->window(), window_.get());
}

void interaction_tests::double_click_without_video_is_ignored()
{
    double_click_video();
    QTest::qWait(100);
    QVERIFY(window_->isVisible() && !window_->isFullScreen());
}

void interaction_tests::fullscreen_controls_only_at_bottom()
{
    enter_fullscreen();
    QWidget *fullscreen = video_->window();
    QCOMPARE(panel_->window(), fullscreen);
    QVERIFY(!panel_->isVisible());
    QCOMPARE(panel_->geometry().bottom(), fullscreen->rect().bottom());
    QCOMPARE(panel_->width(), fullscreen->width());
    QTest::mouseMove(fullscreen, QPoint(20, 20));
    QTRY_COMPARE_WITH_TIMEOUT(fullscreen->cursor().shape(), Qt::BlankCursor, 5000);

    QTest::mouseMove(fullscreen, QPoint(60, 60));
    QTRY_VERIFY(fullscreen->cursor().shape() != Qt::BlankCursor);
    QTest::mouseClick(fullscreen, Qt::LeftButton, Qt::NoModifier, QPoint(60, 60));
    QTest::keyClick(fullscreen, Qt::Key_Space);
    QCoreApplication::processEvents();
    QVERIFY(!panel_->isVisible());

    const QPoint edge(fullscreen->width() / 2, panel_->y());
    QTest::mouseMove(fullscreen, edge - QPoint(0, 1));
    QVERIFY(!panel_->isVisible());
    QTest::mouseMove(fullscreen, edge);
    QTRY_VERIFY(panel_->isVisible());
    QTest::mouseMove(fullscreen, panel_->geometry().center());
    auto *stop = button("停止");
    stop->setFocus(Qt::TabFocusReason);
    QVERIFY(stop->hasFocus());
    QTest::qWait(3500);
    QVERIFY(panel_->isVisible());
    QTest::mouseMove(fullscreen, fullscreen->rect().center());
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 500);
}

void interaction_tests::fullscreen_controls_ignore_edge_jitter()
{
    enter_fullscreen();
    hover_fullscreen_controls();
    const QPoint edge(window_->width() / 2, panel_->y());
    const QPoint outside = edge - QPoint(0, 1);
    for (int i = 0; i < 3; ++i)
    {
        QTest::mouseMove(window_.get(), outside);
        QTest::qWait(40);
        QVERIFY(panel_->isVisible());
        QTest::mouseMove(window_.get(), edge);
        QTest::qWait(20);
    }
    // 回到底栏后，上一次越界的延时不能再收起它。
    QTest::qWait(2200);
    QVERIFY(panel_->isVisible());
    QElapsedTimer elapsed;
    elapsed.start();
    QTest::mouseMove(window_.get(), outside);
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 2500);
    QVERIFY(elapsed.elapsed() >= 1800);
}

void interaction_tests::fullscreen_controls_keep_visible_between_widgets()
{
    enter_fullscreen();
    hover_fullscreen_controls();
    auto *slider = child("seekSlider");
    auto *play_button = child("playButton");
    QVERIFY(slider && play_button);
    QTest::mouseMove(slider, slider->rect().center());
    QTRY_VERIFY(child("seekPreview") != nullptr);
    QTest::mouseMove(play_button, play_button->rect().center());
    QTest::qWait(200);
    QVERIFY(panel_->isVisible());
}

void interaction_tests::fullscreen_button_tip_stays_above_controls()
{
    enter_fullscreen();
    hover_fullscreen_controls();
    auto *tip = window_->findChild<QLabel *>("fullscreenButtonTip");
    QVERIFY(tip);
    QVERIFY(tip->testAttribute(Qt::WA_TransparentForMouseEvents));
    // 进入全屏前的窗口提示由 Qt 异步收起。
    QTRY_VERIFY_WITH_TIMEOUT(!QToolTip::isVisible(), 1000);
    const QList<QWidget *> targets{child("volumeIcon"), child("playButton"), button("显示播放列表")};
    for (auto *target : targets)
    {
        QVERIFY(target);
        // 原生提示在屏幕底部向上翻转，曾经盖住按钮右半边。
        const QPoint position(target->width() * 3 / 4, target->height() / 2);
        QTest::mouseMove(target, position);
        QTRY_VERIFY(tip->isVisible() && tip->text() == target->toolTip());
        QVERIFY(window_->rect().contains(tip->geometry()));
        QVERIFY(tip->geometry().bottom() < panel_->mapTo(window_.get(), QPoint()).y());
        QHelpEvent help(QEvent::ToolTip, position, target->mapToGlobal(position));
        QApplication::sendEvent(target, &help);
        QVERIFY(!QToolTip::isVisible());
        QVERIFY(tip->isVisible() && panel_->isVisible());
    }
    QTest::mouseMove(window_.get(), window_->rect().center());
    QTRY_VERIFY(!tip->isVisible() && !panel_->isVisible());
}

void interaction_tests::fullscreen_volume_feedback()
{
    enter_fullscreen();
    QTest::mouseMove(window_.get(), QPoint(40, 40));
    QTRY_VERIFY(!panel_->isVisible());
    QPointer<QWidget> hint = child("fullscreenVolumeHint");
    QVERIFY(hint && !hint->isVisible());
    QVERIFY(hint->testAttribute(Qt::WA_TransparentForMouseEvents));
    window_->set_volume(80);
    QTest::keyClick(window_.get(), Qt::Key_Up);
    QTRY_COMPARE(hint->accessibleName(), QString("音量 85%"));
    QVERIFY(hint->isVisible() && !panel_->isVisible());
    QVERIFY(hint->x() < window_->width() / 2);
    QTest::keyClick(window_.get(), Qt::Key_I, Qt::ControlModifier);
    auto *info = child("mediaInfoOverlay");
    QTRY_VERIFY(info->isVisible());
    window_->set_volume(125);
    QCOMPARE(hint->accessibleName(), QString("音量放大 125%"));
    QVERIFY(hint->x() > info->mapTo(window_.get(), info->rect().topRight()).x());
    window_->set_volume(0);
    QCOMPARE(hint->accessibleName(), QString("已静音"));
    QTRY_VERIFY_WITH_TIMEOUT(!hint->isVisible(), 1800);
    QVERIFY(!panel_->isVisible());

    window_->set_volume(35);
    QVERIFY(hint->isVisible());
    hover_fullscreen_controls();
    QVERIFY(!hint->isVisible());
    window_->set_volume(115);
    QVERIFY(!hint->isVisible());
    QTest::keyClick(window_.get(), Qt::Key_Escape);
    QTRY_VERIFY(hint.isNull());
}

void interaction_tests::fullscreen_seek_drag_keeps_controls()
{
    enter_fullscreen();
    hover_fullscreen_controls();
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    QVERIFY(slider);
    QTest::mousePress(slider, Qt::LeftButton);
    QVERIFY(slider->isSliderDown());
    const QPoint outside(slider->width() / 3, -80);
    QMouseEvent move(QEvent::MouseMove, outside, slider->mapToGlobal(outside), Qt::NoButton, Qt::LeftButton, Qt::NoModifier);
    QApplication::sendEvent(slider, &move);
    QVERIFY(panel_->isVisible());
    QTest::mouseRelease(slider, Qt::LeftButton, Qt::NoModifier, outside);
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 500);
    QVERIFY(!slider->isSliderDown());
}

void interaction_tests::fullscreen_returns_controls()
{
    const QRect geometry = panel_->geometry();
    enter_fullscreen();
    QTest::mouseMove(video_->window(), QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 5000);

    QTest::keyClick(video_->window(), Qt::Key_F);
    QVERIFY(window_->isVisible() && !window_->isFullScreen());
    QCOMPARE(panel_->window(), window_.get());
    QVERIFY(panel_->isVisible());
    QTRY_COMPARE(panel_->geometry(), geometry);
}

void interaction_tests::fullscreen_keeps_window_and_layout()
{
    play();
    window_->resize(740, 480);
    QCoreApplication::processEvents();
    const QRect normal = window_->geometry();
    const WId id = window_->winId();
    const QWidget *parent = video_->parentWidget();
    const auto *title = child("titleBar");
    QVERIFY(title);
    for (const bool maximized : {false, true})
    {
        if (maximized)
        {
            window_->showMaximized();
            QTRY_VERIFY(window_->isMaximized());
        }
        for (int i = 0; i < 3; ++i)
        {
            QTest::keyClick(window_.get(), Qt::Key_F11);
            QVERIFY(window_->isFullScreen());
            QVERIFY(window_->isVisible() && !title->isVisible());
            QCOMPARE(window_->winId(), id);
            QCOMPARE(video_->window(), window_.get());
            QCOMPARE(video_->parentWidget(), parent);
            QTRY_COMPARE(video_->size(), window_->size());
            QTest::keyClick(window_.get(), Qt::Key_Escape);
            QVERIFY(!window_->isFullScreen());
            QCOMPARE(window_->isMaximized(), maximized);
            QCOMPARE(window_->winId(), id);
            QVERIFY(title->isVisible() && panel_->isVisible());
        }
        window_->showNormal();
        QTRY_COMPARE(window_->geometry(), normal);
    }
}

void interaction_tests::fullscreen_playlist_slides_in()
{
    QWidget *list = child("playlistPanel");
    QPushButton *toggle = button("显示播放列表");
    toggle->click();
    QTRY_COMPARE(list->width(), 260);

    enter_fullscreen();
    QWidget *fullscreen = video_->window();
    QTRY_COMPARE(video_->size(), fullscreen->size());
    const QSize video_size = video_->size();
    QCOMPARE(list->window(), fullscreen);
    QVERIFY(!list->isVisible());
    QVERIFY(!toggle->isChecked());

    // 列表盖在画面右侧，不改变画面大小。
    hover_fullscreen_controls();
    toggle->click();
    QVERIFY(toggle->isChecked());
    QTRY_COMPARE(list->geometry(), QRect(fullscreen->width() - 260, 0, 260, panel_->y()));
    QVERIFY(list->isVisible());
    QCOMPARE(video_->size(), video_size);

    // 从底部移入侧栏只保留侧栏，离开后须从底部重新唤出。
    const QPoint inside_list = list->geometry().center();
    QTest::mouseMove(fullscreen, inside_list);
    QTRY_VERIFY_WITH_TIMEOUT(!panel_->isVisible(), 500);
    QVERIFY(list->isVisible());
    QTest::mouseMove(fullscreen, QPoint(20, 20));
    QTRY_VERIFY_WITH_TIMEOUT(!list->isVisible(), 500);
    QVERIFY(toggle->isChecked());
    QTest::mouseMove(fullscreen, inside_list);
    QVERIFY(!list->isVisible() && !panel_->isVisible());
    QTest::mouseMove(fullscreen, panel_->geometry().center());
    QTRY_VERIFY(list->isVisible() && panel_->isVisible());
    toggle->click();
    QTRY_VERIFY(!list->isVisible());

    // 退出后恢复进入前的状态。
    QTest::keyClick(fullscreen, Qt::Key_F);
    QCOMPARE(list->window(), window_.get());
    QTRY_VERIFY(list->isVisible());
    QVERIFY(toggle->isChecked());
    QTRY_COMPARE(list->width(), 260);
}

void interaction_tests::playlist_width_is_remembered()
{
    window_->resize(1080, 680);
    button("显示播放列表")->click();
    QTRY_COMPARE(child("playlistPanel")->width(), 260);
    QWidget *handle = window_->findChild<QSplitter *>()->handle(1);
    const auto drag = [handle](int distance)
    {
        const auto send = [handle](QEvent::Type type, const QPoint &position, Qt::MouseButton pressed, Qt::MouseButtons buttons)
        {
            QMouseEvent event(type, position, handle->mapToGlobal(position), pressed, buttons, Qt::NoModifier);
            QApplication::sendEvent(handle, &event);
        };
        send(QEvent::MouseButtonPress, QPoint(3, 50), Qt::LeftButton, Qt::LeftButton);
        send(QEvent::MouseMove, QPoint(3 - distance, 50), Qt::NoButton, Qt::LeftButton);
        send(QEvent::MouseButtonRelease, QPoint(3, 50), Qt::LeftButton, Qt::NoButton);
    };
    // 等分隔条完成显示后的首次布局。
    QCoreApplication::processEvents();
    drag(-200);
    QCOMPARE(child("playlistPanel")->width(), 220);
    drag(400);
    QCOMPARE(child("playlistPanel")->width(), 480);

    // 窗口变窄时让出画面的最小宽度，变宽后恢复。
    window_->resize(window_->minimumSize());
    QTRY_VERIFY(child("playlistPanel")->width() < 480);
    QCOMPARE(child("videoFrame")->width(), 320);
    window_->resize(1080, 680);
    QTRY_COMPARE(child("playlistPanel")->width(), 480);

    enter_fullscreen();
    QVERIFY(QTest::qWaitForWindowActive(video_->window()));
    QTest::keyClick(video_->window(), Qt::Key_F);
    QCOMPARE(video_->window(), window_.get());
    QTRY_COMPARE(child("playlistPanel")->width(), 480);

    // 旧窗口销毁时才保存宽度。
    window_.reset();
    window_ = std::make_unique<main_window>();
    window_->resize(1080, 680);
    window_->show();
    button("显示播放列表")->click();
    QTRY_COMPARE(child("playlistPanel")->width(), 480);
}

void interaction_tests::edge_cursor_is_restored()
{
    // 关闭按钮紧贴窗口右边缘。
    QPushButton *close = button("关闭");
    QCOMPARE(close->cursor().shape(), Qt::PointingHandCursor);
    const auto move = [close](const QPoint &position)
    {
        QMouseEvent event(QEvent::MouseMove, position, close->mapToGlobal(position), Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QApplication::sendEvent(close, &event);
    };
    move(QPoint(close->width() - 2, close->height() / 2));
    QCOMPARE(close->cursor().shape(), Qt::SizeHorCursor);
    move(close->rect().center());
    QCOMPARE(close->cursor().shape(), Qt::PointingHandCursor);
}

void interaction_tests::closing_in_fullscreen()
{
    enter_fullscreen();
    QPointer<QWidget> fullscreen = video_->window();
    window_.reset();
    QVERIFY(fullscreen.isNull());
}

QMenu *interaction_tests::open_context_menu(QWidget *target)
{
    const auto pos = target->rect().center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, pos, target->mapToGlobal(pos));
    QApplication::sendEvent(target, &event);
    return qobject_cast<QMenu *>(QApplication::activePopupWidget());
}

void interaction_tests::playback_context_menu()
{
    auto *menu = open_context_menu(child("emptyState"));
    QVERIFY(menu);
    QVERIFY(!menu->actions().isEmpty());
    QAction *fullscreen = menu->actions().first();
    QCOMPARE(fullscreen->text(), QString("全屏\tF11"));
    QVERIFY(!fullscreen->isEnabled());
    QVERIFY(fullscreen->icon().isNull());
    menu->close();

    play();
    QCOMPARE(open_context_menu(video_), menu);
    QVERIFY(fullscreen->isEnabled());
    QTest::keyClick(menu, Qt::Key_Down);
    QTest::keyClick(menu, Qt::Key_Return);
    QTRY_VERIFY(window_->isFullScreen());
    QCOMPARE(open_context_menu(video_), menu);
    QCOMPARE(fullscreen->text(), QString("退出全屏\tF11"));
    QTest::keyClick(menu, Qt::Key_Down);
    QTest::keyClick(menu, Qt::Key_Return);
    QTRY_VERIFY(!window_->isFullScreen());
    QCOMPARE(fullscreen->text(), QString("全屏\tF11"));
}

void interaction_tests::playback_menu_lists_actions()
{
    auto *menu = open_context_menu(panel_);
    QVERIFY(menu);
    QStringList names;
    for (const QAction *action : menu->actions())
    {
        if (!action->isSeparator())
        {
            names.append(action->text().section('\t', 0, 0));
            QVERIFY(action->icon().isNull());
        }
    }
    const QStringList expected = {"全屏", "截图", "播放顺序", "章节", "音轨", "字幕", "画面",
                                  "媒体信息", "仅音频", "硬件解码", "窗口置顶", "界面风格", "最近播放", "快捷键说明"};
    QCOMPARE(names, expected);
    QVERIFY(!menu->actions().at(1)->isEnabled());
    menu->close();
}

void interaction_tests::shortcuts_help_search_and_navigation()
{
    bool closed = false;
    QTimer::singleShot(80, window_.get(), [&]()
    {
        auto *dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        QVERIFY(dialog);
        const auto cleanup = qScopeGuard([dialog]() { dialog->reject(); });
        auto *search = dialog->findChild<QLineEdit *>("shortcutSearch");
        auto *list = dialog->findChild<QScrollArea *>("shortcutList");
        auto *count = dialog->findChild<QLabel *>("shortcutCount");
        auto *empty = dialog->findChild<QLabel *>("shortcutEmpty");
        QVERIFY(search && list && count && empty);
        QTRY_VERIFY(search->hasFocus());
        QCOMPARE(count->text(), QString("19 项"));
        const int width = search->width();
        QTest::keyClick(search, Qt::Key_PageDown);
        QTRY_VERIFY(list->verticalScrollBar()->value() > 0);
        QTest::keyClick(search, Qt::Key_PageUp);
        QTRY_COMPARE(list->verticalScrollBar()->value(), 0);
        QTest::keyClick(search, Qt::Key_Tab);
        QTRY_VERIFY(list->hasFocus());
        QTest::keyClick(list, Qt::Key_F, Qt::ControlModifier);
        QTRY_VERIFY(search->hasFocus());
        for (const auto &query : {"Space", "ctrl + shift + s", "字幕提前", "F11", "右键菜单"})
        {
            search->setText(query);
            QCOMPARE(count->text(), QString("1 项"));
            QCOMPARE(search->width(), width);
            QVERIFY(list->isVisible());
            QCOMPARE(list->verticalScrollBar()->value(), 0);
        }
        search->setText("T");
        QCOMPARE(count->text(), QString("2 项"));
        search->setText("不存在的功能");
        QVERIFY(empty->isVisible() && !list->isVisible());
        search->clear();
        QTRY_VERIFY(list->isVisible() && !empty->isVisible());
        QCOMPARE(count->text(), QString("19 项"));
        QTest::keyClick(search, Qt::Key_Escape);
        closed = !dialog->isVisible();
    });
    show_shortcuts_help_dialog(window_.get());
    QVERIFY(closed);
}

void interaction_tests::shortcuts_help_stays_within_window()
{
    window_->resize(1000, 650);
    QTimer::singleShot(80, window_.get(), [&]()
    {
        auto *dialog = qobject_cast<QDialog *>(QApplication::activeModalWidget());
        QVERIFY(dialog);
        const auto cleanup = qScopeGuard([dialog]() { dialog->reject(); });
        auto *title = dialog->findChild<QWidget *>("dialogTitleBar");
        auto *search = dialog->findChild<QLineEdit *>("shortcutSearch");
        auto *list = dialog->findChild<QScrollArea *>("shortcutList");
        QVERIFY(title && search && list);
        const auto bounds = [this]() { return QRect(window_->mapToGlobal(QPoint()), window_->size()); };
        QTRY_VERIFY(search->hasFocus());
        const QRect initial = dialog->geometry();
        QCOMPARE(initial.size(), QSize(640, 560));
        QCOMPARE(initial.center(), bounds().center());
        QTest::keyClick(search, Qt::Key_Minus, Qt::ControlModifier);
        QTRY_VERIFY(dialog->width() < initial.width());
        QTest::keyClick(search, Qt::Key_Equal, Qt::ControlModifier);
        QTRY_COMPARE(dialog->geometry(), initial);
        QTest::mouseDClick(title, Qt::LeftButton);
        QTRY_COMPARE(dialog->geometry(), bounds());
        QTRY_COMPARE(list->verticalScrollBar()->maximum(), 0);
        QTest::mouseDClick(title, Qt::LeftButton);
        QTRY_COMPARE(dialog->geometry(), initial);
        dialog->resize(1, 1);
        QTRY_COMPARE(dialog->size(), QSize(400, 280));
        QTRY_VERIFY(list->verticalScrollBar()->maximum() > 0);
        QCOMPARE(list->horizontalScrollBar()->maximum(), 0);
        QTest::keyClick(search, Qt::Key_0, Qt::ControlModifier);
        QTRY_COMPARE(dialog->geometry(), initial);
        window_->resize(window_->minimumSize());
        QTRY_VERIFY(bounds().contains(dialog->geometry()));
        window_->move(window_->pos() + QPoint(100, 60));
        QTRY_VERIFY(bounds().contains(dialog->geometry()));
    });
    show_shortcuts_help_dialog(window_.get());
}

void interaction_tests::media_info_tracks_playback()
{
    auto *info = child("mediaInfoOverlay");
    auto *close = window_->findChild<QPushButton *>("mediaInfoClose");
    QVERIFY(info && close);
    const auto toggle = [this]() { QTest::keyClick(window_.get(), Qt::Key_I, Qt::ControlModifier); };
    toggle();
    QVERIFY(!info->isVisible());
    play();
    QTRY_VERIFY(info->isVisible());
    const auto text = info->accessibleDescription();
    QVERIFY(text.contains("video.mkv"));
    QVERIFY(text.contains("64 × 48 @ 10 fps"));
    QVERIFY(text.contains("视频队列"));
    QVERIFY(!text.contains("音频队列"));
    QTRY_VERIFY(info->accessibleDescription() != text);
    QTest::keyClick(window_.get(), Qt::Key_Space);
    window_->set_playback_rate(1.5);
    window_->set_volume(47);
    QTRY_VERIFY(info->accessibleDescription().contains("47% / 1.5x"));

    window_->resize(window_->minimumSize());
    button("显示播放列表")->click();
    QTRY_VERIFY(info->parentWidget()->rect().contains(info->geometry()));
    QTest::mouseDClick(info, Qt::LeftButton);
    QTest::mouseRelease(info, Qt::LeftButton);
    QTRY_VERIFY(window_->isFullScreen());
    QTRY_VERIFY(info->isVisible() && close->isVisible());
    close->click();
    QVERIFY(!info->isVisible());
    toggle();
    QVERIFY(info->isVisible());
    button("停止")->click();
    QVERIFY(!info->isVisible());
}

void interaction_tests::playback_menu_toggles_match_shortcuts()
{
    QTest::keyClick(window_.get(), Qt::Key_F10, Qt::ShiftModifier);
    auto *menu = qobject_cast<QMenu *>(QApplication::activePopupWidget());
    QVERIFY(menu);
    QMenu *order_menu = nullptr;
    QAction *media_info = nullptr;
    for (QAction *action : menu->actions())
    {
        if (action->text() == "播放顺序")
        {
            order_menu = action->menu();
        }
        if (action->text() == "媒体信息\tCtrl+I")
        {
            media_info = action;
        }
    }
    QVERIFY(order_menu && media_info);
    const QList<QAction *> orders = order_menu->actions().mid(0, 5);
    menu->close();
    QVERIFY(!media_info->isChecked());
    QTest::keyClick(window_.get(), Qt::Key_I, Qt::ControlModifier);
    QVERIFY(media_info->isChecked());
    media_info->trigger();
    QVERIFY(!media_info->isChecked());

    // 每次按键换到下一种播放顺序，最后回到第一种。
    QVERIFY(std::all_of(orders.cbegin(), orders.cend(), [](const QAction *order) { return order->isCheckable(); }));
    for (qsizetype index = 0; index <= orders.size(); ++index)
    {
        QVERIFY2(orders[index % orders.size()]->isChecked(), qPrintable(QString::number(index)));
        QTest::keyClick(window_.get(), Qt::Key_L, Qt::ControlModifier);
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
    QVERIFY(QColor(normal.pixel(slider->width() / 2, 0)) != current_theme().colors.slider_fill);
}

void interaction_tests::seek_drag_commits_once()
{
    play();
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    QVERIFY(slider);
    QSignalSpy pressed(slider, &QSlider::sliderPressed);
    QSignalSpy moved(slider, &QSlider::sliderMoved);
    QSignalSpy released(slider, &QSlider::sliderReleased);
    QTest::mousePress(slider, Qt::LeftButton, Qt::NoModifier, slider->rect().center());
    QCOMPARE(pressed.size(), 1);
    QCOMPARE(slider->sliderPosition(), 30);
    const QPoint target(slider->width() / 4, 8);
    QMouseEvent move(QEvent::MouseMove, target, slider->mapToGlobal(target), Qt::NoButton, Qt::LeftButton, Qt::NoModifier);
    QApplication::sendEvent(slider, &move);
    QVERIFY(released.isEmpty());
    QTest::mouseRelease(slider, Qt::LeftButton, Qt::NoModifier, target);
    QCOMPARE(moved.size(), 2);
    QCOMPARE(released.size(), 1);
    QCOMPARE(slider->value(), 15);
}

void interaction_tests::seek_shows_hovered_time()
{
    auto *slider = window_->findChild<QSlider *>("seekSlider");
    const auto hover = [slider](double ratio)
    {
        const QPointF position(slider->width() * ratio, 8);
        QMouseEvent move(QEvent::MouseMove, position, slider->mapToGlobal(position), Qt::NoButton, Qt::NoButton, Qt::NoModifier);
        QApplication::sendEvent(slider, &move);
        return slider->window()->findChild<QLabel *>("seekTimeTip");
    };
    play();
    const QPointer<QLabel> tip = hover(0.5);
    QVERIFY(tip != nullptr && tip->isVisible());
    QCOMPARE(tip->text(), QString("00:00:30"));
    QVERIFY(tip->geometry().bottom() < slider->mapTo(window_.get(), QPoint()).y());
    // 只显示时间，不改变播放位置。
    QVERIFY(slider->value() < 5);
    hover(1.0);
    QVERIFY(window_->rect().contains(tip->geometry()));
    QEvent leave(QEvent::Leave);
    QApplication::sendEvent(slider, &leave);
    QVERIFY(!tip->isVisible());

    QTest::keyClick(window_.get(), Qt::Key_F);
    QVERIFY(window_->isFullScreen());
    QCOMPARE(slider->window(), window_.get());
    hover_fullscreen_controls();
    QLabel *fullscreen_tip = hover(0.25);
    QVERIFY(fullscreen_tip != nullptr && fullscreen_tip->isVisible());
    QCOMPARE(fullscreen_tip->text(), QString("00:00:15"));
    QVERIFY(QMetaObject::invokeMethod(window_.get(), "on_stop_pressed", Qt::DirectConnection));
    QVERIFY(!fullscreen_tip->isVisible());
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
    for (const auto *name : {"静音", "停止", "播放/暂停", "打开媒体", "显示播放列表"})
    {
        QVERIFY2(button(name) != nullptr, name);
    }
    for (const auto *candidate : window_->findChildren<QAbstractButton *>())
    {
        if (candidate->text().isEmpty())
        {
            QVERIFY2(!candidate->accessibleName().isEmpty(), qPrintable(candidate->objectName() + " " + candidate->toolTip()));
        }
    }

    QPushButton *mute = button("静音");
    mute->click();
    QCOMPARE(mute->accessibleName(), mute->toolTip());
    for (const char *name : {"seekSlider", "volumeMeter", "playlistView"})
    {
        QVERIFY2(!child(name)->accessibleName().isEmpty(), name);
    }
}

void interaction_tests::window_stays_on_top()
{
    QVERIFY(!window_->windowHandle()->flags().testFlag(Qt::WindowStaysOnTopHint));
    const WId id = window_->winId();
    for (const bool on_top : {true, false, true})
    {
        QTest::keyClick(window_.get(), Qt::Key_T);
        QCOMPARE(window_->windowHandle()->flags().testFlag(Qt::WindowStaysOnTopHint), on_top);
    }
    // 进出全屏后仍然置顶，且没有重建窗口。
    enter_fullscreen();
    double_click_video();
    QTRY_VERIFY(!window_->isFullScreen());
    QVERIFY(window_->windowHandle()->flags().testFlag(Qt::WindowStaysOnTopHint));
    QCOMPARE(window_->winId(), id);
}

QTEST_MAIN(interaction_tests)
#include "interaction_tests.moc"
