#include <utility>
#include <QAbstractButton>
#include <QAction>
#include <QActionGroup>
#include <QApplication>
#include <QCloseEvent>
#include <QContextMenuEvent>
#include <QCursor>
#include <QDateTime>
#include <QDir>
#include <QDropEvent>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontMetrics>
#include <QFrame>
#include <QHBoxLayout>
#include <QLabel>
#include <QMenu>
#include <QMimeData>
#include <QMouseEvent>
#include <QPainter>
#include <QPushButton>
#include <QScreen>
#include <QScrollBar>
#include <QSet>
#include <QShortcut>
#include <QSignalBlocker>
#include <QSplitter>
#include <QStandardPaths>
#include <QStyle>
#include <QTimer>
#include <QToolTip>
#include <QTreeWidget>
#include <QVBoxLayout>
#include <QWindow>
#include <QWindowStateChangeEvent>
#include <algorithm>
#include <cmath>
#include <iterator>
#include <limits>
#include "app_settings.h"
#include "audio_placeholder.h"
#include "empty_state.h"
#include "fullscreen_controls.h"
#include "icon_loader.h"
#include "log.h"
#include "main_window.h"
#include "media_files.h"
#include "media_info_overlay.h"
#include "media_open_dialog.h"
#include "message_dialog.h"
#include "playback_history.h"
#include "playback_session.h"
#include "playlist_management_dialog.h"
#include "playlist_name_dialog.h"
#include "seek_slider.h"
#include "shortcuts_help_dialog.h"
#include "style_loader.h"
#include "subtitle_overlay.h"
#include "text_format.h"
#include "system_appearance.h"
#include "theme.h"
#include "video_widget.h"
#include "thumbnail_reader.h"
#include "volumemeter.h"

namespace
{
constexpr auto k_hardware_decode_key = "playback/hardware_decode_enabled";
constexpr int k_resize_border_width = 8;
constexpr int k_resume_prompt_minimum_second = 10;
constexpr int k_resume_prompt_near_end_margin_second = 30;
constexpr int k_progress_save_interval_second = 5;
constexpr int k_progress_save_delay_ms = 400;
constexpr int k_recent_history_menu_limit = 20;
constexpr int k_seek_commit_delay_ms = 180;
constexpr int k_remote_seek_window_ms = 6;
constexpr int k_drag_preview_delay_ms = 35;
constexpr int k_volume_save_delay_ms = 500;
constexpr int k_subtitle_interval_ms = 40;
constexpr int k_loop_interval_ms = 20;
// 间隔过短时跳转来不及完成，画面会停住不动。
constexpr double k_minimum_loop_seconds = 0.5;
// 章节开始后不久再按“上一章”才真正回到前一章。
constexpr double k_chapter_restart_seconds = 3.0;
constexpr int k_subtitle_delay_step_ms = 200;
constexpr int k_max_subtitle_delay_ms = 600000;
constexpr int k_audio_delay_step_ms = 100;
// 再大时声音和画面在文件中相距过远，缓冲容纳不下。
constexpr int k_max_audio_delay_ms = 2000;
constexpr int k_max_volume = 150;
constexpr QSize k_preview_size(208, 117);
constexpr const char *k_audio_track_key = "playback/audio_track";
constexpr const char *k_subtitle_track_key = "playback/subtitle_track";
constexpr const char *k_play_order_key = "playback/order";
constexpr const char *k_deinterlace_key = "playback/deinterlace";
constexpr int k_open_failure_limit = 20;
constexpr double k_seek_step_seconds = 15.0;
constexpr int k_volume_step = 5;
constexpr int k_default_volume = 80;
constexpr int k_low_volume_limit = 50;
constexpr int k_minimum_video_width = 320;
constexpr int k_minimum_playlist_width = 220;
// 图标按 20 像素网格绘制，以此尺寸显示时线条最清晰。
constexpr int k_playlist_icon_size = 20;
constexpr int k_control_icon_size = 22;
constexpr int k_default_playlist_width = 260;
constexpr int k_maximum_playlist_width = 480;
constexpr int k_playlist_item_type_role = Qt::UserRole;
constexpr int k_playlist_id_role = Qt::UserRole + 1;
constexpr int k_playlist_row_role = Qt::UserRole + 2;
constexpr int k_playlist_type = 1;
constexpr int k_playlist_file_type = 2;

// 控制栏位于窗口底部，菜单向上展开才不会盖住旁边的按钮，靠右的菜单不超出窗口。
void popup_above(QMenu *menu, const QWidget *button)
{
    constexpr int gap = 6;
    const QSize size = menu->sizeHint();
    const QWidget *window = button->window();
    const QPoint position = button->mapTo(window, QPoint(0, -size.height() - gap));
    menu->popup(window->mapToGlobal(QPoint(std::min(position.x(), window->width() - size.width() - gap), position.y())));
}

QAction *add_choice(QMenu *menu, QActionGroup *group, const QString &text, bool checked)
{
    QAction *action = menu->addAction(text);
    action->setCheckable(true);
    action->setChecked(checked);
    group->addAction(action);
    return action;
}

// 菜单把 & 当作快捷键标记，来自文件的名称须转义。
QString menu_text(QString name) { return name.replace('&', "&&"); }

track_label load_track_choice(const QSettings &settings, const char *key)
{
    const QStringList saved = settings.value(key).toStringList();
    return {saved.value(0), saved.value(1)};
}

// 没有语言和标题的音轨在其他影片中认不出来，选用后恢复自动选择。
void save_track_choice(const char *key, const track_label &label) { open_settings().setValue(key, QStringList{label.language, label.name}); }

#ifdef Q_OS_WIN
void apply_windows_fallback_background(QWidget *widget, const QColor &color)
{
    widget->setAutoFillBackground(true);
    widget->setAttribute(Qt::WA_NoSystemBackground, false);
    QPalette palette = widget->palette();
    palette.setColor(QPalette::Window, color);
    widget->setPalette(palette);
}
#else
void apply_windows_fallback_background(QWidget *, const QColor &) {}
#endif

// 由样式表绘制背景的容器，内部控件首尾相接。
template <typename layout_type>
layout_type *setup_container(QWidget *widget, const char *name, const QColor &fallback_background)
{
    widget->setObjectName(name);
    widget->setAttribute(Qt::WA_StyledBackground, true);
    apply_windows_fallback_background(widget, fallback_background);
    auto *layout = new layout_type(widget);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    return layout;
}

QPushButton *create_icon_button(QWidget *parent, const char *name, const QIcon &icon, int icon_size, const QString &tool_tip)
{
    auto *button = new QPushButton(icon, QString(), parent);
    button->setObjectName(name);
    button->setCursor(Qt::PointingHandCursor);
    button->setIconSize(QSize(icon_size, icon_size));
    button->setToolTip(tool_tip);
    return button;
}

QHBoxLayout *add_control_group(QHBoxLayout *row, const QString &name, int stretch)
{
    auto *group = new QWidget(row->parentWidget());
    group->setAccessibleName(name);
    auto *layout = new QHBoxLayout(group);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    row->addWidget(group, stretch);
    return layout;
}

bool intersects_available_screen(const QRect &rect)
{
    const QList<QScreen *> screens = QGuiApplication::screens();
    return std::any_of(screens.cbegin(),
                       screens.cend(),
                       [&rect](const QScreen *screen)
                       {
                           const QRect overlap = rect.intersected(screen->availableGeometry());
                           return overlap.width() >= 200 && overlap.height() >= 120;
                       });
}

QRect default_main_window_geometry(const QSize &window_size)
{
    QScreen *screen = QGuiApplication::primaryScreen();
    const QRect available = screen != nullptr ? screen->availableGeometry() : QRect(0, 0, 1920, 1080);
    const QSize bounded_size(std::min(window_size.width(), available.width()), std::min(window_size.height(), available.height()));
    const QPoint top_left(available.center().x() - bounded_size.width() / 2, available.center().y() - bounded_size.height() / 2);
    return QRect(top_left, bounded_size);
}

QString volume_icon_name(int value)
{
    if (value <= 0)
    {
        return "volume-mute.svg";
    }
    return value < k_low_volume_limit ? "volume-down.svg" : "volume-up.svg";
}

QString popup_menu_stylesheet() { return load_stylesheet_resource(":/styles/popup_menu.qss"); }

bool is_playlist_item(const QTreeWidgetItem *item) { return item != nullptr && item->data(0, k_playlist_item_type_role).toInt() == k_playlist_type; }

bool is_playlist_file_item(const QTreeWidgetItem *item)
{
    return item != nullptr && item->data(0, k_playlist_item_type_role).toInt() == k_playlist_file_type;
}

QString playlist_id_for_item(const QTreeWidgetItem *item) { return item->data(0, k_playlist_id_role).toString(); }

int playlist_row_for_item(const QTreeWidgetItem *item) { return item->data(0, k_playlist_row_role).toInt(); }

void update_playlist_item_icon(QTreeWidgetItem *item)
{
    static const QIcon collapsed_icon = load_icon("playlist-folder.svg");
    static const QIcon expanded_icon = load_icon("playlist-folder-open.svg");
    item->setIcon(0, item->isExpanded() ? expanded_icon : collapsed_icon);
}
}    // namespace

struct main_window::pending_open
{
    QString playlist_id;
    QString path;
    bool allow_resume;
    playback_resources resources;
};

main_window::main_window(QWidget *parent, const QString &startup_file) : QMainWindow(parent)
{
    LOG_INFO("main window initializing");
    progress_writer_.setMaxThreadCount(1);
    if (!startup_file.isEmpty())
    {
        prepared_session_ = std::make_unique<playback_session>(normalize_media_path(startup_file).toStdString(),
                                                               open_settings().value(k_hardware_decode_key, false).toBool());
    }
    setWindowFlags(Qt::FramelessWindowHint | Qt::Window);
    setWindowTitle("视频播放器");
    resize(1080, 680);
    setMinimumSize(680, 420);
    setFocusPolicy(Qt::StrongFocus);
    setAttribute(Qt::WA_StyledBackground, true);
    apply_windows_fallback_background(this, QColor("#111111"));
    set_current_theme(open_settings().value("appearance/theme").toString());

    auto *central_widget = new QWidget(this);
    setCentralWidget(central_widget);
    auto *main_layout = setup_container<QVBoxLayout>(central_widget, "rootWidget", QColor("#111111"));
    create_timers();
    create_title_bar();
    main_layout->addWidget(title_bar_);

    create_content_area();
    main_layout->addWidget(content_splitter_, 1);

    create_control_panel();
    main_layout->addWidget(control_panel_);

    create_menus();
    apply_theme();
    install_playback_shortcuts();
    setup_accessibility();
    install_event_filters();

    restore_persistent_state();
    auto *appearance = new system_appearance(this);
    connect(appearance, &system_appearance::changed, this, &main_window::follow_system_theme);
    appearance->start();
    update_volume_icon(volume_meter_->value());
    update_playback_rate_button();
    update_fullscreen_action();
    update_playlist_buttons();
    set_playlist_scrollbar_visible(false);
    update_placeholders();
    QTimer::singleShot(0,
                       this,
                       [this]()
                       {
                           if (isMinimized())
                           {
                               showNormal();
                           }
                           raise();
                           activateWindow();
                       });

    // 否则窗口激活时会自动聚焦最小化按钮。
    setFocus();
    LOG_INFO("main window constructed");
}

void main_window::create_title_bar()
{
    title_bar_ = new QWidget(this);
    auto *title_layout = setup_container<QHBoxLayout>(title_bar_, "titleBar", QColor("#191c21"));

    title_drag_area_ = new QWidget(title_bar_);
    title_drag_area_->setObjectName("titleDragArea");
    title_drag_area_->setCursor(Qt::ArrowCursor);
    auto *title_drag_layout = new QHBoxLayout(title_drag_area_);
    title_drag_layout->setContentsMargins(14, 0, 0, 0);
    title_drag_layout->setSpacing(8);
    title_layout->addWidget(title_drag_area_, 1);

    app_badge_ = new QLabel(this);
    app_badge_->setObjectName("appBadge");
    app_badge_->setAlignment(Qt::AlignCenter);
    app_badge_->setFixedSize(26, 26);
    app_badge_->setAttribute(Qt::WA_TransparentForMouseEvents);
    app_badge_->setPixmap(QIcon(":/icons/app_icon.svg").pixmap(22, 22));
    title_drag_layout->addWidget(app_badge_);

    app_title_ = new QLabel("视频播放器", this);
    app_title_->setObjectName("appTitle");
    app_title_->setAttribute(Qt::WA_TransparentForMouseEvents);
    title_drag_layout->addWidget(app_title_);
    title_drag_layout->addSpacing(10);

    auto *media_title_wrap = new QWidget(title_drag_area_);
    media_title_wrap->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    auto *media_title_layout = new QHBoxLayout(media_title_wrap);
    media_title_layout->setContentsMargins(0, 0, 24, 0);
    title_drag_layout->addWidget(media_title_wrap, 1);

    lbl_media_title_ = new QLabel(this);
    lbl_media_title_->setObjectName("mediaTitle");
    lbl_media_title_->setAlignment(Qt::AlignCenter);
    lbl_media_title_->setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
    lbl_media_title_->setAttribute(Qt::WA_TransparentForMouseEvents);
    media_title_layout->addWidget(lbl_media_title_, 1);

    title_button_box_ = new QWidget(title_bar_);
    title_button_box_->setObjectName("titleButtonBox");
    auto *button_layout = new QHBoxLayout(title_button_box_);
    button_layout->setContentsMargins(0, 0, 0, 0);
    button_layout->setSpacing(0);
    title_layout->addWidget(title_button_box_);

    btn_title_minimize_ = create_icon_button(this, "windowButton", load_icon("title-minimize.svg", &theme_colors::title_icon), 14, "最小化");
    btn_title_maximize_ = create_icon_button(this, "windowButton", QIcon(), 14, "最大化");
    btn_title_close_ = create_icon_button(this, "closeButton", load_icon("title-close.svg", &theme_colors::title_icon), 14, "关闭");
    for (QPushButton *button : {btn_title_minimize_, btn_title_maximize_, btn_title_close_})
    {
        button_layout->addWidget(button);
    }

    // 部分主题为两个按钮设置不同的颜色。
    btn_title_minimize_->setProperty("kind", "minimize");
    btn_title_maximize_->setProperty("kind", "maximize");

    connect(btn_title_minimize_, &QPushButton::clicked, this, &QWidget::showMinimized);
    connect(btn_title_maximize_, &QPushButton::clicked, this, &main_window::toggle_window_maximized);
    connect(btn_title_close_, &QPushButton::clicked, this, &QWidget::close);
}

void main_window::create_content_area()
{
    content_splitter_ = new QSplitter(Qt::Horizontal, this);
    content_splitter_->setObjectName("contentWidget");
    apply_windows_fallback_background(content_splitter_, QColor("#000000"));
    content_splitter_->setChildrenCollapsible(false);
    content_splitter_->setHandleWidth(6);
    create_video_area();
    content_splitter_->addWidget(video_frame_);
    create_playlist_panel();
    content_splitter_->addWidget(playlist_panel_);
    // 窗口变宽时只加宽画面。
    content_splitter_->setStretchFactor(0, 1);
    content_splitter_->setStretchFactor(1, 0);
    connect(content_splitter_, &QSplitter::splitterMoved, this, [this]() { playlist_width_ = playlist_panel_->width(); });
}

void main_window::create_video_area()
{
    video_frame_ = new QFrame(this);
    video_frame_->setMinimumWidth(k_minimum_video_width);
    auto *frame_layout = setup_container<QVBoxLayout>(video_frame_, "videoFrame", QColor("#000000"));

    video_widget_ = new video_widget(video_frame_);
    video_widget_->setObjectName("videoSurface");
    video_widget_->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Expanding);
    frame_layout->addWidget(video_widget_, 1);

    audio_placeholder_ = new audio_placeholder(video_frame_);
    subtitle_overlay_ = new subtitle_overlay(video_frame_);
    media_info_overlay_ = new media_info_overlay(video_frame_);

    empty_state_ = new empty_state(video_frame_);
    connect(empty_state_, &empty_state::open_media_requested, this, &main_window::on_open_media);
}

void main_window::create_playlist_panel()
{
    playlist_panel_ = new QFrame(this);
    playlist_panel_->setMinimumWidth(k_minimum_playlist_width);
    playlist_panel_->setMaximumWidth(k_maximum_playlist_width);
    auto *playlist_layout = setup_container<QVBoxLayout>(playlist_panel_, "playlistPanel", QColor("#191c21"));
    playlist_layout->setContentsMargins(8, 12, 12, 12);
    playlist_layout->setSpacing(8);

    auto *title = new QLabel("播放列表", this);
    title->setObjectName("playlistTitle");
    auto *btn_create = create_icon_button(this, "playlistHeaderButton", load_icon("playlist-add.svg"), k_playlist_icon_size, "新建播放列表");
    auto *btn_manage = create_icon_button(this, "playlistHeaderButton", load_icon("playlist-manage.svg"), k_playlist_icon_size, "管理播放列表");

    btn_manage->setText("管理");
    btn_manage->setAccessibleName(btn_manage->toolTip());
    btn_manage->setIconSize(QSize(18, 18));
    btn_manage->setProperty("manage", true);
    auto *header_group = new QWidget(this);
    header_group->setObjectName("playlistHeaderGroup");
    header_group->setAttribute(Qt::WA_StyledBackground, true);
    auto *header_group_layout = new QHBoxLayout(header_group);
    header_group_layout->setContentsMargins(0, 0, 0, 0);
    header_group_layout->setSpacing(6);
    header_group_layout->addWidget(btn_create);
    header_group_layout->addWidget(btn_manage);

    auto *header_layout = new QHBoxLayout();
    header_layout->setSpacing(0);
    header_layout->addWidget(title, 1);
    header_layout->addWidget(header_group);
    playlist_layout->addLayout(header_layout);

    playlist_view_ = new QTreeWidget(this);
    playlist_view_->setObjectName("playlistView");
    playlist_view_->setHeaderHidden(true);
    playlist_view_->setRootIsDecorated(false);
    playlist_view_->setIndentation(16);
    playlist_view_->setTextElideMode(Qt::ElideMiddle);
    playlist_view_->setIconSize(QSize(k_playlist_icon_size, k_playlist_icon_size));
    playlist_view_->setExpandsOnDoubleClick(false);
    playlist_view_->setEditTriggers(QAbstractItemView::NoEditTriggers);
    playlist_view_->setSelectionMode(QAbstractItemView::ExtendedSelection);
    playlist_view_->setContextMenuPolicy(Qt::CustomContextMenu);
    playlist_layout->addWidget(playlist_view_, 1);
    playlist_panel_->hide();

    connect(btn_create, &QPushButton::clicked, this, &main_window::on_create_playlist);
    connect(btn_manage, &QPushButton::clicked, this, &main_window::open_playlist_management_dialog);
    connect(playlist_view_, &QTreeWidget::customContextMenuRequested, this, &main_window::show_playlist_context_menu);
    connect(playlist_view_, &QTreeWidget::itemDoubleClicked, this, &main_window::on_playlist_item_activated);
    const auto save_collapsed = [this](QTreeWidgetItem *item)
    {
        update_playlist_item_icon(item);
        playlist_store_.set_collapsed(playlist_id_for_item(item), !item->isExpanded());
        save_playlist_state();
    };
    connect(playlist_view_, &QTreeWidget::itemExpanded, this, save_collapsed);
    connect(playlist_view_, &QTreeWidget::itemCollapsed, this, save_collapsed);
}

void main_window::create_control_panel()
{
    control_panel_ = new QWidget(this);
    control_panel_->setFixedHeight(96);
    auto *control_layout = setup_container<QVBoxLayout>(control_panel_, "controlPanel", QColor("#191c21"));
    control_layout->addWidget(create_seek_row());
    control_layout->addWidget(create_control_bar(), 1);
}

QWidget *main_window::create_seek_row()
{
    auto *seek_row = new QWidget(this);
    seek_row->setFixedHeight(28);
    auto *seek_layout = setup_container<QHBoxLayout>(seek_row, "seekRow", QColor("#191c21"));
    seek_layout->setContentsMargins(14, 0, 14, 0);
    seek_layout->setSpacing(8);

    lbl_time_ = new QLabel(this);
    lbl_time_->setObjectName("timeLabel");
    slider_seek_ = new seek_slider(this);
    slider_seek_->setObjectName("seekSlider");
    slider_seek_->setRange(0, 0);
    slider_seek_->setEnabled(false);
    slider_seek_->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    slider_seek_->setFixedHeight(16);
    slider_seek_->setFocusPolicy(Qt::TabFocus);
    lbl_duration_ = new QLabel(this);
    lbl_duration_->setObjectName("durationLabel");
    for (QLabel *label : {lbl_time_, lbl_duration_})
    {
        label->setMinimumWidth(66);
        label->setAlignment(Qt::AlignCenter);
    }
    update_time_label(0.0);
    seek_layout->addWidget(lbl_time_);
    seek_layout->addWidget(slider_seek_, 1);
    seek_layout->addWidget(lbl_duration_);

    connect(slider_seek_, &QSlider::actionTriggered, this,
            [this]
            {
                if (session_ && !slider_seek_->isSliderDown())
                {
                    request_seek(slider_seek_->sliderPosition(), seek_mode::deferred);
                }
            });
    connect(slider_seek_, &QSlider::sliderPressed, this, &main_window::on_slider_pressed);
    connect(slider_seek_, &QSlider::sliderReleased, this, &main_window::on_slider_released);
    connect(slider_seek_, &QSlider::sliderMoved, this, [this](int seconds)
            {
                update_time_label(seconds);
                drag_preview_timer_->stop();
                if (drag_preview_)
                {
                    thumbnails_->cancel_exact();
                    drag_preview_.reset();
                }
                if (slider_seek_->isSliderDown() && can_preview(seconds))
                {
                    drag_preview_timer_->start();
                }
            });
    connect(slider_seek_,
            &seek_slider::time_hovered,
            this,
            [this](int seconds)
            {
                if (thumbnails_ != nullptr && !audio_only_mode_)
                {
                    thumbnails_->request(seconds);
                }
            });
    return seek_row;
}

QWidget *main_window::create_control_bar()
{
    auto *control_bar = new QWidget(this);
    auto *bar_layout = setup_container<QVBoxLayout>(control_bar, "controlBar", QColor("#191c21"));
    bar_layout->setContentsMargins(10, 6, 10, 8);
    auto *row = new QHBoxLayout();
    row->setSpacing(4);
    bar_layout->addLayout(row);

    // 两翼等宽，保持播放键居中。
    auto *left = add_control_group(row, "音量", 1);
    left->setSpacing(4);
    btn_mute_ = create_icon_button(this, "volumeIcon", QIcon(), k_control_icon_size, "静音");
    btn_mute_->setFixedSize(34, 36);
    volume_meter_ = new volume_meter(this);
    volume_meter_->setObjectName("volumeMeter");
    volume_meter_->setRange(0, k_max_volume);
    volume_meter_->setValue(k_default_volume);
    volume_meter_->setFixedHeight(32);
    volume_meter_->setMinimumWidth(70);
    volume_meter_->setMaximumWidth(108);
    volume_meter_->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
    volume_meter_->setCursor(Qt::PointingHandCursor);
    volume_meter_->setOrientation(Qt::Horizontal);
    volume_meter_->setToolTip(QString("音量，用滚轮或上下键可放大到 %1%").arg(k_max_volume));
    volume_meter_->setToolTipDuration(3000);
    auto *percent = new QLabel(this);
    percent->setObjectName("volumePercent");
    percent->setFixedWidth(42);
    percent->setAlignment(Qt::AlignCenter);
    const auto show_volume = [percent](int value)
    {
        percent->setText(QString("%1%").arg(value));
        const bool boosted = value > volume_meter::k_full_volume;
        if (percent->property("boosted").toBool() != boosted)
        {
            percent->setProperty("boosted", boosted);
            percent->style()->unpolish(percent);
            percent->style()->polish(percent);
        }
    };
    connect(volume_meter_, &QProgressBar::valueChanged, percent, show_volume);
    show_volume(volume_meter_->value());
    left->addWidget(btn_mute_);
    left->addWidget(volume_meter_);
    left->addWidget(percent);
    left->addStretch();

    auto *transport = add_control_group(row, "播放控制", 2);
    transport->parentWidget()->setMaximumWidth(396);
    auto *stop = create_icon_button(this, "controlButton", load_icon("stop.svg"), k_control_icon_size, "停止");
    btn_backward_ = create_icon_button(this, "controlButton", load_icon("previous.svg"), k_control_icon_size, "播放上一个");
    auto *seek_back = create_icon_button(this, "controlButton", load_icon("seek-backward-15.svg"), 26, "快退 15 秒");
    btn_play_pause_ = create_icon_button(this, "playButton", QIcon(), 30, QString());
    auto *seek_forward = create_icon_button(this, "controlButton", load_icon("seek-forward-15.svg"), 26, "快进 15 秒");
    btn_forward_ = create_icon_button(this, "controlButton", load_icon("next.svg"), k_control_icon_size, "播放下一个");
    btn_playback_rate_ = create_icon_button(this, "controlButtonWide", load_icon("chevron.svg"), 14, "播放速度");
    btn_playback_rate_->setLayoutDirection(Qt::RightToLeft);
    btn_play_pause_->setFixedSize(48, 48);
    btn_playback_rate_->setFixedSize(58, 38);
    for (auto *button : {stop, btn_backward_, seek_back, seek_forward, btn_forward_})
    {
        button->setFixedSize(38, 38);
    }
    update_play_button();

    // 两端占用相同宽度，停止键的点击区域与其他次级按钮一致。
    const int stop_margin = (btn_playback_rate_->width() - stop->width()) / 2;
    transport->addSpacing(stop_margin);
    transport->addWidget(stop);
    transport->addSpacing(stop_margin);
    transport->addStretch(3);
    transport->addWidget(btn_backward_);
    for (auto *button : {seek_back, btn_play_pause_, seek_forward, btn_forward_})
    {
        transport->addStretch(2);
        transport->addWidget(button);
    }
    transport->addStretch(3);
    transport->addWidget(btn_playback_rate_);

    auto *right = add_control_group(row, "媒体与列表", 1);
    right->setSpacing(6);
    right->addStretch();
    auto *open_media_button = create_icon_button(this, "toolBlockButton", load_icon("open-media.svg"), k_control_icon_size, "打开媒体");
    btn_playlist_ = create_icon_button(this, "toolBlockButton", load_checkable_icon("playlist.svg"), k_control_icon_size, "显示播放列表");
    btn_playlist_->setCheckable(true);
    for (auto *button : {open_media_button, btn_playlist_})
    {
        button->setFixedSize(38, 38);
        right->addWidget(button);
    }

    connect(btn_playback_rate_, &QPushButton::clicked, this, [this]() { popup_above(playback_rate_menu_, btn_playback_rate_); });
    connect(btn_mute_, &QPushButton::clicked, this, &main_window::toggle_mute);
    connect(volume_meter_, &volume_meter::value_changed, this, &main_window::on_volume_changed);
    connect(stop, &QPushButton::clicked, this, &main_window::on_stop_pressed);
    connect(btn_backward_, &QPushButton::clicked, this, &main_window::on_play_previous);
    connect(seek_back, &QPushButton::clicked, this, [this]() { do_seek_relative(-k_seek_step_seconds); });
    connect(btn_play_pause_, &QPushButton::clicked, this, &main_window::on_toggle_pause);
    connect(seek_forward, &QPushButton::clicked, this, [this]() { do_seek_relative(k_seek_step_seconds); });
    connect(btn_forward_, &QPushButton::clicked, this, &main_window::on_play_next);
    connect(open_media_button, &QPushButton::clicked, this, &main_window::on_open_media);
    connect(btn_playlist_, &QPushButton::clicked, this, &main_window::on_toggle_playlist);
    return control_bar;
}

void main_window::create_menus()
{
    for (QMenu **menu : {&playback_rate_menu_, &recent_history_menu_, &playback_menu_})
    {
        *menu = new QMenu(this);
    }

    for (const double rate : {0.5, 0.75, 1.0, 1.25, 1.5, 2.0})
    {
        QAction *action = playback_rate_menu_->addAction(format_playback_rate(rate));
        action->setCheckable(true);
        action->setData(rate);
        connect(action, &QAction::triggered, this, [this, rate]() { set_playback_rate(rate); });
    }

    // 按键由窗口快捷键处理，这里只显示说明，避免重复注册造成冲突。
    playback_menu_->setToolTipsVisible(true);
    fullscreen_action_ = playback_menu_->addAction(QString());
    connect(fullscreen_action_, &QAction::triggered, this, &main_window::on_toggle_fullscreen);
    screenshot_action_ = playback_menu_->addAction("截图\tCtrl+Shift+S");
    connect(playback_menu_, &QMenu::aboutToShow, this, [this]() { screenshot_action_->setEnabled(can_take_screenshot()); });

    playback_menu_->addSeparator();
    auto *order_menu = playback_menu_->addMenu("播放顺序");
    play_order_group_ = new QActionGroup(order_menu);
    for (const play_order order : k_play_orders)
    {
        QAction *action = add_choice(order_menu, play_order_group_, play_order_name(order), order == navigator_.order());
        action->setData(static_cast<int>(order));
        connect(action, &QAction::triggered, this, [this, order]() { set_play_order(order); });
    }
    order_menu->addSeparator();
    loop_action_ = order_menu->addAction(QString());
    connect(loop_action_, &QAction::triggered, this, &main_window::advance_loop_mark);
    set_loop(std::nullopt, std::nullopt);
    chapter_menu_ = playback_menu_->addMenu("章节");
    chapter_group_ = new QActionGroup(this);
    connect(chapter_menu_,
            &QMenu::aboutToShow,
            this,
            [this]()
            {
                if (const int index = current_chapter(); index >= 0)
                {
                    chapter_group_->actions().at(index)->setChecked(true);
                }
            });
    update_chapter_menu();
    audio_menu_ = playback_menu_->addMenu("音轨");
    audio_group_ = new QActionGroup(this);
    update_audio_menu();
    subtitle_menu_ = playback_menu_->addMenu("字幕");
    subtitle_group_ = new QActionGroup(this);
    update_subtitle_menu();
    create_picture_menu();

    playback_menu_->addSeparator();
    media_info_action_ = playback_menu_->addAction("媒体信息\tCtrl+I");
    media_info_action_->setCheckable(true);
    QAction *audio_only_action = playback_menu_->addAction("仅音频");
    audio_only_action->setCheckable(true);
    audio_only_action->setToolTip("隐藏视频画面，仅播放音频");
    hardware_decode_action_ = playback_menu_->addAction("硬件解码");
    hardware_decode_action_->setCheckable(true);
    hardware_decode_action_->setToolTip("开启后新打开的文件优先使用硬件解码，失败时回退软解");
    on_top_action_ = playback_menu_->addAction("窗口置顶\tT");
    on_top_action_->setCheckable(true);
    connect(on_top_action_, &QAction::toggled, this, &main_window::set_always_on_top);
    auto *theme_menu = playback_menu_->addMenu("界面风格");
    theme_group_ = new QActionGroup(theme_menu);
    for (const theme &item : available_themes())
    {
        QAction *action = add_choice(theme_menu, theme_group_, item.name, item.id == current_theme().id);
        action->setData(item.id);
        connect(action, &QAction::triggered, this, [this, id = item.id]() { change_theme(id); });
    }
    playback_menu_->addSeparator();
    connect(playback_menu_->addAction("最近播放\tCtrl+H"), &QAction::triggered, this, &main_window::show_recent_history_menu);
    connect(playback_menu_->addAction("快捷键说明\t?"), &QAction::triggered, this, &main_window::show_shortcuts_help);
    connect(screenshot_action_, &QAction::triggered, this, &main_window::on_save_screenshot);
    connect(media_info_action_, &QAction::toggled, this, &main_window::update_media_info_overlay);
    connect(media_info_overlay_, &media_info_overlay::close_requested, media_info_action_, &QAction::trigger);
    connect(audio_only_action, &QAction::toggled, this, &main_window::on_audio_only_toggled);
    connect(hardware_decode_action_, &QAction::toggled, this, &main_window::on_hardware_decode_toggled);
}

void main_window::create_picture_menu()
{
    picture_menu_ = playback_menu_->addMenu("画面");
    auto *fit_group = new QActionGroup(picture_menu_);
    const std::pair<const char *, picture_fit> fits[] = {{"原始比例", picture_fit::original},
                                                         {"4:3", picture_fit::ratio_4_3},
                                                         {"16:9", picture_fit::ratio_16_9},
                                                         {"2.35:1", picture_fit::ratio_cinema},
                                                         {"裁剪填满", picture_fit::crop},
                                                         {"拉伸填满", picture_fit::stretch}};
    for (const auto &[name, fit] : fits)
    {
        connect(add_choice(picture_menu_, fit_group, name, fit == picture_fit::original),
                &QAction::triggered,
                this,
                [this, fit = fit]() { video_widget_->set_picture_fit(fit); });
    }
    picture_menu_->addSeparator();
    connect(picture_menu_->addAction("上一帧\t,"), &QAction::triggered, this, [this]() { step_frame(false); });
    connect(picture_menu_->addAction("下一帧\t."), &QAction::triggered, this, [this]() { step_frame(true); });
    picture_menu_->addSeparator();
    deinterlace_action_ = picture_menu_->addAction("去隔行");
    deinterlace_action_->setCheckable(true);
    deinterlace_action_->setToolTip("消除电视录像和旧 DVD 在运动处的横纹");
    picture_menu_->setToolTipsVisible(true);
    connect(deinterlace_action_,
            &QAction::toggled,
            this,
            [this](bool checked)
            {
                open_settings().setValue(k_deinterlace_key, checked);
                if (session_ != nullptr)
                {
                    session_->set_deinterlace(checked);
                }
            });
}

void main_window::follow_system_theme(bool dark)
{
    auto settings = open_settings();
    const auto previous = settings.value("appearance/system_dark");
    if (previous.isValid() && previous.toBool() == dark)
    {
        return;
    }
    settings.setValue("appearance/system_dark", dark);
    if (dark == (current_theme().id == "dark"))
    {
        return;
    }
    if (dark)
    {
        change_theme("dark");
        return;
    }
    const QString light = settings.value("appearance/light_theme").toString();
    change_theme(light == "xp" || light == "macos" ? light : QStringLiteral("light"));
}

void main_window::change_theme(const QString &id)
{
    LOG_INFO("changing theme to {}", id.toStdString());
    auto settings = open_settings();
    const QString light = id == "dark" ? current_theme().id : id;
    if (light != "dark")
    {
        settings.setValue("appearance/light_theme", light);
    }
    set_current_theme(id);
    settings.setValue("appearance/theme", current_theme().id);
    for (auto *action : theme_group_->actions())
    {
        if (action->data().toString() == current_theme().id)
        {
            action->setChecked(true);
            break;
        }
    }
    apply_theme();
    refresh_playlist_view();
    update_media_info_overlay();
    update_media_title_text();
}

void main_window::apply_theme()
{
    setStyleSheet(load_stylesheet_resource(":/styles/main_window.qss"));
    empty_state_->apply_theme();
    audio_placeholder_->apply_theme();
    for (QMenu *menu : {playback_rate_menu_, recent_history_menu_, playback_menu_})
    {
        menu->setStyleSheet(popup_menu_stylesheet());
    }
    title_bar_->setFixedHeight(current_theme().title_bar_height);
    arrange_title_bar();
    update_window_frame();
}

void main_window::arrange_title_bar()
{
    const bool left = current_theme().buttons_on_left;
    auto *title_layout = static_cast<QHBoxLayout *>(title_bar_->layout());
    title_layout->setDirection(left ? QBoxLayout::RightToLeft : QBoxLayout::LeftToRight);

    auto *button_layout = static_cast<QHBoxLayout *>(title_button_box_->layout());
    button_layout->removeWidget(btn_title_close_);
    button_layout->insertWidget(left ? 0 : button_layout->count(), btn_title_close_);
    button_layout->setContentsMargins(left ? 6 : 0, 0, 0, 0);
    const QSize icon_size(current_theme().title_icon_size, current_theme().title_icon_size);
    for (QPushButton *button : {btn_title_minimize_, btn_title_maximize_, btn_title_close_})
    {
        button->setIconSize(icon_size);
    }

    app_badge_->setVisible(!left);
    app_title_->setVisible(!left);
    // 按钮在左侧时，右侧留出相同的宽度，使标题相对整个窗口居中。
    title_button_box_->ensurePolished();
    title_drag_area_->layout()->setContentsMargins(left ? 0 : 14, 0, left ? title_button_box_->sizeHint().width() - 14 : 0, 0);
}

void main_window::update_window_frame()
{
    const int frame = (isMaximized() || isFullScreen()) ? 0 : current_theme().frame_width;
    centralWidget()->layout()->setContentsMargins(frame, 0, frame, frame);
}

void main_window::create_timers()
{
    const auto create_timer = [this](int interval, bool single_shot, auto handler)
    {
        auto *timer = new QTimer(this);
        timer->setInterval(interval);
        timer->setSingleShot(single_shot);
        connect(timer, &QTimer::timeout, this, handler);
        return timer;
    };
    ui_timer_ = create_timer(200, false, &main_window::on_update_ui);
    status_timer_ = create_timer(0, true, &main_window::status_changed);
    subtitle_timer_ = create_timer(k_subtitle_interval_ms, false, &main_window::update_subtitle);
    loop_timer_ = create_timer(k_loop_interval_ms, false, &main_window::check_loop);
    title_scroll_timer_ = create_timer(320, false, &main_window::on_title_scroll_tick);
    drag_preview_timer_ = create_timer(k_drag_preview_delay_ms, true, [this]()
    {
        const int target = slider_seek_->sliderPosition();
        if (slider_seek_->isSliderDown() && can_preview(target))
        {
            drag_preview_ = drag_preview{target, std::make_shared<seek_preview>()};
            thumbnails_->request_exact(target, drag_preview_->frames);
        }
    });
    seek_commit_timer_ = create_timer(k_seek_commit_delay_ms,
                                      true,
                                      [this]()
                                      {
                                          if (pending_seek_target_)
                                          {
                                              execute_seek(seek_mode::deferred);
                                          }
                                      });
    progress_save_timer_ = create_timer(k_progress_save_delay_ms, true, [this]() { update_playback_progress(nullptr, true); });
    volume_save_timer_ = create_timer(k_volume_save_delay_ms, true, [this]() { open_settings().setValue("audio/volume", volume_meter_->value()); });
    playlist_scrollbar_hide_timer_ = create_timer(1200,
                                                  true,
                                                  [this]()
                                                  {
                                                      if (!is_cursor_in_playlist_panel())
                                                      {
                                                          set_playlist_scrollbar_visible(false);
                                                      }
                                                  });
}

void main_window::update_playback_timers()
{
    const bool track_progress = session_ && !slider_seek_->isSliderDown();
    const auto enable = [](QTimer *timer, bool active)
    {
        if (timer->isActive() != active)
        {
            active ? timer->start() : timer->stop();
        }
    };
    enable(ui_timer_, track_progress && (!paused_ || !media_info_overlay_->isHidden()));
    enable(loop_timer_, track_progress && !paused_ && is_looping());
    enable(subtitle_timer_, session_ && subtitle_index_ >= 0 && subtitles_visible_ && !audio_only_mode_);
}

void main_window::install_event_filters()
{
    setMouseTracking(true);
    setAcceptDrops(true);
    installEventFilter(this);
    for (auto *widget : findChildren<QWidget *>())
    {
        widget->setMouseTracking(true);
        widget->installEventFilter(this);
    }
}

main_window::~main_window()
{
    LOG_INFO("main window destroying");
    save_and_stop();
}

Qt::Edges main_window::hit_test_resize_edges(const QPoint &global_pos) const
{
    if (isMaximized() || isFullScreen())
    {
        return {};
    }

    const QRect frame = frameGeometry();
    Qt::Edges edges;

    if (global_pos.x() >= frame.left() && global_pos.x() <= frame.left() + k_resize_border_width)
    {
        edges |= Qt::LeftEdge;
    }
    else if (global_pos.x() <= frame.right() && global_pos.x() >= frame.right() - k_resize_border_width)
    {
        edges |= Qt::RightEdge;
    }

    if (global_pos.y() >= frame.top() && global_pos.y() <= frame.top() + k_resize_border_width)
    {
        edges |= Qt::TopEdge;
    }
    else if (global_pos.y() <= frame.bottom() && global_pos.y() >= frame.bottom() - k_resize_border_width)
    {
        edges |= Qt::BottomEdge;
    }

    return edges;
}

Qt::CursorShape main_window::cursor_shape_for_edges(Qt::Edges edges)
{
    if (edges == (Qt::TopEdge | Qt::LeftEdge) || edges == (Qt::BottomEdge | Qt::RightEdge))
    {
        return Qt::SizeFDiagCursor;
    }
    if (edges == (Qt::TopEdge | Qt::RightEdge) || edges == (Qt::BottomEdge | Qt::LeftEdge))
    {
        return Qt::SizeBDiagCursor;
    }
    if (edges == Qt::LeftEdge || edges == Qt::RightEdge)
    {
        return Qt::SizeHorCursor;
    }
    if (edges == Qt::TopEdge || edges == Qt::BottomEdge)
    {
        return Qt::SizeVerCursor;
    }
    return Qt::ArrowCursor;
}

void main_window::set_resize_cursor(QWidget *widget, Qt::CursorShape shape)
{
    // 移动事件会逐级传给父控件，只改最内层的一个。
    if (resize_cursor_widget_ == nullptr || (resize_cursor_widget_ != widget && !widget->isAncestorOf(resize_cursor_widget_)))
    {
        clear_resize_cursor();
        resize_cursor_widget_ = widget;
        if (widget->testAttribute(Qt::WA_SetCursor))
        {
            resize_cursor_backup_ = widget->cursor();
        }
    }
    if (resize_cursor_widget_->cursor().shape() != shape)
    {
        resize_cursor_widget_->setCursor(shape);
    }
}

void main_window::clear_resize_cursor()
{
    if (resize_cursor_widget_ != nullptr)
    {
        resize_cursor_backup_ ? resize_cursor_widget_->setCursor(*resize_cursor_backup_) : resize_cursor_widget_->unsetCursor();
    }
    resize_cursor_widget_ = nullptr;
    resize_cursor_backup_.reset();
}

bool main_window::handle_window_resize(QObject *watched, QEvent *event)
{
    auto *widget = qobject_cast<QWidget *>(watched);
    if (widget == nullptr)
    {
        return false;
    }

    if (event->type() != QEvent::MouseButtonPress && event->type() != QEvent::MouseMove && event->type() != QEvent::Leave)
    {
        return false;
    }

    if (isMaximized() || isFullScreen())
    {
        clear_resize_cursor();
        return false;
    }

    if (event->type() == QEvent::MouseButtonPress)
    {
        auto *mouse_event = static_cast<QMouseEvent *>(event);
        if (mouse_event->button() == Qt::LeftButton)
        {
            const Qt::Edges edges = hit_test_resize_edges(mouse_event->globalPosition().toPoint());
            if (edges != Qt::Edges{} && windowHandle() != nullptr && windowHandle()->startSystemResize(edges))
            {
                return true;
            }
        }
        return false;
    }

    if (event->type() == QEvent::MouseMove)
    {
        auto *mouse_event = static_cast<QMouseEvent *>(event);
        if (mouse_event->buttons() == Qt::NoButton)
        {
            const Qt::Edges edges = hit_test_resize_edges(mouse_event->globalPosition().toPoint());
            if (edges == Qt::Edges{})
            {
                clear_resize_cursor();
            }
            else
            {
                set_resize_cursor(widget, cursor_shape_for_edges(edges));
            }
        }
        return false;
    }

    if (event->type() == QEvent::Leave && widget == resize_cursor_widget_)
    {
        clear_resize_cursor();
    }

    return false;
}

void main_window::changeEvent(QEvent *event)
{
    QMainWindow::changeEvent(event);
    if (event->type() != QEvent::WindowStateChange)
    {
        return;
    }
    const auto previous = static_cast<QWindowStateChangeEvent *>(event)->oldState();
    if (previous.testFlag(Qt::WindowFullScreen) != isFullScreen())
    {
        if (isFullScreen())
        {
            fullscreen_restore_maximized_ = previous.testFlag(Qt::WindowMaximized);
        }
        update_fullscreen_layout(isFullScreen());
    }
}

void main_window::closeEvent(QCloseEvent *event)
{
    // 系统关闭请求（如 Alt+F4）先退出全屏，桌面控制的退出请求仍关闭播放器。
    if (isFullScreen() && event->spontaneous())
    {
        event->ignore();
        exit_video_fullscreen();
        return;
    }
    LOG_INFO("main window close event triggered");
    save_and_stop();
    QMainWindow::closeEvent(event);
    if (event->isAccepted())
    {
        LOG_INFO("main window close accepted, quitting application");
        QCoreApplication::quit();
    }
}

void main_window::paintEvent(QPaintEvent *event)
{
#ifdef Q_OS_WIN
    QPainter painter(this);
    painter.fillRect(rect(), QColor("#05080c"));
#endif
    QMainWindow::paintEvent(event);
}

bool main_window::eventFilter(QObject *watched, QEvent *event)
{
    if (event->type() == QEvent::Resize && watched == video_frame_)
    {
        empty_state_->setGeometry(video_frame_->rect());
        audio_placeholder_->setGeometry(video_frame_->rect());
        media_info_overlay_->place(video_frame_->rect());
        update_subtitle();
    }
    else if (event->type() == QEvent::Resize && watched == content_splitter_ && !isFullScreen())
    {
        apply_playlist_width();
    }

    if (handle_focused_button_key(watched, event) || handle_file_drop(watched, event) || handle_window_resize(watched, event))
    {
        return true;
    }
    if (handle_control_tool_tip(watched, event))
    {
        return true;
    }
    if (is_playlist_region_object(watched))
    {
        update_playlist_scrollbar(event);
    }

    if (event->type() == QEvent::ContextMenu)
    {
        const auto *request = static_cast<QContextMenuEvent *>(event);
        const bool keyboard = request->reason() == QContextMenuEvent::Keyboard;
        if (watched == video_frame_ || watched == control_panel_ || (keyboard && watched == this))
        {
            playback_menu_->popup(keyboard ? video_frame_->mapToGlobal(video_frame_->rect().center()) : request->globalPos());
            return true;
        }
    }
    if ((watched == video_widget_ || watched == media_info_overlay_) && event->type() == QEvent::MouseButtonDblClick &&
        static_cast<QMouseEvent *>(event)->button() == Qt::LeftButton && fullscreen_action_->isEnabled())
    {
        // 等双击事件处理完再切换窗口状态。
        QMetaObject::invokeMethod(this, &main_window::on_toggle_fullscreen, Qt::QueuedConnection);
        return true;
    }
    if ((watched == title_drag_area_ || watched == title_bar_) && handle_title_bar_event(event))
    {
        return true;
    }
    return QMainWindow::eventFilter(watched, event);
}

bool main_window::handle_control_tool_tip(QObject *watched, const QEvent *event)
{
    auto *button = qobject_cast<QAbstractButton *>(watched);
    if (button && event->type() == QEvent::ToolTipChange && button->text().isEmpty())
    {
        button->setAccessibleName(button->toolTip());
    }
    if (fullscreen_controls_ && (watched == volume_meter_ || (button && control_panel_->isAncestorOf(button))))
    {
        // 按钮进入时立即提示，音量条停留后再提示，拖动时不遮挡画面。
        const bool show = button ? event->type() == QEvent::Enter : event->type() == QEvent::ToolTip;
        if (show && QApplication::mouseButtons() == Qt::NoButton)
        {
            fullscreen_controls_->show_control_tip(static_cast<QWidget *>(watched));
        }
        else if (event->type() == QEvent::Leave || event->type() == QEvent::MouseButtonPress || event->type() == QEvent::Wheel)
        {
            fullscreen_controls_->hide_control_tip();
        }
        return event->type() == QEvent::ToolTip;
    }
    if (button && event->type() == QEvent::Enter && !button->toolTip().isEmpty())
    {
        QToolTip::showText(button->mapToGlobal(QPoint(button->width() / 2, button->height())), button->toolTip(), button);
    }
    else if (button && event->type() == QEvent::Leave)
    {
        QToolTip::hideText();
    }
    return false;
}

bool main_window::handle_title_bar_event(QEvent *event)
{
    if (event->type() == QEvent::MouseButtonRelease)
    {
        dragging_title_bar_ = false;
        return true;
    }
    if (event->type() != QEvent::MouseButtonDblClick && event->type() != QEvent::MouseButtonPress && event->type() != QEvent::MouseMove)
    {
        return false;
    }

    const auto *mouse_event = static_cast<QMouseEvent *>(event);
    const QPoint global_pos = mouse_event->globalPosition().toPoint();
    if (event->type() == QEvent::MouseMove)
    {
        if (!dragging_title_bar_ || !(mouse_event->buttons() & Qt::LeftButton))
        {
            return false;
        }
        if (!isMaximized())
        {
            move(drag_start_window_pos_ + (global_pos - drag_start_global_pos_));
            return true;
        }

        showNormal();
        update_title_maximize_button();
        drag_start_global_pos_ = global_pos;
        drag_start_window_pos_ = QPoint(global_pos.x() - drag_press_window_x_, global_pos.y() - (title_bar_->height() / 2));
        move(drag_start_window_pos_);
        if (windowHandle() != nullptr)
        {
            windowHandle()->startSystemMove();
            dragging_title_bar_ = false;
        }
        return true;
    }

    if (mouse_event->button() != Qt::LeftButton)
    {
        return false;
    }
    if (event->type() == QEvent::MouseButtonDblClick)
    {
        toggle_window_maximized();
        return true;
    }
    drag_start_global_pos_ = global_pos;
    drag_start_window_pos_ = pos();
    drag_press_window_x_ = global_pos.x() - frameGeometry().x();
    dragging_title_bar_ = isMaximized() || windowHandle() == nullptr || !windowHandle()->startSystemMove();
    return true;
}

void main_window::resizeEvent(QResizeEvent *event)
{
    QMainWindow::resizeEvent(event);
    update_media_title_text();
}

void main_window::toggle_window_maximized()
{
    if (isFullScreen())
    {
        return;
    }

    if (isMaximized())
    {
        showNormal();
    }
    else
    {
        showMaximized();
    }
    update_title_maximize_button();
}

void main_window::update_title_maximize_button()
{
    btn_title_maximize_->setIcon(load_icon(isMaximized() ? "title-restore.svg" : "title-maximize.svg", &theme_colors::title_icon));
    btn_title_maximize_->setToolTip(isMaximized() ? "还原" : "最大化");
    update_window_frame();
}

void main_window::install_playback_shortcuts()
{
    const auto install_shortcut = [this](const QKeySequence &sequence, auto handler)
    {
        auto *shortcut = new QShortcut(sequence, this);
        shortcut->setContext(Qt::WidgetWithChildrenShortcut);
        connect(shortcut, &QShortcut::activated, this, handler);
    };

    install_shortcut(QKeySequence::Open, &main_window::on_open_media);
    install_shortcut(Qt::Key_F, &main_window::on_toggle_fullscreen);
    install_shortcut(Qt::Key_F11, &main_window::on_toggle_fullscreen);
    install_shortcut(Qt::SHIFT | Qt::Key_F10,
                     [this]()
                     {
                         if (playlist_view_->hasFocus())
                         {
                             if (auto *item = playlist_view_->currentItem())
                             {
                                 show_playlist_context_menu(playlist_view_->visualItemRect(item).center());
                             }
                             return;
                         }
                         playback_menu_->popup(video_frame_->mapToGlobal(video_frame_->rect().center()));
                     });
    install_shortcut(Qt::Key_Escape,
                     [this]()
                     {
                         if (isFullScreen())
                         {
                             on_toggle_fullscreen();
                         }
                     });
    install_shortcut(Qt::Key_Space, &main_window::on_toggle_pause);
    install_shortcut(Qt::Key_Left, [this]() { do_seek_relative(-k_seek_step_seconds); });
    install_shortcut(Qt::Key_Right, [this]() { do_seek_relative(k_seek_step_seconds); });
    install_shortcut(Qt::Key_Up, [this]() { volume_meter_->change_value(volume_meter_->value() + k_volume_step); });
    install_shortcut(Qt::Key_Down, [this]() { volume_meter_->change_value(volume_meter_->value() - k_volume_step); });
    // 键盘上的媒体键，Linux 桌面通常先行截获并改由 MPRIS 转来。
    install_shortcut(Qt::Key_MediaTogglePlayPause, &main_window::on_toggle_pause);
    install_shortcut(Qt::Key_MediaPlay, &main_window::on_toggle_pause);
    install_shortcut(Qt::Key_MediaPause, [this]() { execute(player_command::pause); });
    install_shortcut(Qt::Key_MediaStop, &main_window::on_stop_pressed);
    install_shortcut(Qt::Key_MediaNext, &main_window::on_play_next);
    install_shortcut(Qt::Key_MediaPrevious, &main_window::on_play_previous);
    install_shortcut(Qt::CTRL | Qt::Key_H, &main_window::show_recent_history_menu);
    install_shortcut(Qt::CTRL | Qt::SHIFT | Qt::Key_S,
                     [this]()
                     {
                         if (can_take_screenshot())
                         {
                             on_save_screenshot();
                             return;
                         }
                         show_hint("当前没有可截图的视频画面");
                     });
    install_shortcut(Qt::CTRL | Qt::Key_L,
                     [this]()
                     {
                         const auto next = (static_cast<size_t>(navigator_.order()) + 1) % std::size(k_play_orders);
                         set_play_order(k_play_orders[next]);
                         show_hint("播放顺序：" + play_order_name(navigator_.order()));
                     });
    install_shortcut(Qt::Key_Comma, [this]() { step_frame(false); });
    install_shortcut(Qt::Key_Period, [this]() { step_frame(true); });
    install_shortcut(Qt::Key_L, &main_window::advance_loop_mark);
    install_shortcut(Qt::Key_T,
                     [this]()
                     {
                         on_top_action_->toggle();
                         show_hint(on_top_action_->isChecked() ? "窗口已置顶" : "已取消窗口置顶");
                     });
    install_shortcut(Qt::CTRL | Qt::Key_BracketLeft, [this]() { shift_audio(-k_audio_delay_step_ms); });
    install_shortcut(Qt::CTRL | Qt::Key_BracketRight, [this]() { shift_audio(k_audio_delay_step_ms); });
    install_shortcut(Qt::Key_PageUp, [this]() { go_to_adjacent_chapter(false); });
    install_shortcut(Qt::Key_PageDown, [this]() { go_to_adjacent_chapter(true); });
    install_shortcut(Qt::CTRL | Qt::Key_I, [this]() { media_info_action_->toggle(); });
    install_shortcut(Qt::CTRL | Qt::Key_T, &main_window::toggle_subtitles);
    install_shortcut(Qt::Key_BracketLeft, [this]() { shift_subtitle(-k_subtitle_delay_step_ms); });
    install_shortcut(Qt::Key_BracketRight, [this]() { shift_subtitle(k_subtitle_delay_step_ms); });
    install_shortcut(QKeySequence(QStringLiteral("?")), &main_window::show_shortcuts_help);
}

void main_window::update_fullscreen_action()
{
    const bool fullscreen = isFullScreen();
    QString tool_tip = fullscreen ? "退出全屏" : "全屏";
    bool enabled = true;
    if (!fullscreen && audio_only_mode_)
    {
        enabled = false;
        tool_tip = "仅音频模式下不可全屏";
    }
    else if (!fullscreen && !has_video())
    {
        enabled = false;
        tool_tip = "当前媒体没有视频画面";
    }
    fullscreen_action_->setText(fullscreen ? "退出全屏\tF11" : "全屏\tF11");
    fullscreen_action_->setEnabled(enabled);
    fullscreen_action_->setToolTip(tool_tip);
    status_timer_->start();
}

bool main_window::has_video() const { return session_ != nullptr && session_->has_video(); }

bool main_window::can_take_screenshot() const { return !audio_only_mode_ && video_widget_->has_frame(); }

void main_window::update_placeholders()
{
    empty_state_->setVisible(session_ == nullptr);
    audio_placeholder_->setVisible(session_ != nullptr && (audio_only_mode_ || !has_video()));
    audio_placeholder_->set_hint(has_video() ? "仅音频模式，画面已隐藏" : "音频文件");
}

void main_window::setup_accessibility()
{
    video_frame_->setAccessibleDescription("右键或 Shift+F10 打开播放菜单");
    slider_seek_->setAccessibleName("播放进度");
    lbl_time_->setAccessibleDescription("已播放时间");
    lbl_duration_->setAccessibleDescription("总时长");
    volume_meter_->setAccessibleName("音量");
    playlist_view_->setAccessibleName("播放列表");
    for (auto *button : findChildren<QAbstractButton *>())
    {
        // 点击不夺取焦点，焦点框只在键盘操作时出现。
        button->setFocusPolicy(Qt::TabFocus);
        button->setToolTipDuration(3000);
        if (button->text().isEmpty())
        {
            button->setAccessibleName(button->toolTip());
        }
    }
}

bool main_window::handle_focused_button_key(QObject *watched, QEvent *event)
{
    auto *button = qobject_cast<QAbstractButton *>(watched);
    if (button == nullptr || !button->hasFocus() || (event->type() != QEvent::ShortcutOverride && event->type() != QEvent::KeyPress))
    {
        return false;
    }

    const int key = static_cast<QKeyEvent *>(event)->key();
    if (event->type() == QEvent::ShortcutOverride && key == Qt::Key_Space)
    {
        // 空格应触发当前按钮，而不是播放快捷键。
        event->accept();
        return true;
    }
    if (event->type() == QEvent::KeyPress && (key == Qt::Key_Return || key == Qt::Key_Enter))
    {
        button->click();
        return true;
    }
    return false;
}

void main_window::set_playlist_scrollbar_visible(bool visible)
{
    playlist_scrollbar_visible_ = visible;
    QScrollBar *scrollbar = playlist_view_->verticalScrollBar();
    scrollbar->setVisible(visible && playlist_panel_->isVisible() && scrollbar->maximum() > 0);
}

void main_window::update_playlist_scrollbar(const QEvent *event)
{
    if (event->type() == QEvent::Enter || event->type() == QEvent::MouseMove)
    {
        playlist_scrollbar_hide_timer_->stop();
        set_playlist_scrollbar_visible(true);
    }
    else if (event->type() == QEvent::Leave && playlist_panel_->isVisible() && !is_cursor_in_playlist_panel())
    {
        playlist_scrollbar_hide_timer_->start();
    }
}

bool main_window::is_cursor_in_playlist_panel() const
{
    return playlist_panel_->isVisible() && playlist_panel_->rect().contains(playlist_panel_->mapFromGlobal(QCursor::pos()));
}

bool main_window::is_playlist_region_object(const QObject *watched) const
{
    const auto *widget = qobject_cast<const QWidget *>(watched);
    return widget != nullptr && (widget == playlist_panel_ || playlist_panel_->isAncestorOf(widget));
}

void main_window::update_playback_rate_button()
{
    const QString text = format_playback_rate(playback_rate_);
    btn_playback_rate_->setText(text);
    btn_playback_rate_->setToolTip(QString("播放速度：%1").arg(text));
    btn_playback_rate_->setAccessibleName(btn_playback_rate_->toolTip());
    for (QAction *action : playback_rate_menu_->actions())
    {
        action->setChecked(std::abs(action->data().toDouble() - playback_rate_) < 0.0001);
    }
}

void main_window::show_recent_history_menu()
{
    progress_writer_.waitForDone();
    recent_history_menu_->clear();
    const QList<playback_history_item> items = load_playback_history(k_recent_history_menu_limit);
    for (const playback_history_item &item : items)
    {
        const QString position = item.position > 0 ? "  ·  " + format_time(item.position) : QString();
        QAction *action = recent_history_menu_->addAction(item.title + position);
        action->setToolTip(QDir::toNativeSeparators(item.path));
        connect(action, &QAction::triggered, this, [this, item]() { play_history_item(item); });
    }
    if (items.isEmpty())
    {
        recent_history_menu_->addAction("暂无播放历史")->setEnabled(false);
    }
    else
    {
        recent_history_menu_->addSeparator();
        connect(recent_history_menu_->addAction("清空播放历史"), &QAction::triggered, this,
                [this]()
                {
                    progress_writer_.waitForDone();
                    clear_playback_history();
                });
    }

    const int x = std::max(0, (width() - recent_history_menu_->sizeHint().width()) / 2);
    recent_history_menu_->popup(mapToGlobal(QPoint(x, title_bar_->height() + 8)));
}

void main_window::play_history_item(const playback_history_item &item)
{
    auto [playlist_id, row] = find_in_playlists(item.path, item.playlist_id);
    if (row < 0)
    {
        open_files_into_playlist(active_playlist_id(), {item.path}, true);
        return;
    }
    play_playlist_item(playlist_id, row);
}

std::pair<QString, int> main_window::find_in_playlists(const QString &path, const QString &preferred_playlist_id) const
{
    if (const int row = playlist_store_.index_of_path(preferred_playlist_id, path); row >= 0)
    {
        return {preferred_playlist_id, row};
    }
    for (const playlist_entry &entry : playlist_store_.playlists())
    {
        if (const int row = playlist_store_.index_of_path(entry.id, path); row >= 0)
        {
            return {entry.id, row};
        }
    }
    return {QString(), -1};
}

void main_window::update_media_info_overlay()
{
    const bool visible = media_info_action_->isChecked() && has_video() && !audio_only_mode_;
    if (visible)
    {
        media_info_overlay_->set_media(*session_, current_media_path_);
        media_info_overlay_->refresh(*session_, position(), playback_rate_, volume_meter_->value());
    }
    media_info_overlay_->setVisible(visible);
    update_playback_timers();
    media_info_overlay_->place(video_frame_->rect());
}

bool main_window::has_moving_picture() const { return has_video() && !session_->media().is_attached_picture(session_->media().video_index()); }

void main_window::update_audio_menu()
{
    audio_delay_ms_ = 0;
    audio_menu_->clear();
    const QList<audio_track> tracks = session_ != nullptr ? session_->audio_tracks() : QList<audio_track>();
    for (const audio_track &track : tracks)
    {
        QAction *action = add_choice(audio_menu_, audio_group_, menu_text(track.description), track.stream_index == session_->media().audio_index());
        // 再次点选当前音轨不会触发 toggled，避免多余的跳转。
        connect(action,
                &QAction::toggled,
                this,
                [this, track](bool checked)
                {
                    if (checked)
                    {
                        save_track_choice(k_audio_track_key, track.label);
                        select_audio_track(track.stream_index);
                    }
                });
    }
    const bool can_shift = !tracks.isEmpty() && has_moving_picture();
    if (can_shift)
    {
        audio_menu_->addSeparator();
        connect(audio_menu_->addAction("声音提前 0.1 秒\tCtrl+["), &QAction::triggered, this, [this]() { shift_audio(-k_audio_delay_step_ms); });
        connect(audio_menu_->addAction("声音推后 0.1 秒\tCtrl+]"), &QAction::triggered, this, [this]() { shift_audio(k_audio_delay_step_ms); });
        audio_delay_reset_ = audio_menu_->addAction("恢复声音时间");
        audio_delay_reset_->setEnabled(false);
        connect(audio_delay_reset_, &QAction::triggered, this, [this]() { shift_audio(-audio_delay_ms_); });
    }
    audio_menu_->setEnabled(can_shift || tracks.size() > 1);
}

void main_window::shift_audio(int milliseconds)
{
    if (!has_moving_picture() || session_->audio_tracks().isEmpty())
    {
        show_hint("当前没有可与画面对齐的声音");
        return;
    }
    const int delay = std::clamp(audio_delay_ms_ + milliseconds, -k_max_audio_delay_ms, k_max_audio_delay_ms);
    show_delay_hint("声音", delay);
    if (delay == audio_delay_ms_)
    {
        return;
    }
    audio_delay_ms_ = delay;
    audio_delay_reset_->setEnabled(delay != 0);
    session_->set_audio_delay(delay / 1000.0);
    // 连续按键合并为一次跳转，跳转后按新的时间重新读取声音。
    request_seek(position(), seek_mode::deferred);
}

void main_window::show_delay_hint(const QString &name, int milliseconds)
{
    const QString seconds = QString::number(std::abs(milliseconds) / 1000.0, 'f', 1);
    show_hint(milliseconds == 0 ? name + "时间已恢复" : QString("%1%2 %3 秒").arg(name, milliseconds < 0 ? "提前" : "推后", seconds));
}

void main_window::select_audio_track(int stream_index)
{
    LOG_INFO("audio track selected {}", stream_index);
    session_->select_audio(stream_index);
    // 跳转到当前位置，丢弃已缓冲的旧音轨。
    request_seek(position());
}

void main_window::choose_subtitle(const QSettings &settings)
{
    subtitle_index_ = -1;
    subtitle_delay_ms_ = 0;
    if (session_ == nullptr || session_->subtitles().empty())
    {
        return;
    }

    const auto &tracks = session_->subtitles();
    const auto index_of = [&tracks](auto condition)
    {
        const auto found = std::find_if(tracks.cbegin(), tracks.cend(), condition);
        return found != tracks.cend() ? static_cast<int>(found - tracks.cbegin()) : -1;
    };
    QList<track_label> labels;
    for (const auto &track : tracks)
    {
        labels.append(track->label());
    }
    // 依次为：与影片完全同名的文件、上次选用的语言、其他字幕文件、影片标记为默认的一条。
    for (const int index : {index_of([](const auto &track) { return track->stream_index() < 0 && track->label().language.isEmpty(); }),
                            find_track(labels, load_track_choice(settings, k_subtitle_track_key)),
                            index_of([](const auto &track) { return track->stream_index() < 0; }),
                            index_of([](const auto &track) { return track->is_default(); }),
                            0})
    {
        if (index >= 0)
        {
            subtitle_index_ = index;
            return;
        }
    }
}

void main_window::update_subtitle_menu()
{
    subtitle_menu_->clear();
    subtitle_menu_->setEnabled(has_video());
    if (!has_video())
    {
        return;
    }

    const auto &tracks = session_->subtitles();
    if (!tracks.empty())
    {
        connect(add_choice(subtitle_menu_, subtitle_group_, "不显示\tCtrl+T", !subtitles_visible_),
                &QAction::triggered,
                this,
                [this]() { set_subtitles_visible(false); });
        subtitle_menu_->addSeparator();
    }
    int number = 0;
    for (int index = 0; index < static_cast<int>(tracks.size()); ++index)
    {
        const subtitle_track &track = *tracks[static_cast<size_t>(index)];
        QString name = "字幕文件 " + track.label().name;
        if (track.stream_index() >= 0)
        {
            ++number;
            name = track.label().name.isEmpty() ? QString("字幕 %1").arg(number) : track.label().name;
        }
        connect(add_choice(subtitle_menu_, subtitle_group_, menu_text(name), subtitles_visible_ && index == subtitle_index_),
                &QAction::triggered,
                this,
                [this, index]()
                {
                    subtitle_index_ = index;
                    save_track_choice(k_subtitle_track_key, session_->subtitles()[static_cast<size_t>(index)]->label());
                    set_subtitles_visible(true);
                });
    }

    if (!tracks.empty())
    {
        subtitle_menu_->addSeparator();
    }
    // 载入后会重建菜单，须等本次点击处理完。
    connect(subtitle_menu_->addAction("载入字幕文件…"), &QAction::triggered, this, &main_window::on_load_subtitle, Qt::QueuedConnection);
    if (!tracks.empty())
    {
        connect(subtitle_menu_->addAction("字幕提前 0.2 秒\t["), &QAction::triggered, this, [this]() { shift_subtitle(-k_subtitle_delay_step_ms); });
        connect(subtitle_menu_->addAction("字幕推后 0.2 秒\t]"), &QAction::triggered, this, [this]() { shift_subtitle(k_subtitle_delay_step_ms); });
        QAction *reset = subtitle_menu_->addAction("恢复字幕时间");
        reset->setEnabled(subtitle_delay_ms_ != 0);
        connect(reset, &QAction::triggered, this, [this]() { shift_subtitle(-subtitle_delay_ms_); });
        connect(this, &main_window::subtitle_delay_changed, reset, [reset](int delay_ms) { reset->setEnabled(delay_ms != 0); });
    }
}

void main_window::on_load_subtitle()
{
    if (!has_video())
    {
        return;
    }
    const QString path =
        QFileDialog::getOpenFileName(this, "载入字幕文件", QFileInfo(current_media_path_).path(), subtitle_file_dialog_filter());
    if (!path.isEmpty())
    {
        load_subtitle_file(path);
    }
}

void main_window::load_subtitle_file(const QString &path)
{
    // 选择文件期间播放可能已经结束。
    if (!has_video())
    {
        return;
    }
    const int index = session_->load_subtitle(path);
    if (index < 0)
    {
        show_error_message(this, "无法读取字幕文件");
        return;
    }
    LOG_INFO("subtitle file loaded {}", path.toStdString());
    subtitle_index_ = index;
    set_subtitles_visible(true);
    update_subtitle_menu();
}

void main_window::shift_subtitle(int milliseconds)
{
    if (subtitle_index_ < 0)
    {
        show_hint("当前没有字幕");
        return;
    }
    subtitle_delay_ms_ = std::clamp(subtitle_delay_ms_ + milliseconds, -k_max_subtitle_delay_ms, k_max_subtitle_delay_ms);
    emit subtitle_delay_changed(subtitle_delay_ms_);
    show_delay_hint("字幕", subtitle_delay_ms_);
    update_subtitle();
}

void main_window::set_subtitles_visible(bool visible)
{
    subtitles_visible_ = visible;
    open_settings().setValue("playback/subtitles_visible", visible);
    update_playback_timers();
    update_subtitle();
}

void main_window::toggle_subtitles()
{
    if (subtitle_index_ < 0)
    {
        show_hint("当前没有字幕");
        return;
    }
    // 菜单中首项为不显示，各条字幕依次排在其后。
    subtitle_group_->actions().at(subtitles_visible_ ? 0 : subtitle_index_ + 1)->trigger();
}

void main_window::update_subtitle()
{
    const bool visible = subtitle_index_ >= 0 && subtitles_visible_ && !audio_only_mode_;
    subtitle_track *track = visible ? session_->subtitles()[static_cast<size_t>(subtitle_index_)].get() : nullptr;
    const double subtitle_position = visible ? session_->position() - subtitle_delay_ms_ / 1000.0 : 0.0;
    const QString text = track != nullptr ? track->text_at(subtitle_position) : QString();
    // 全屏时控制栏浮在画面上，字幕移到它的上方。
    const int covered_height = isFullScreen() && control_panel_->isVisible() ? control_panel_->height() : 0;
    if (track != nullptr && track->is_drawn())
    {
        const QPoint origin = video_widget_->mapTo(video_frame_, QPoint(0, 0));
        const subtitle_layout layout{video_widget_->picture_rect().translated(origin),
                                     video_frame_->rect(),
                                     video_widget_->picture_size(),
                                     video_widget_->devicePixelRatioF(),
                                     covered_height};
        subtitle_overlay_->show_image(track->image_at(subtitle_position, layout), text);
        return;
    }
    subtitle_overlay_->show_text(text, video_frame_->rect(), covered_height);
}

void main_window::show_shortcuts_help() { show_shortcuts_help_dialog(this); }

QString main_window::selected_media_target_playlist_id() const
{
    const QTreeWidgetItem *item = playlist_view_->currentItem();
    return item != nullptr ? playlist_id_for_item(item) : active_playlist_id();
}

void main_window::show_playlist_context_menu(const QPoint &position)
{
    QTreeWidgetItem *item = playlist_view_->itemAt(position);
    if (item == nullptr)
    {
        return;
    }

    const QList<QTreeWidgetItem *> selected_items = item->isSelected() ? playlist_view_->selectedItems() : QList<QTreeWidgetItem *>{item};
    playlist_view_->setCurrentItem(item);

    const QString playlist_id = playlist_id_for_item(item);
    QMenu menu(this);
    menu.setStyleSheet(popup_menu_stylesheet());
    if (is_playlist_item(item))
    {
        connect(menu.addAction("重命名播放列表"), &QAction::triggered, this, [this, playlist_id]() { rename_playlist(playlist_id); });
        menu.addSeparator();
        connect(menu.addAction("添加媒体到该播放列表"), &QAction::triggered, this, [this, playlist_id]()
        {
            open_files_into_playlist(playlist_id, select_media(this).files);
        });
    }
    else
    {
        // 选中项跨越播放列表时只处理被点击的一项。
        const bool same_playlist = std::all_of(selected_items.cbegin(),
                                               selected_items.cend(),
                                               [&playlist_id](const QTreeWidgetItem *selected)
                                               { return is_playlist_file_item(selected) && playlist_id_for_item(selected) == playlist_id; });
        QList<int> rows;
        for (const QTreeWidgetItem *selected : same_playlist ? selected_items : QList<QTreeWidgetItem *>{item})
        {
            rows.append(playlist_row_for_item(selected));
        }
        connect(menu.addAction(rows.size() > 1 ? "从播放列表移除所选文件" : "从播放列表移除"),
                &QAction::triggered,
                this,
                [this, playlist_id, rows]()
                {
                    playlist_store updated_store = playlist_store_;
                    if (updated_store.remove_rows(playlist_id, rows))
                    {
                        apply_playlist_management_changes(updated_store);
                    }
                });
    }
    menu.exec(playlist_view_->viewport()->mapToGlobal(position));
}

void main_window::rename_playlist(const QString &playlist_id)
{
    bool accepted = false;
    const QString old_name = playlist_store_.playlist_by_id(playlist_id)->name;
    const QString name = playlist_name_dialog::get_text(this, "重命名播放列表", "播放列表名称", "保存", old_name, &accepted);
    if (accepted && playlist_store_.rename_playlist(playlist_id, name))
    {
        refresh_playlist_view();
        save_playlist_state();
    }
}

player_status main_window::status()
{
    player_status result;
    result.fullscreen = isFullScreen();
    result.can_go_next = btn_forward_->isEnabled();
    result.can_go_previous = btn_backward_->isEnabled();
    result.rate = playback_rate_;
    result.volume = volume_meter_->value();
    result.order = navigator_.order();
    if (session_ != nullptr)
    {
        result.state = paused_ ? playback_state::paused : playback_state::playing;
        result.video_visible = has_moving_picture() && !audio_only_mode_;
        result.path = current_media_path_;
        result.duration = duration_;
    }
    return result;
}

double main_window::position() const
{
    if (session_ == nullptr)
    {
        return 0.0;
    }
    return pending_seek_target_ ? *pending_seek_target_ : session_->position();
}

void main_window::execute(player_command command)
{
    const bool playing = session_ != nullptr && !paused_;
    if ((command == player_command::play && playing) || (command == player_command::pause && !playing))
    {
        return;
    }
    if (QApplication::activeModalWidget() != nullptr && (session_ == nullptr || command == player_command::stop || command == player_command::next ||
                                                         command == player_command::previous || command == player_command::toggle_fullscreen))
    {
        LOG_INFO("player command ignored while a dialog is open");
        return;
    }
    switch (command)
    {
        case player_command::play:
        case player_command::pause:
        case player_command::toggle_pause:
            on_toggle_pause();
            break;
        case player_command::stop:
            on_stop_pressed();
            break;
        case player_command::next:
            on_play_next();
            break;
        case player_command::previous:
            on_play_previous();
            break;
        case player_command::toggle_fullscreen:
            if (fullscreen_action_->isEnabled())
            {
                on_toggle_fullscreen();
            }
            break;
    }
}

void main_window::seek_to(double seconds)
{
    if (session_ != nullptr)
    {
        request_seek(seconds, seek_mode::remote);
    }
}

void main_window::set_volume(int percent) { volume_meter_->change_value(percent); }

void main_window::set_play_order(play_order order)
{
    navigator_.set_order(order);
    open_settings().setValue(k_play_order_key, static_cast<int>(order));
    play_order_group_->actions().at(static_cast<int>(order))->setChecked(true);
    update_playlist_buttons();
}

void main_window::set_playback_rate(double rate)
{
    LOG_INFO("setting playback rate {} -> {}", playback_rate_, rate);
    if (session_ != nullptr && rate != playback_rate_)
    {
        session_->set_rate(rate);
    }
    playback_rate_ = rate;
    status_timer_->start();
    update_playback_rate_button();
    update_media_info_overlay();
}

void main_window::set_media_title(const QString &title)
{
    setWindowTitle(title.isEmpty() ? "视频播放器" : title + " - 视频播放器");
    audio_placeholder_->set_title(title);
    media_title_full_text_ = title.trimmed();
    media_title_scroll_offset_ = 0;
    update_media_title_text();
}

void main_window::update_media_title_text()
{
    // 应用名称随按钮移到左侧而隐藏时，没有媒体就在标题处显示它。
    const QString title = media_title_full_text_.isEmpty() && current_theme().buttons_on_left ? app_title_->text() : media_title_full_text_;
    const QFontMetrics metrics(lbl_media_title_->font());
    const int available_width = std::max(1, lbl_media_title_->width() - 12);
    if (metrics.horizontalAdvance(title) <= available_width)
    {
        title_scroll_timer_->stop();
        lbl_media_title_->setAlignment(Qt::AlignCenter);
        lbl_media_title_->setText(title);
        return;
    }

    const QString scroll_text = title + QStringLiteral("      ");
    media_title_scroll_offset_ %= static_cast<int>(scroll_text.size());

    const QString rotated = scroll_text.mid(media_title_scroll_offset_) + scroll_text.left(media_title_scroll_offset_);
    QString visible_text;
    for (const QChar ch : rotated)
    {
        if (!visible_text.isEmpty() && metrics.horizontalAdvance(visible_text + ch) > available_width)
        {
            break;
        }
        visible_text.append(ch);
    }

    lbl_media_title_->setAlignment(Qt::AlignVCenter | Qt::AlignLeft);
    lbl_media_title_->setText(visible_text);
    if (!title_scroll_timer_->isActive())
    {
        title_scroll_timer_->start();
    }
}

void main_window::on_title_scroll_tick()
{
    ++media_title_scroll_offset_;
    update_media_title_text();
}

void main_window::update_volume_icon(int value)
{
    btn_mute_->setIcon(load_icon(volume_icon_name(value)));
    btn_mute_->setToolTip(value <= 0 ? "取消静音" : "静音");
}

void main_window::toggle_mute()
{
    const int volume = volume_meter_->value();
    if (volume > 0)
    {
        volume_before_mute_ = volume;
        volume_meter_->change_value(0);
        return;
    }
    volume_meter_->change_value(volume_before_mute_ > 0 ? volume_before_mute_ : k_default_volume);
}

void main_window::refresh_playlist_view()
{
    // 重建后恢复滚动位置，首次填充时停在当前项。
    QScrollBar *scrollbar = playlist_view_->verticalScrollBar();
    const int scroll_position = scrollbar->value();
    const bool had_items = playlist_view_->topLevelItemCount() > 0;
    const QSignalBlocker blocker(playlist_view_);
    playlist_view_->clear();

    const QString active_id = active_playlist_id();
    const bool has_playing_item = current_playback_row_ >= 0;
    const QIcon video_icon = load_icon("video-file.svg");
    const QIcon audio_icon = load_icon("music.svg");
    const QIcon playing_icon = load_icon("play.svg", &theme_colors::accent);
    const QBrush playlist_brush(current_theme().colors.text);
    const QBrush playing_brush(current_theme().colors.accent);
    QTreeWidgetItem *current_item = nullptr;
    for (const playlist_entry &entry : playlist_store_.playlists())
    {
        auto *playlist_item = new QTreeWidgetItem(playlist_view_);
        playlist_item->setText(0, entry.name);
        playlist_item->setToolTip(0, QString("%1 · %2 个文件").arg(entry.name).arg(entry.paths.size()));
        playlist_item->setData(0, k_playlist_item_type_role, k_playlist_type);
        playlist_item->setData(0, k_playlist_id_role, entry.id);
        QFont playlist_font = playlist_item->font(0);
        playlist_font.setBold(true);
        playlist_item->setFont(0, playlist_font);
        playlist_item->setForeground(0, playlist_brush);
        playlist_item->setExpanded(!entry.collapsed);
        update_playlist_item_icon(playlist_item);

        for (int row = 0; row < entry.paths.size(); ++row)
        {
            const QString &path = entry.paths[row];
            auto *file_item = new QTreeWidgetItem(playlist_item);
            file_item->setText(0, QFileInfo(path).fileName());
            file_item->setIcon(0, is_audio_file(path) ? audio_icon : video_icon);
            file_item->setData(0, k_playlist_item_type_role, k_playlist_file_type);
            file_item->setData(0, k_playlist_id_role, entry.id);
            file_item->setData(0, k_playlist_row_role, row);
            file_item->setToolTip(0, path);

            if (entry.id == current_playback_playlist_id_ && row == current_playback_row_)
            {
                QFont font = file_item->font(0);
                font.setBold(true);
                file_item->setFont(0, font);
                file_item->setForeground(0, playing_brush);
                file_item->setIcon(0, playing_icon);
            }

            if (!has_playing_item && entry.id == active_id && row == entry.current_row)
            {
                current_item = file_item;
            }
        }

        if (!has_playing_item && entry.id == active_id && current_item == nullptr)
        {
            current_item = playlist_item;
        }
    }

    if (current_item != nullptr)
    {
        playlist_view_->setCurrentItem(current_item);
    }
    if (had_items)
    {
        playlist_view_->doItemsLayout();
        scrollbar->setValue(scroll_position);
    }

    set_playlist_scrollbar_visible(playlist_scrollbar_visible_ && is_cursor_in_playlist_panel());
}

void main_window::reveal_playlist_row(const QString &playlist_id, int row)
{
    // 已折叠的列表保持折叠。
    QTreeWidgetItem *item = playlist_view_->topLevelItem(playlist_store_.active_index());
    if (item != nullptr && item->isExpanded() && playlist_id_for_item(item) == playlist_id)
    {
        playlist_view_->scrollToItem(item->child(row));
    }
}

QString main_window::active_playlist_id() const { return playlist_store_.active_playlist_id(); }

bool main_window::is_drop_region_object(const QObject *watched) const
{
    const auto *widget = qobject_cast<const QWidget *>(watched);
    if (widget == nullptr)
    {
        return false;
    }
    return widget == this || isAncestorOf(widget);
}

bool main_window::handle_file_drop(QObject *watched, QEvent *event)
{
    if (event->type() != QEvent::DragEnter && event->type() != QEvent::DragMove && event->type() != QEvent::Drop)
    {
        return false;
    }

    auto *drop_event = static_cast<QDropEvent *>(event);
    if (!is_drop_region_object(watched) || drop_event->mimeData() == nullptr)
    {
        return false;
    }

    const QList<QUrl> urls = drop_event->mimeData()->urls();
    const QString subtitle = has_video() ? subtitle_file_from_urls(urls) : QString();
    if (event->type() == QEvent::Drop)
    {
        const QStringList files = local_media_files_from_urls(urls);
        if (files.isEmpty() && !subtitle.isEmpty())
        {
            // 读取失败会弹出提示，等拖放结束后再处理。
            QMetaObject::invokeMethod(this, [this, subtitle]() { load_subtitle_file(subtitle); }, Qt::QueuedConnection);
            drop_event->acceptProposedAction();
            return true;
        }
        if (files.isEmpty())
        {
            return false;
        }
        LOG_INFO("media files dropped count {}", files.size());
        open_files_into_playlist(active_playlist_id(), files);
    }
    else if (!may_contain_media(urls) && subtitle.isEmpty())
    {
        return false;
    }
    drop_event->acceptProposedAction();
    return true;
}

void main_window::open_playlist_management_dialog()
{
    playlist_management_dialog dialog(playlist_store_, this);
    if (dialog.exec() == QDialog::Accepted)
    {
        apply_playlist_management_changes(dialog.result_store());
    }
}

void main_window::apply_playlist_management_changes(const playlist_store &store)
{
    const QString old_active_playlist_id = active_playlist_id();
    playlist_store_ = store;
    if (session_ != nullptr)
    {
        std::tie(current_playback_playlist_id_, current_playback_row_) = find_in_playlists(current_media_path_, current_playback_playlist_id_);
    }
    if (current_playback_row_ >= 0)
    {
        playlist_store_.set_active_playlist(current_playback_playlist_id_);
        playlist_store_.set_current_row(current_playback_playlist_id_, current_playback_row_);
    }
    else
    {
        playlist_store_.set_active_playlist(old_active_playlist_id);
    }

    refresh_playlist_view();
    update_playlist_buttons();
    save_playlist_state();
}

void main_window::restore_persistent_state()
{
    QSettings settings = open_settings();
    const QRect saved_geometry = settings.value("window/geometry").toRect();
    setGeometry(intersects_available_screen(saved_geometry) ? saved_geometry : default_main_window_geometry(size()));
    if (settings.value("window/maximized", false).toBool())
    {
        showMaximized();
    }
    update_title_maximize_button();

    volume_meter_->setValue(std::clamp(settings.value("audio/volume", k_default_volume).toInt(), 0, volume_meter::k_full_volume));
    {
        const QSignalBlocker blocker(hardware_decode_action_);
        hardware_decode_action_->setChecked(settings.value(k_hardware_decode_key, false).toBool());
    }
    {
        const QSignalBlocker blocker(deinterlace_action_);
        deinterlace_action_->setChecked(settings.value(k_deinterlace_key, true).toBool());
    }
    const int order = settings.value(k_play_order_key, 0).toInt();
    if (order >= 0 && order < static_cast<int>(std::size(k_play_orders)))
    {
        navigator_.set_order(k_play_orders[order]);
        play_order_group_->actions().at(order)->setChecked(true);
    }
    subtitles_visible_ = settings.value("playback/subtitles_visible", true).toBool();
    playlist_width_ =
        std::clamp(settings.value("window/playlist_width", k_default_playlist_width).toInt(), k_minimum_playlist_width, k_maximum_playlist_width);
    playlist_store_.load(settings);
    refresh_playlist_view();
}

void main_window::save_and_stop()
{
    if (closed_)
    {
        return;
    }
    closed_ = true;
    cancel_open();
    QSettings settings = open_settings();
    close_session(settings);
    write_playlist_state(settings, false);
    const bool fullscreen = isFullScreen();
    const bool maximized = fullscreen ? fullscreen_restore_maximized_ : isMaximized();
    const QRect window_geometry = (fullscreen || maximized) ? normalGeometry() : geometry();
    if (window_geometry.isValid())
    {
        settings.setValue("window/geometry", window_geometry);
    }
    settings.setValue("window/maximized", maximized);
    settings.setValue("window/playlist_width", playlist_width_);
    settings.setValue("audio/volume", volume_meter_->value());
}

void main_window::save_playlist_state()
{
    QSettings settings = open_settings();
    write_playlist_state(settings, false);
}

void main_window::write_playlist_state(QSettings &settings, bool record_open)
{
    progress_writer_.waitForDone();
    if (record_open)
    {
        record_playback_open(settings, current_playback_playlist_id_, current_media_path_, static_cast<int>(duration_));
    }
    playlist_store_.save(settings);

    settings.beginGroup("playback/by_playlist");
    for (const QString &playlist_id : settings.childGroups())
    {
        if (playlist_store_.playlist_by_id(playlist_id) == nullptr)
        {
            settings.remove(playlist_id);
        }
    }
    settings.endGroup();
}

void main_window::save_current_playback_progress()
{
    QSettings settings = open_settings();
    update_playback_progress(&settings);
}

void main_window::update_playback_progress(QSettings *immediate, bool after_seek)
{
    if (immediate)
    {
        progress_save_timer_->stop();
    }
    else if (progress_save_timer_->isActive())
    {
        return;
    }
    if (session_ == nullptr || current_media_path_.isEmpty())
    {
        return;
    }

    const double current = session_->position();
    const bool watched_to_end = duration_ > 1.0 && current >= duration_ - 2.0;
    const int current_second = watched_to_end ? 0 : std::max(0, static_cast<int>(current));
    if (keep_saved_progress_ && !watched_to_end && current_second < k_resume_prompt_minimum_second)
    {
        return;
    }
    keep_saved_progress_ = false;

    if (!immediate && !after_seek && std::abs(current_second - last_saved_progress_second_) < k_progress_save_interval_second)
    {
        return;
    }
    const auto save = [playlist = current_playback_playlist_id_, path = current_media_path_, duration = static_cast<int>(duration_),
                       current_second, watched_to_end](QSettings &settings)
    {
        save_playback_position(settings, playlist, path, duration, current_second, watched_to_end);
    };
    if (immediate)
    {
        progress_writer_.waitForDone();
        save(*immediate);
    }
    else if (!progress_writer_.tryStart([save]()
                                        {
                                            QSettings settings = open_settings();
                                            save(settings);
                                        }))
    {
        if (after_seek)
        {
            progress_save_timer_->start();
        }
        return;
    }
    last_saved_progress_second_ = current_second;
}

void main_window::restore_playback_progress(bool allow_resume)
{
    keep_saved_progress_ = false;
    const int saved_second = load_playback_position(current_playback_playlist_id_, current_media_path_);
    if (saved_second < k_resume_prompt_minimum_second)
    {
        return;
    }

    if (duration_ > 1.0 && saved_second >= duration_ - k_resume_prompt_near_end_margin_second)
    {
        reset_playback_position(current_playback_playlist_id_, current_media_path_);
        return;
    }

    if (!allow_resume)
    {
        // 短暂路过不应丢掉断点，等新位置本身达到可恢复的长度再覆盖。
        keep_saved_progress_ = true;
        return;
    }

    LOG_INFO("restoring playback progress path {} second {}", current_media_path_.toStdString(), saved_second);
    last_saved_progress_second_ = saved_second;
    request_seek(saved_second);
}

void main_window::set_always_on_top(bool enabled)
{
    // 直接修改已显示的窗口；setWindowFlags 会重建窗口，画面会闪一下。
    overrideWindowFlags(windowFlags().setFlag(Qt::WindowStaysOnTopHint, enabled));
    if (windowHandle() != nullptr)
    {
        windowHandle()->setFlag(Qt::WindowStaysOnTopHint, enabled);
    }
}

void main_window::update_fullscreen_layout(bool fullscreen)
{
    // 视频始终留在原分隔栏和原生窗口内，避免重建 OpenGL 上下文。
    auto *layout = centralWidget()->layout();
    title_bar_->setVisible(!fullscreen);
    update_title_maximize_button();
    if (fullscreen)
    {
        QToolTip::hideText();
        clear_resize_cursor();
        fullscreen_restore_playlist_ = is_playlist_open();
        layout->removeWidget(control_panel_);
        fullscreen_controls_ = std::make_unique<fullscreen_controls>(this, control_panel_, playlist_panel_, playlist_width_);
    }
    else
    {
        fullscreen_controls_.reset();
        content_splitter_->insertWidget(1, playlist_panel_);
        playlist_panel_->setVisible(fullscreen_restore_playlist_);
        apply_playlist_width();
        layout->addWidget(control_panel_);
        control_panel_->show();
    }
    // 立即完成布局，避免首帧沿用切换前标题栏或控制栏的占位。
    layout->activate();
    update_fullscreen_action();
    update_playlist_buttons();
    setFocus();
}

void main_window::exit_video_fullscreen()
{
    fullscreen_restore_maximized_ ? showMaximized() : showNormal();
}

void main_window::on_open_media()
{
    const QString playlist_id = selected_media_target_playlist_id();
    const auto selection = select_media(this);
    if (selection.files.isEmpty())
    {
        return;
    }

    open_files_into_playlist(playlist_id, selection.files, !selection.from_folder);
    if (selection.from_folder && !is_playlist_open())
    {
        on_toggle_playlist();
    }
}

void main_window::open_files_into_playlist(const QString &playlist_id, const QStringList &filenames, bool play_first)
{
    if (filenames.isEmpty())
    {
        return;
    }
    LOG_INFO("adding {} files to playlist {}", filenames.size(), playlist_id.toStdString());
    QStringList paths;
    std::transform(filenames.cbegin(), filenames.cend(), std::back_inserter(paths), normalize_media_path);
    playlist_store_.add_paths(playlist_id, paths);
    if (play_first)
    {
        play_playlist_item(playlist_id, playlist_store_.index_of_path(playlist_id, paths.first()));
        return;
    }

    refresh_playlist_view();
    update_playlist_buttons();
    save_playlist_state();
}

void main_window::open_media(const QList<QUrl> &urls)
{
    setWindowState(windowState() & ~Qt::WindowMinimized);
    raise();
    activateWindow();
    if (!urls.isEmpty())
    {
        play_opened_media(urls);
    }
}

void main_window::play_opened_media(const QList<QUrl> &urls)
{
    // 对话框和菜单持有播放列表的快照，等它们关闭后再修改，否则新增项会被覆盖。
    if (QApplication::activeModalWidget() != nullptr || QApplication::activePopupWidget() != nullptr)
    {
        QTimer::singleShot(100, this, [this, urls]() { play_opened_media(urls); });
        return;
    }

    QStringList files;
    for (const QUrl &url : urls)
    {
        const QString path = normalize_media_path(url.toLocalFile());
        files.append(QFileInfo(path).isDir() ? collect_media_files_from_directory(path) : QStringList(path));
    }
    if (files.isEmpty())
    {
        LOG_INFO("open media found no media files");
        return;
    }

    open_files_into_playlist(active_playlist_id(), files, true);
}

void main_window::on_create_playlist()
{
    bool accepted = false;
    const QString name = playlist_name_dialog::get_text(this, "新建播放列表", "播放列表名称", "创建", "", &accepted);
    const QString playlist_id = accepted ? playlist_store_.create_playlist(name) : QString();
    if (!playlist_id.isEmpty() && playlist_store_.set_active_playlist(playlist_id))
    {
        refresh_playlist_view();
        update_playlist_buttons();
        save_playlist_state();
    }
}

void main_window::on_toggle_pause()
{
    if (session_ == nullptr)
    {
        play_selected_playlist_item();
        return;
    }

    paused_ = !paused_;
    LOG_INFO("toggle pause state new state paused {}", paused_);
    session_->set_paused(paused_);
    update_playback_timers();
    update_play_button();
    if (paused_)
    {
        if (!slider_seek_->isSliderDown())
        {
            update_seek_display(position());
        }
        save_current_playback_progress();
    }
}

void main_window::update_play_button()
{
    const bool running = session_ != nullptr && !paused_;
    btn_play_pause_->setIcon(load_icon(running ? "pause.svg" : "play.svg"));
    btn_play_pause_->setToolTip(session_ == nullptr ? "播放/暂停" : (running ? "暂停" : "播放"));
    status_timer_->start();
}

void main_window::on_stop_pressed()
{
    LOG_INFO("stop pressed");
    stop_play();
    duration_ = 0.0;
    update_seek_display(0.0);
}

void main_window::on_toggle_fullscreen()
{
    LOG_INFO("toggle fullscreen");
    // 即使播放已停止或切到仅音频模式，仍可退出全屏。
    if (!fullscreen_action_->isEnabled())
    {
        QToolTip::showText(QCursor::pos(), fullscreen_action_->toolTip(), this);
        return;
    }
    isFullScreen() ? exit_video_fullscreen() : showFullScreen();
}

void main_window::play_selected_playlist_item()
{
    const QTreeWidgetItem *item = playlist_view_->currentItem();
    if (is_playlist_file_item(item))
    {
        play_playlist_item(playlist_id_for_item(item), playlist_row_for_item(item));
        return;
    }

    const playlist_entry *entry = item != nullptr ? playlist_store_.playlist_by_id(playlist_id_for_item(item)) : nullptr;
    if (entry == nullptr || entry->paths.isEmpty())
    {
        entry = playlist_store_.active_playlist();
    }
    if (entry != nullptr && !entry->paths.isEmpty())
    {
        play_playlist_item(entry->id, std::max(entry->current_row, 0));
    }
}

void main_window::on_toggle_playlist()
{
    const bool open = !is_playlist_open();
    if (fullscreen_controls_ != nullptr)
    {
        fullscreen_controls_->set_drawer_open(open);
    }
    else
    {
        playlist_panel_->setVisible(open);
        apply_playlist_width();
    }
    playlist_scrollbar_hide_timer_->stop();
    set_playlist_scrollbar_visible(is_cursor_in_playlist_panel());
    update_playlist_buttons();
}

void main_window::on_save_screenshot()
{
    // 对话框打开期间播放仍在继续，先取下此刻的画面。
    const QImage image = video_widget_->capture_frame();

    if (image.isNull())
    {
        show_error_message(this, "保存截图失败");
        return;
    }

    QString pictures_dir = QStandardPaths::writableLocation(QStandardPaths::PicturesLocation);
    if (pictures_dir.isEmpty() && !current_media_path_.isEmpty())
    {
        pictures_dir = QFileInfo(current_media_path_).absolutePath();
    }
    if (pictures_dir.isEmpty())
    {
        pictures_dir = QDir::currentPath();
    }

    QString base_name = current_media_path_.isEmpty() ? QStringLiteral("frame") : QFileInfo(current_media_path_).completeBaseName();
    if (base_name.isEmpty())
    {
        base_name = QStringLiteral("frame");
    }

    const QString timestamp = QDateTime::currentDateTime().toString("yyyyMMdd_HHmmss");
    const QString default_path = QDir(pictures_dir).filePath(QString("%1_%2.png").arg(base_name, timestamp));
    QString output_path;
    bool confirmed = false;
    while (!confirmed)
    {
        output_path = QFileDialog::getSaveFileName(this, "保存截图", default_path, "PNG 图片 (*.png)");
        if (output_path.isEmpty())
        {
            return;
        }
        confirmed = true;
        if (!output_path.endsWith(".png", Qt::CaseInsensitive))
        {
            // 文件对话框只确认过用户输入的名称，补上扩展名后需要重新确认。
            output_path += ".png";
            confirmed = !QFileInfo::exists(output_path) ||
                        confirm_action(this, QString("%1 已存在，是否覆盖？").arg(QDir::toNativeSeparators(output_path)), "覆盖");
        }
    }

    if (!image.save(output_path, "PNG"))
    {
        show_error_message(this, "保存截图失败");
        return;
    }

    QToolTip::showText(QCursor::pos(), QString("截图已保存到\n%1").arg(QDir::toNativeSeparators(output_path)), this);
}

std::pair<QString, int> main_window::current_playlist_position() const
{
    if (session_ != nullptr)
    {
        return {current_playback_playlist_id_, current_playback_row_};
    }
    return {active_playlist_id(), playlist_store_.current_row(active_playlist_id())};
}

void main_window::on_play_previous()
{
    const auto [playlist_id, row] = current_playlist_position();
    if (const playlist_entry *entry = playlist_store_.playlist_by_id(playlist_id); entry != nullptr)
    {
        play_playlist_item(playlist_id, navigator_.previous_row(entry->paths, row), false);
    }
}

void main_window::on_play_next()
{
    const auto [playlist_id, row] = current_playlist_position();
    if (const playlist_entry *entry = playlist_store_.playlist_by_id(playlist_id); entry != nullptr)
    {
        play_playlist_item(playlist_id, navigator_.next_row(entry->paths, row), false);
    }
}

void main_window::on_playlist_item_activated(QTreeWidgetItem *item, int)
{
    if (is_playlist_file_item(item))
    {
        play_playlist_item(playlist_id_for_item(item), playlist_row_for_item(item));
    }
    else
    {
        item->setExpanded(!item->isExpanded());
    }
}

void main_window::on_audio_only_toggled(bool checked)
{
    audio_only_mode_ = checked;
    update_subtitle();
    if (checked)
    {
        video_widget_->clear();
    }
    update_placeholders();
    update_fullscreen_action();
    update_media_info_overlay();
}

void main_window::on_hardware_decode_toggled(bool checked)
{
    LOG_INFO("hardware decode preference changed enabled {}", checked);
    open_settings().setValue(k_hardware_decode_key, checked);
}

void main_window::on_video_frame_ready(std::shared_ptr<media_frame> frame)
{
    if (paused_)
    {
        on_update_ui();
    }
    if (!audio_only_mode_)
    {
        video_widget_->on_frame_ready(std::move(frame));
    }
}

void main_window::on_volume_changed(int value)
{
    update_volume_icon(value);
    if (fullscreen_controls_)
    {
        const QString text = value == 0 ? tr("已静音") :
                             value > volume_meter::k_full_volume ? tr("音量放大 %1%").arg(value) : tr("音量 %1%").arg(value);
        // 视频上方始终使用深色半透明底和浅色图标，避开左上角的媒体信息。
        fullscreen_controls_->show_volume_hint(QIcon(":/icons/" + volume_icon_name(value)), text, media_info_overlay_->isVisible());
    }
    volume_save_timer_->start();
    status_timer_->start();
    if (session_ != nullptr)
    {
        session_->set_volume(value);
    }
}

void main_window::do_seek_relative(double seconds)
{
    if (session_ == nullptr)
    {
        return;
    }
    request_seek(position() + seconds, seek_mode::deferred);
}

void main_window::show_hint(const QString &text)
{
    // 章节名等来自文件的文字不当作标记解析。
    QToolTip::showText(QCursor::pos(), Qt::mightBeRichText(text) ? Qt::convertFromPlainText(text) : text, this);
}

void main_window::step_frame(bool forward)
{
    if (!has_moving_picture() || audio_only_mode_)
    {
        show_hint("当前没有可逐帧查看的视频画面");
        return;
    }
    if (!paused_)
    {
        on_toggle_pause();
    }
    // 上一次跳转的画面还没出来时忽略，连续按键不会越过没看到的帧。
    const std::optional<double> previous = session_->previous_frame_position();
    if (pending_seek_target_ || !previous.has_value())
    {
        return;
    }
    if (forward)
    {
        session_->step_forward();
    }
    else
    {
        request_seek(*previous, seek_mode::previous_frame);
    }
}

void main_window::advance_loop_mark()
{
    if (session_ == nullptr)
    {
        return;
    }
    if (is_looping())
    {
        set_loop(std::nullopt, std::nullopt);
        show_hint("已取消 AB 循环");
        return;
    }
    const double current = position();
    if (!loop_start_.has_value())
    {
        set_loop(current, std::nullopt);
        show_hint("AB 循环起点：" + format_time(current));
        return;
    }
    if (current < *loop_start_ + k_minimum_loop_seconds)
    {
        show_hint("终点须在起点 " + format_time(*loop_start_) + " 之后至少半秒");
        return;
    }
    set_loop(loop_start_, current);
    show_hint(QString("AB 循环：%1 至 %2").arg(format_time(*loop_start_), format_time(current)));
}

void main_window::set_loop(std::optional<double> start, std::optional<double> end)
{
    loop_start_ = start;
    loop_end_ = end;
    slider_seek_->set_loop(start, end);
    update_playback_timers();
    loop_action_->setText(QString(is_looping() ? "取消 AB 循环" : (start.has_value() ? "设置 AB 循环终点" : "设置 AB 循环起点")) + "\tL");
}

void main_window::check_loop()
{
    if (!paused_ && !slider_seek_->isSliderDown() && !pending_seek_target_ && session_->position() >= *loop_end_)
    {
        request_seek(*loop_start_);
    }
}

void main_window::update_chapter_menu()
{
    chapter_menu_->clear();
    chapters_ = session_ != nullptr ? session_->media().chapters() : QList<media_chapter>();
    for (int index = 0; index < static_cast<int>(chapters_.size()); ++index)
    {
        const media_chapter &chapter = chapters_[index];
        connect(add_choice(chapter_menu_, chapter_group_, format_time(chapter.start) + "  " + menu_text(chapter.title), false),
                &QAction::triggered,
                this,
                [this, index]() { go_to_chapter(index); });
    }
    chapter_menu_->setEnabled(!chapters_.isEmpty());
    slider_seek_->set_chapters(chapters_);
}

int main_window::current_chapter() const
{
    // 跳到章节起点后，读数可能因取整略早于起点。
    constexpr double tolerance = 0.05;
    const double current = position() + tolerance;
    const auto next = std::find_if(chapters_.cbegin(), chapters_.cend(), [current](const media_chapter &chapter) { return chapter.start > current; });
    return static_cast<int>(next - chapters_.cbegin()) - 1;
}

void main_window::go_to_chapter(int index)
{
    request_seek(chapters_[index].start);
    show_hint(chapters_[index].title);
}

void main_window::go_to_adjacent_chapter(bool forward)
{
    if (chapters_.isEmpty())
    {
        show_hint("当前媒体没有章节");
        return;
    }
    const int current = current_chapter();
    int target = current + 1;
    if (!forward)
    {
        const bool restart = current >= 0 && position() - chapters_[current].start > k_chapter_restart_seconds;
        target = restart ? current : std::max(current - 1, 0);
    }
    if (target < chapters_.size())
    {
        go_to_chapter(target);
    }
}

bool main_window::can_preview(double target) const
{
    if (!paused_ || !thumbnails_ || audio_only_mode_ || !session_ || !session_->using_hardware_decode() || target == session_->position())
    {
        return false;
    }
    const auto &media = session_->media();
    return thumbnail_reader::supports_exact(media.codec_par(media.video_index()));
}

void main_window::request_seek(double target, seek_mode mode)
{
    drag_preview_timer_->stop();
    target = bounded_seek_target(target);
    if (thumbnails_ && (mode != seek_mode::slider || !drag_preview_ || drag_preview_->second != target || !can_preview(target)))
    {
        drag_preview_.reset();
        thumbnails_->cancel_exact();
    }
    pending_seek_target_ = target;
    update_seek_display(*pending_seek_target_);
    if (mode == seek_mode::remote)
    {
        // 连续的桌面定位共用第一个请求的截止时间，持续输入也能出画。
        if (!seek_commit_timer_->isActive() || seek_commit_timer_->interval() != k_remote_seek_window_ms)
        {
            seek_commit_timer_->start(k_remote_seek_window_ms);
        }
        return;
    }
    if (mode == seek_mode::deferred)
    {
        seek_commit_timer_->start(k_seek_commit_delay_ms);
        return;
    }
    seek_commit_timer_->stop();
    execute_seek(mode);
}

void main_window::execute_seek(seek_mode mode)
{
    const double target = *pending_seek_target_;
    std::shared_ptr<seek_preview> frames;
    if (mode == seek_mode::slider && drag_preview_)
    {
        frames = std::move(drag_preview_->frames);
        drag_preview_.reset();
        if (frames->closed())
        {
            frames.reset();
        }
    }
    const bool start_preview = !frames && mode != seek_mode::previous_frame && can_preview(target);
    if (start_preview)
    {
        frames = std::make_shared<seek_preview>();
    }
    session_->seek(target, frames);
    if (frames && !pending_seek_target_)
    {
        thumbnails_->cancel_exact();
    }
    else if (start_preview)
    {
        thumbnails_->request_exact(target, std::move(frames));
    }
    // 连续定位只保存最后的位置。暂停、切片和退出仍立即写入。
    if (mode == seek_mode::deferred || frames || start_preview)
    {
        progress_save_timer_->start();
    }
    else if (static_cast<int>(target) != last_saved_progress_second_)
    {
        save_current_playback_progress();
    }
}

void main_window::on_seek_finished(bool success, double position)
{
    LOG_INFO("UI received seek finish callback time {}", position);
    if (seek_commit_timer_->isActive())
    {
        return;
    }
    pending_seek_target_.reset();
    if (!success && thumbnails_)
    {
        thumbnails_->cancel_exact();
    }
    // 换音轨在跳转时生效。
    update_media_info_overlay();
    if (success && !slider_seek_->isSliderDown())
    {
        update_seek_display(position);
    }
    emit seeked(position);
}

void main_window::update_time_label(double position)
{
    lbl_time_->setText(format_time(position));
    lbl_duration_->setText(format_time(duration_));
}

void main_window::update_seek_display(double position)
{
    slider_seek_->setValue(static_cast<int>(position));
    update_time_label(position);
}

double main_window::bounded_seek_target(double target) const
{
    if (target < 0.0)
    {
        return 0.0;
    }
    if (duration_ > 0.0 && target > duration_)
    {
        return std::max(0.0, duration_ - 1.0);
    }
    // 时长未知时没有终点可参照，只保证换算成整数时不溢出。
    return std::min(target, static_cast<double>(std::numeric_limits<int>::max()));
}

void main_window::on_slider_pressed()
{
    LOG_INFO("slider pressed");
    update_playback_timers();
}

void main_window::on_slider_released()
{
    if (session_ != nullptr)
    {
        request_seek(slider_seek_->value(), seek_mode::slider);
        update_playback_timers();
    }
}

void main_window::on_update_ui()
{
    // 暂停中逐帧到达结尾时停在最后一帧。
    if (!pending_seek_target_ && !paused_ && session_->finished())
    {
        finish_playback();
        return;
    }

    const double current = position();
    if (media_info_overlay_->isVisible())
    {
        media_info_overlay_->refresh(*session_, current, playback_rate_, volume_meter_->value());
    }
    if (!slider_seek_->isSliderDown())
    {
        update_seek_display(duration_ > 0.0 ? std::clamp(current, 0.0, duration_) : current);
    }
    update_playback_progress(nullptr);
}

void main_window::play_playlist_item(const QString &playlist_id, int row, bool allow_resume)
{
    const playlist_entry *entry = playlist_store_.playlist_by_id(playlist_id);
    if (entry != nullptr && row >= 0 && row < entry->paths.size() && !start_playlist_item(playlist_id, row, allow_resume ? open_mode::resume : open_mode::manual))
    {
        show_error_message(this, "打开媒体文件失败");
    }
}

bool main_window::start_playlist_item(const QString &playlist_id, int row, open_mode mode)
{
    const QString path = playlist_store_.playlist_by_id(playlist_id)->paths[row];
    const bool allow_resume = mode == open_mode::resume;
    // 打开失败也要移动当前行，否则“下一个”会一直停在坏文件之前。
    playlist_store_.set_active_playlist(playlist_id);
    playlist_store_.set_current_row(playlist_id, row);
    if (pending_open_)
    {
        // 同时最多一个探测线程，等旧请求退出后只打开最后选择的文件。
        prepared_session_->cancel_probe();
        pending_open_->playlist_id = playlist_id;
        pending_open_->path = path;
        pending_open_->allow_resume = allow_resume;
        update_playlist_buttons();
        return true;
    }

    QSettings settings = open_settings();
    if (!prepared_session_ || !prepared_session_->prepared_for(path.toStdString(), hardware_decode_action_->isChecked()))
    {
        prepared_session_ = std::make_unique<playback_session>(path.toStdString());
    }
    playback_resources resources;
    close_session(settings, &resources);
    if (mode != open_mode::automatic && prepared_session_->probing(std::chrono::milliseconds(12)))
    {
        pending_open_ = std::make_unique<pending_open>(pending_open{playlist_id, path, allow_resume, std::move(resources)});
        update_playlist_buttons();
        poll_open();
        return true;
    }
    return finish_open(playlist_id, row, allow_resume, settings, std::move(resources));
}

void main_window::cancel_open()
{
    if (pending_open_)
    {
        prepared_session_->cancel_probe();
        pending_open_->path.clear();
        pending_open_->resources = {};
    }
}

void main_window::poll_open()
{
    if (prepared_session_->probing(std::chrono::milliseconds::zero()))
    {
        QTimer::singleShot(16, this, &main_window::poll_open);
        return;
    }
    const auto &request = *pending_open_;
    const int row = playlist_store_.index_of_path(request.playlist_id, request.path);
    if (closed_ || request.path.isEmpty() || row < 0 || request.playlist_id != active_playlist_id() ||
        row != playlist_store_.current_row(request.playlist_id))
    {
        pending_open_.reset();
        prepared_session_.reset();
        return;
    }
    if (!prepared_session_->prepared_for(request.path.toStdString(), hardware_decode_action_->isChecked()))
    {
        prepared_session_ = std::make_unique<playback_session>(request.path.toStdString());
        QTimer::singleShot(16, this, &main_window::poll_open);
        return;
    }
    auto pending = std::move(pending_open_);
    QSettings settings = open_settings();
    if (!finish_open(pending->playlist_id, row, pending->allow_resume, settings, std::move(pending->resources)))
    {
        show_error_message(this, "打开媒体文件失败");
    }
}

bool main_window::finish_open(const QString &playlist_id, int row, bool allow_resume, QSettings &settings, playback_resources resources)
{
    const QString path = playlist_store_.playlist_by_id(playlist_id)->paths[row];
    const bool started = start_play(path, settings, std::move(resources));
    if (started)
    {
        current_media_path_ = path;
        current_playback_playlist_id_ = playlist_id;
        current_playback_row_ = row;
        set_media_title(QFileInfo(path).fileName());
        update_media_info_overlay();
    }
    refresh_playlist_view();
    reveal_playlist_row(playlist_id, row);
    update_playlist_buttons();
    write_playlist_state(settings, started);
    if (started)
    {
        restore_playback_progress(allow_resume);
    }
    return started;
}

void main_window::update_playlist_buttons()
{
    const auto [playlist_id, row] = current_playlist_position();
    const playlist_entry *entry = playlist_store_.playlist_by_id(playlist_id);
    btn_backward_->setEnabled(entry != nullptr && navigator_.previous_row(entry->paths, row) >= 0);
    btn_forward_->setEnabled(entry != nullptr && navigator_.has_next(entry->paths, row));
    status_timer_->start();

    const bool open = is_playlist_open();
    btn_playlist_->setChecked(open);
    btn_playlist_->setToolTip(open ? "隐藏播放列表" : "显示播放列表");
}

bool main_window::is_playlist_open() const
{
    return fullscreen_controls_ != nullptr ? fullscreen_controls_->drawer_open() : !playlist_panel_->isHidden();
}

void main_window::apply_playlist_width()
{
    // 窗口变窄时列表可能被压缩，按记住的宽度重新分配，变宽后即可恢复。
    const int available = content_splitter_->width() - content_splitter_->handleWidth();
    const int width = std::clamp(playlist_width_, k_minimum_playlist_width, std::max(k_minimum_playlist_width, available - k_minimum_video_width));
    content_splitter_->setSizes({available - width, width});
}

bool main_window::continue_playback()
{
    const QString playlist_id = current_playback_playlist_id_;
    const playlist_entry *entry = playlist_store_.playlist_by_id(playlist_id);
    if (entry == nullptr)
    {
        return false;
    }

    const int finished_row = current_playback_row_;
    int row = navigator_.following_row(entry->paths, finished_row);
    if (row < 0)
    {
        return false;
    }
    int failures = 0;
    while (row >= 0 && failures < k_open_failure_limit)
    {
        LOG_INFO("playback reached end continuing to row {}", row);
        if (row == finished_row && session_ != nullptr)
        {
            // 重复同一个文件只需跳回开头，保留已选的音轨和字幕。
            request_seek(0.0);
            return true;
        }
        if (start_playlist_item(playlist_id, row, open_mode::automatic))
        {
            return true;
        }
        ++failures;
        const int next = navigator_.following_row(entry->paths, row);
        row = next != row ? next : -1;
    }

    show_error_message(this, QString("后续 %1 个媒体文件均无法打开，已停止播放").arg(failures));
    return true;
}

void main_window::finish_playback()
{
    // 终点设在片尾时，播完先于到达终点。
    if (is_looping())
    {
        request_seek(*loop_start_);
        return;
    }
    if (continue_playback())
    {
        return;
    }

    LOG_INFO("playback reached end resetting ui");
    const double end_time = session_->position();
    stop_play();
    update_seek_display(duration_ > 0.0 ? std::clamp(end_time, 0.0, duration_) : end_time);
}

void main_window::stop_play()
{
    cancel_open();
    QSettings settings = open_settings();
    if (close_session(settings))
    {
        refresh_playlist_view();
        update_playlist_buttons();
    }
}

bool main_window::close_session(QSettings &settings, playback_resources *next)
{
    if (session_ == nullptr)
    {
        return false;
    }

    update_playback_progress(&settings);
    drag_preview_timer_->stop();
    drag_preview_.reset();
    seek_commit_timer_->stop();
    if (next)
    {
        *next = session_->release_resources();
    }
    session_.reset();
    set_loop(std::nullopt, std::nullopt);
    thumbnails_.reset();
    update_chapter_menu();
    update_audio_menu();
    choose_subtitle(settings);
    update_subtitle_menu();
    update_subtitle();

    paused_ = false;
    pending_seek_target_.reset();
    last_saved_progress_second_ = 0;
    current_media_path_.clear();
    current_playback_playlist_id_.clear();
    current_playback_row_ = -1;

    video_widget_->clear();
    slider_seek_->setEnabled(false);
    set_media_title(QString());
    update_play_button();
    update_placeholders();
    update_fullscreen_action();
    update_media_info_overlay();
    return true;
}

bool main_window::start_play(const QString &path, const QSettings &settings, playback_resources resources)
{
    const auto file = path.toStdString();
    const bool hardware = hardware_decode_action_->isChecked();
    auto session = std::move(prepared_session_);
    if (!session || !session->prepared_for(file, hardware))
    {
        session = std::make_unique<playback_session>();
    }
    if (!session->open(file,
                       {hardware,
                        playback_rate_,
                        volume_meter_->value(),
                        load_track_choice(settings, k_audio_track_key),
                        deinterlace_action_->isChecked(),
                        cuda_texture::supported()},
                       std::move(resources)))
    {
        LOG_ERROR("failed to start play for {}", path.toStdString());
        duration_ = 0.0;
        update_seek_display(0.0);
        return false;
    }

    session_ = std::move(session);
    connect(video_widget_, &video_widget::cuda_output_failed, session_.get(), &playback_session::use_host_frames);
    connect(session_.get(), &playback_session::frame_ready, this, &main_window::on_video_frame_ready);
    connect(session_.get(), &playback_session::seek_finished, this, &main_window::on_seek_finished);

    const demuxer &media = session_->media();
    if (session_->has_video())
    {
        video_widget_->set_stream_display(media.rotation(media.video_index()), media.sample_aspect_ratio(media.video_index()));
    }
    if (has_moving_picture() && media.duration() > 0.0)
    {
        const int index = media.video_index();
        const QSize box = k_preview_size * devicePixelRatioF();
        thumbnails_ = std::make_unique<thumbnail_reader>(
            thumbnail_reader::source{path.toStdString(), index, media.rotation(index), media.sample_aspect_ratio(index)}, box);
        connect(thumbnails_.get(), &thumbnail_reader::ready, slider_seek_, &seek_slider::set_preview);
    }
    update_audio_menu();
    choose_subtitle(settings);
    update_subtitle_menu();
    duration_ = media.duration();
    slider_seek_->setRange(0, static_cast<int>(duration_));
    slider_seek_->setEnabled(true);
    update_chapter_menu();
    update_seek_display(0.0);
    update_play_button();
    update_placeholders();
    update_fullscreen_action();
    update_playback_timers();
    // 用键盘触发播放时保留按钮焦点。
    if (qobject_cast<QAbstractButton *>(QApplication::focusWidget()) == nullptr)
    {
        setFocus();
    }
    return true;
}
