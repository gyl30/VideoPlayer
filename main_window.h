#ifndef MAIN_WINDOW_H
#define MAIN_WINDOW_H

#include <QCursor>
#include <QList>
#include <QMainWindow>
#include <QPoint>
#include <QPointer>
#include <QRect>
#include <QString>
#include <QStringList>
#include <QThreadPool>
#include <QUrl>
#include <memory>
#include <optional>
#include <utility>
#include "demuxer.h"
#include "play_order.h"
#include "player_status.h"
#include "playlist_store.h"

class QAction;
class QActionGroup;
class QFrame;
class QLabel;
class QMenu;
class QPushButton;
class QSettings;
class QSlider;
class QSplitter;
class QTimer;
class QTreeWidget;
class QTreeWidgetItem;
class audio_placeholder;
class empty_state;
class fullscreen_controls;
class media_frame;
class media_info_overlay;
class playback_session;
struct playback_resources;
class seek_slider;
class seek_preview;
class subtitle_overlay;
class thumbnail_reader;
class video_widget;
class volume_meter;
struct playback_history_item;

class main_window : public QMainWindow
{
    Q_OBJECT

   public:
    explicit main_window(QWidget *parent = nullptr, const QString &startup_file = {});
    ~main_window() override;

    // 激活窗口，把文件或目录加入当前播放列表并播放第一个。
    void open_media(const QList<QUrl> &urls);

    // 供桌面的媒体控制使用。有对话框打开时忽略切换和停止，避免对话框的操作对象中途消失。
    [[nodiscard]] player_status status();
    [[nodiscard]] double position() const;
    void execute(player_command command);
    void seek_to(double seconds);
    void set_volume(int percent);
    void set_playback_rate(double rate);
    void set_play_order(play_order order);

   signals:
    // 同一轮事件中的多次变化只通知一次，播放位置的推进不通知。
    void status_changed();
    // 播放位置发生了跳跃。
    void seeked(double position);
    void subtitle_delay_changed(int delay_ms);

   protected:
    void changeEvent(QEvent *event) override;
    void closeEvent(QCloseEvent *event) override;
    bool eventFilter(QObject *watched, QEvent *event) override;
    void paintEvent(QPaintEvent *event) override;
    void resizeEvent(QResizeEvent *event) override;

   private slots:
    void on_open_media();
    void on_create_playlist();
    void on_toggle_pause();
    void on_stop_pressed();
    void on_play_previous();
    void on_play_next();
    void on_slider_pressed();
    void on_slider_released();
    void on_volume_changed(int value);
    void on_toggle_fullscreen();
    void on_toggle_playlist();
    void on_save_screenshot();
    void on_playlist_item_activated(QTreeWidgetItem *item, int column);
    void on_audio_only_toggled(bool checked);
    void on_hardware_decode_toggled(bool checked);
    void on_update_ui();
    void on_title_scroll_tick();

   private:
    // 界面搭建
    void create_title_bar();
    void create_content_area();
    void create_video_area();
    void create_playlist_panel();
    void create_control_panel();
    QWidget *create_seek_row();
    QWidget *create_control_bar();
    void create_menus();
    void create_picture_menu();
    void follow_system_theme(bool dark);
    void change_theme(const QString &id);
    void apply_theme();
    // 按主题排列窗口按钮和标题。
    void arrange_title_bar();
    // 最大化和全屏时隐藏主题边框。
    void update_window_frame();
    void create_timers();
    void update_playback_timers();
    void install_playback_shortcuts();
    void setup_accessibility();
    void install_event_filters();

    // 窗口与全屏
    void toggle_window_maximized();
    void update_title_maximize_button();
    bool handle_title_bar_event(QEvent *event);
    bool handle_window_resize(QObject *watched, QEvent *event);
    Qt::Edges hit_test_resize_edges(const QPoint &global_pos) const;
    static Qt::CursorShape cursor_shape_for_edges(Qt::Edges edges);
    void set_resize_cursor(QWidget *widget, Qt::CursorShape shape);
    void clear_resize_cursor();
    void update_fullscreen_layout(bool fullscreen);
    void exit_video_fullscreen();
    void restore_persistent_state();
    void save_and_stop();

    // 控件状态
    bool handle_focused_button_key(QObject *watched, QEvent *event);
    bool handle_control_tool_tip(QObject *watched, const QEvent *event);
    void update_fullscreen_action();
    void update_play_button();
    void update_placeholders();
    void update_volume_icon(int value);
    void toggle_mute();
    void update_playback_rate_button();
    void show_shortcuts_help();
    [[nodiscard]] bool can_take_screenshot() const;
    void set_media_title(const QString &title);
    void update_media_title_text();
    void update_media_info_overlay();
    // 在光标旁显示操作结果。
    void show_hint(const QString &text);
    void set_always_on_top(bool enabled);

    // 音轨与字幕
    void update_audio_menu();
    void shift_audio(int milliseconds);
    void show_delay_hint(const QString &name, int milliseconds);
    void select_audio_track(int stream_index);
    void choose_subtitle(const QSettings &settings);
    void update_subtitle_menu();
    void on_load_subtitle();
    void load_subtitle_file(const QString &path);
    void shift_subtitle(int milliseconds);
    void set_subtitles_visible(bool visible);
    void toggle_subtitles();
    void update_subtitle();

    // 播放列表
    QString active_playlist_id() const;
    QString selected_media_target_playlist_id() const;
    std::pair<QString, int> find_in_playlists(const QString &path, const QString &preferred_playlist_id) const;
    void open_files_into_playlist(const QString &playlist_id, const QStringList &filenames, bool play_first = false);
    void refresh_playlist_view();
    void reveal_playlist_row(const QString &playlist_id, int row);
    void update_playlist_buttons();
    // 全屏时列表浮在画面上，暂时随控制栏隐藏也算打开。
    [[nodiscard]] bool is_playlist_open() const;
    void apply_playlist_width();
    void show_playlist_context_menu(const QPoint &position);
    void rename_playlist(const QString &playlist_id);
    void open_playlist_management_dialog();
    void apply_playlist_management_changes(const playlist_store &store);
    void save_playlist_state();
    void write_playlist_state(QSettings &settings, bool record_open);
    void set_playlist_scrollbar_visible(bool visible);
    void update_playlist_scrollbar(const QEvent *event);
    bool is_cursor_in_playlist_panel() const;
    bool is_playlist_region_object(const QObject *watched) const;
    bool is_drop_region_object(const QObject *watched) const;
    bool handle_file_drop(QObject *watched, QEvent *event);

    // 播放
    void play_opened_media(const QList<QUrl> &urls);
    void play_selected_playlist_item();
    void play_playlist_item(const QString &playlist_id, int row, bool allow_resume = true);
    enum class open_mode { manual, resume, automatic };
    bool start_playlist_item(const QString &playlist_id, int row, open_mode mode);
    bool finish_open(const QString &playlist_id, int row, bool allow_resume, QSettings &settings, playback_resources resources);
    void poll_open();
    void cancel_open();
    bool start_play(const QString &path, const QSettings &settings, playback_resources resources);
    bool close_session(QSettings &settings, playback_resources *next = nullptr);
    void stop_play();
    void finish_playback();
    // 按播放顺序接着播放，没有后续文件时返回 false。
    bool continue_playback();
    [[nodiscard]] bool has_video() const;
    // 不含音乐文件的封面。
    [[nodiscard]] bool has_moving_picture() const;
    // 正在播放的位置，停止时为当前列表记住的位置。
    std::pair<QString, int> current_playlist_position() const;
    void on_video_frame_ready(std::shared_ptr<media_frame> frame);

    // 逐帧、AB 循环与章节
    void step_frame(bool forward);
    void advance_loop_mark();
    void set_loop(std::optional<double> start, std::optional<double> end);
    [[nodiscard]] bool is_looping() const { return loop_start_.has_value() && loop_end_.has_value(); }
    void check_loop();
    void update_chapter_menu();
    [[nodiscard]] int current_chapter() const;
    void go_to_chapter(int index);
    void go_to_adjacent_chapter(bool forward);

    // 跳转与进度
    void do_seek_relative(double seconds);
    enum class seek_mode
    {
        immediate,
        slider,
        deferred,
        remote,
        previous_frame
    };
    [[nodiscard]] bool can_preview(double target) const;
    void request_seek(double target, seek_mode mode = seek_mode::immediate);
    void execute_seek(seek_mode mode);
    void on_seek_finished(bool success, double position);
    [[nodiscard]] double bounded_seek_target(double target) const;
    void update_time_label(double position);
    void update_seek_display(double position);
    void save_current_playback_progress();
    void update_playback_progress(QSettings *immediate, bool after_seek = false);
    void restore_playback_progress(bool allow_resume);
    void show_recent_history_menu();
    void play_history_item(const playback_history_item &item);

   private:
    QWidget *title_bar_ = nullptr;
    QWidget *title_drag_area_ = nullptr;
    QLabel *app_badge_ = nullptr;
    QLabel *app_title_ = nullptr;
    QLabel *lbl_media_title_ = nullptr;
    QWidget *title_button_box_ = nullptr;
    QPushButton *btn_title_minimize_ = nullptr;
    QPushButton *btn_title_maximize_ = nullptr;
    QPushButton *btn_title_close_ = nullptr;

    QSplitter *content_splitter_ = nullptr;
    QFrame *video_frame_ = nullptr;
    video_widget *video_widget_ = nullptr;
    subtitle_overlay *subtitle_overlay_ = nullptr;
    media_info_overlay *media_info_overlay_ = nullptr;
    empty_state *empty_state_ = nullptr;
    audio_placeholder *audio_placeholder_ = nullptr;

    // 仅在全屏期间管理浮动控制栏和播放列表。
    std::unique_ptr<fullscreen_controls> fullscreen_controls_;

    QFrame *playlist_panel_ = nullptr;
    QTreeWidget *playlist_view_ = nullptr;

    QWidget *control_panel_ = nullptr;
    seek_slider *slider_seek_ = nullptr;
    QLabel *lbl_time_ = nullptr;
    QLabel *lbl_duration_ = nullptr;
    QPushButton *btn_playback_rate_ = nullptr;
    QPushButton *btn_mute_ = nullptr;
    volume_meter *volume_meter_ = nullptr;
    QPushButton *btn_backward_ = nullptr;
    QPushButton *btn_play_pause_ = nullptr;
    QPushButton *btn_forward_ = nullptr;
    QPushButton *btn_playlist_ = nullptr;

    QMenu *playback_rate_menu_ = nullptr;
    QMenu *recent_history_menu_ = nullptr;
    QMenu *playback_menu_ = nullptr;
    QAction *fullscreen_action_ = nullptr;
    QMenu *picture_menu_ = nullptr;
    QMenu *chapter_menu_ = nullptr;
    QActionGroup *chapter_group_ = nullptr;
    QAction *loop_action_ = nullptr;
    QAction *on_top_action_ = nullptr;
    // 随音轨菜单重建，不可调整时为空。
    QPointer<QAction> audio_delay_reset_;
    QAction *deinterlace_action_ = nullptr;
    QMenu *audio_menu_ = nullptr;
    QActionGroup *audio_group_ = nullptr;
    QMenu *subtitle_menu_ = nullptr;
    QActionGroup *subtitle_group_ = nullptr;
    QActionGroup *theme_group_ = nullptr;
    QActionGroup *play_order_group_ = nullptr;
    QAction *screenshot_action_ = nullptr;
    QAction *media_info_action_ = nullptr;
    QAction *hardware_decode_action_ = nullptr;

    QTimer *ui_timer_ = nullptr;
    QTimer *status_timer_ = nullptr;
    QTimer *subtitle_timer_ = nullptr;
    QTimer *loop_timer_ = nullptr;
    QTimer *drag_preview_timer_ = nullptr;
    QTimer *seek_commit_timer_ = nullptr;
    QTimer *progress_save_timer_ = nullptr;
    QTimer *volume_save_timer_ = nullptr;
    QTimer *title_scroll_timer_ = nullptr;
    QTimer *playlist_scrollbar_hide_timer_ = nullptr;

    bool dragging_title_bar_ = false;
    QPoint drag_start_global_pos_;
    QPoint drag_start_window_pos_;
    int drag_press_window_x_ = 0;
    bool fullscreen_restore_maximized_ = false;
    bool fullscreen_restore_playlist_ = false;
    // 光标靠近窗口边缘时临时改过光标的控件，以及它原来自带的光标。
    QPointer<QWidget> resize_cursor_widget_;
    std::optional<QCursor> resize_cursor_backup_;
    QString media_title_full_text_;
    int media_title_scroll_offset_ = 0;
    bool playlist_scrollbar_visible_ = false;
    int playlist_width_ = 0;

    playlist_store playlist_store_;
    play_navigator navigator_;
    int volume_before_mute_ = 0;
    double playback_rate_ = 1.0;
    bool audio_only_mode_ = false;
    bool subtitles_visible_ = true;
    // 当前媒体选用的字幕，没有字幕时为 -1。
    int subtitle_index_ = -1;
    // 正数为推后显示，只对当前媒体有效。
    int subtitle_delay_ms_ = 0;
    int audio_delay_ms_ = 0;

    struct pending_open;
    std::unique_ptr<pending_open> pending_open_;
    std::unique_ptr<playback_session> prepared_session_;
    // 为空表示没有在播放。
    std::unique_ptr<playback_session> session_;
    // 有画面且时长已知时才有。
    std::unique_ptr<thumbnail_reader> thumbnails_;
    bool paused_ = false;
    double duration_ = 0.0;
    struct drag_preview
    {
        int second;
        std::shared_ptr<seek_preview> frames;
    };
    std::optional<drag_preview> drag_preview_;
    std::optional<double> pending_seek_target_;
    std::optional<double> loop_start_;
    std::optional<double> loop_end_;
    QList<media_chapter> chapters_;
    QString current_media_path_;
    QString current_playback_playlist_id_;
    int current_playback_row_ = -1;
    QThreadPool progress_writer_;
    bool closed_ = false;
    int last_saved_progress_second_ = 0;
    bool keep_saved_progress_ = false;
};

#endif
