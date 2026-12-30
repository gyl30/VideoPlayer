#include <QAction>
#include <QApplication>
#include <QDir>
#include <QDragEnterEvent>
#include <QDragMoveEvent>
#include <QDropEvent>
#include <QFile>
#include <QFileDialog>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMessageBox>
#include <QMimeData>
#include <QPushButton>
#include <QScrollBar>
#include <QSettings>
#include <QSlider>
#include <QTemporaryDir>
#include <QTreeWidget>
#include <QUrl>
#include <QtTest>
#include <cstdlib>
#include <cstring>
#include <memory>
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "playlist_management_dialog.h"
#include "playlist_name_dialog.h"
#include "playlist_store.h"

class playlist_ui_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void volume_shortcut_changes_output();
    void next_moves_past_broken_file();
    void sequential_playback_skips_broken_files();
    void sequential_playback_gives_up_once_data();
    void sequential_playback_gives_up_once();
    void repeat_one_restarts_in_place();
    void repeat_all_returns_to_first();
    void play_order_is_remembered();
    void passing_by_keeps_saved_progress();
    void continued_playback_replaces_saved_progress();
    void appending_enables_next();
    void appending_keeps_scroll_position_data();
    void appending_keeps_scroll_position();
    void starting_reveals_playing_item();
    void progress_is_saved_sparingly();
    void pausing_saves_progress();
    void repeated_remote_seeks_keep_last_position();
    void drag_hover_does_not_scan();
    void drop_adds_directory_contents();
    void open_selected_files();
    void open_tracks_persists_selection_and_history();
    void open_current_folder();
    void cancel_open_media();
    void fullscreen_requires_video_data();
    void fullscreen_requires_video();
    void fullscreen_can_always_exit();
    void audio_shows_placeholder();
    void audio_has_own_icon();
    void manage_transfers_and_save();
    void manage_single_playlist_and_cancel();
    void legacy_progress_data();
    void legacy_progress();
    void finishing_clears_legacy_progress();

   private:
    [[nodiscard]] QString broken_file(int index) const;
    [[nodiscard]] static QString legacy_key(const QString &path);
    static QString set_playlist(const QStringList &paths);
    void open_window();
    void play_selected();
    void trigger(const char *slot);
    void seek_to(int second);
    [[nodiscard]] bool hover(const QString &path);
    void drop(const QString &path);
    [[nodiscard]] bool is_playing(const QString &path) const;
    [[nodiscard]] QSlider *slider() const { return window_->findChild<QSlider *>("seekSlider"); }
    [[nodiscard]] QPushButton *button(const QString &tool_tip) const;
    [[nodiscard]] QAction *action(const QString &text) const;

    QTemporaryDir directory_;
    QString short_path_;
    QString long_path_;
    QString other_path_;
    QString video_path_;
    std::unique_ptr<main_window> window_;
    QTimer dialog_closer_;
    int dialog_count_ = 0;
};

void playlist_ui_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");

    short_path_ = directory_.filePath("short.wav");
    long_path_ = directory_.filePath("long.wav");
    other_path_ = directory_.filePath("other.wav");
    video_path_ = directory_.filePath("video.mkv");
    const QList<QStringList> commands = {
        {"-f", "lavfi", "-i", "sine=duration=1", short_path_},
        {"-f", "lavfi", "-i", "sine=duration=60", long_path_},
        {"-f", "lavfi", "-i", "testsrc2=size=64x48:rate=10:duration=10", "-c:v", "mpeg4", video_path_},
    };
    for (const QStringList &command : commands)
    {
        media_fixture::run_ffmpeg(command);
    }
    QVERIFY(QFile::copy(long_path_, other_path_));

    for (int index = 0; index < 40; ++index)
    {
        QFile file(broken_file(index));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.write("not a media file");
    }

    dialog_closer_.setInterval(10);
    connect(&dialog_closer_,
            &QTimer::timeout,
            this,
            [this]()
            {
                if (auto *dialog = qobject_cast<QMessageBox *>(QApplication::activeModalWidget()))
                {
                    ++dialog_count_;
                    dialog->accept();
                }
            });
    dialog_closer_.start();
}

void playlist_ui_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    dialog_count_ = 0;
}

void playlist_ui_tests::cleanup() { window_.reset(); }

QString playlist_ui_tests::broken_file(int index) const { return directory_.filePath(QString("broken%1.mp4").arg(index)); }

QString playlist_ui_tests::legacy_key(const QString &path)
{
    return "playback/positions/" + QString::fromLatin1(QUrl::toPercentEncoding(path));
}

QString playlist_ui_tests::set_playlist(const QStringList &paths)
{
    playlist_store store;
    store.ensure_default_playlist();
    store.add_paths(store.active_playlist_id(), paths);
    QSettings settings("gyl30", "VideoPlayer");
    store.save(settings);
    return store.active_playlist_id();
}

void playlist_ui_tests::open_window()
{
    window_ = std::make_unique<main_window>();
    window_->show();
    window_->activateWindow();
    QVERIFY(QTest::qWaitForWindowActive(window_.get()));
    window_->setFocus();
}

void playlist_ui_tests::trigger(const char *slot) { QVERIFY(QMetaObject::invokeMethod(window_.get(), slot, Qt::DirectConnection)); }

void playlist_ui_tests::play_selected() { trigger("on_toggle_pause"); }

void playlist_ui_tests::seek_to(int second)
{
    slider()->setValue(second);
    trigger("on_slider_released");
}

bool playlist_ui_tests::is_playing(const QString &path) const
{
    return slider()->isEnabled() && window_->windowTitle().startsWith(QFileInfo(path).fileName() + " ");
}

QPushButton *playlist_ui_tests::button(const QString &tool_tip) const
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

QAction *playlist_ui_tests::action(const QString &text) const
{
    for (auto *candidate : window_->findChildren<QAction *>())
    {
        if (candidate->text() == text)
        {
            return candidate;
        }
    }
    return nullptr;
}

bool playlist_ui_tests::hover(const QString &path)
{
    QMimeData data;
    data.setUrls({QUrl::fromLocalFile(path)});
    QDragEnterEvent enter(QPoint(5, 5), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    enter.ignore();
    QApplication::sendEvent(window_.get(), &enter);
    QDragMoveEvent move(QPoint(5, 5), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    move.ignore();
    QApplication::sendEvent(window_.get(), &move);
    QDragLeaveEvent leave;
    QApplication::sendEvent(window_.get(), &leave);
    return enter.isAccepted() && move.isAccepted();
}

void playlist_ui_tests::drop(const QString &path)
{
    QMimeData data;
    data.setUrls({QUrl::fromLocalFile(path)});
    // Qt 只把放下事件交给先前接受拖入的控件。
    QDragEnterEvent enter(QPoint(5, 5), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    QApplication::sendEvent(window_.get(), &enter);
    QDropEvent drop(QPointF(5, 5), Qt::CopyAction, &data, Qt::LeftButton, Qt::NoModifier);
    QApplication::sendEvent(window_.get(), &drop);
}

void playlist_ui_tests::volume_shortcut_changes_output()
{
    const QString output_path = directory_.filePath("output.raw");
    const QByteArray old_driver = qgetenv("SDL_AUDIODRIVER");
    qputenv("SDL_AUDIODRIVER", "disk");
    qputenv("SDL_DISKAUDIOFILE", output_path.toLocal8Bit());

    set_playlist({long_path_});
    open_window();
    play_selected();
    qputenv("SDL_AUDIODRIVER", old_driver);
    QVERIFY(is_playing(long_path_));

    // 声音直接写入文件，由此判断真实输出而不是界面数值。
    const auto output_is_silent = [&output_path]()
    {
        QFile file(output_path);
        if (!file.open(QIODevice::ReadOnly) || file.size() < 16384)
        {
            return false;
        }
        file.seek((file.size() - 8192) / 4 * 4);
        const QByteArray tail = file.readAll();
        return tail.count('\0') == tail.size();
    };
    QTRY_VERIFY_WITH_TIMEOUT(QFileInfo(output_path).size() >= 32768, 3000);
    QVERIFY(!output_is_silent());

    for (int i = 0; i < 20; ++i)
    {
        QTest::keyClick(window_.get(), Qt::Key_Down);
    }
    QTRY_VERIFY_WITH_TIMEOUT(output_is_silent(), 3000);

    QTest::keyClick(window_.get(), Qt::Key_Up);
    QTRY_VERIFY_WITH_TIMEOUT(!output_is_silent(), 3000);

    const auto loudest = [&output_path]()
    {
        QFile file(output_path);
        if (!file.open(QIODevice::ReadOnly) || !file.seek((file.size() - 16384) / 4 * 4))
        {
            return 0;
        }
        const QByteArray tail = file.readAll();
        const auto *samples = reinterpret_cast<const qint16 *>(tail.constData());
        return static_cast<int>(*std::max_element(samples, samples + tail.size() / 2));
    };
    window_->set_volume(100);
    QTest::qWait(500);
    const int normal = loudest();
    QVERIFY(normal > 1000);
    for (int i = 0; i < 20; ++i)
    {
        QTest::keyClick(window_.get(), Qt::Key_Up);
    }
    QCOMPARE(window_->status().volume, 150);
    QTest::qWait(500);
    // 放大到 1.5 的三次方倍，但不会超出满幅。
    const double expected = std::min(normal * 3.375, 32767.0);
    QVERIFY2(loudest() > expected * 0.8 && loudest() <= 32767, qPrintable(QString("%1 %2").arg(normal).arg(loudest())));
}

void playlist_ui_tests::next_moves_past_broken_file()
{
    set_playlist({long_path_, broken_file(0), other_path_});
    open_window();
    play_selected();
    QVERIFY(is_playing(long_path_));

    QPushButton *next = button("播放下一个");
    QVERIFY(next != nullptr);
    next->click();
    QCOMPARE(dialog_count_, 1);
    QVERIFY(!slider()->isEnabled());

    QVERIFY(next->isEnabled());
    next->click();
    QVERIFY(is_playing(other_path_));
    QCOMPARE(dialog_count_, 1);
}

void playlist_ui_tests::sequential_playback_skips_broken_files()
{
    set_playlist({short_path_, broken_file(0), broken_file(1), broken_file(2), long_path_});
    open_window();
    QTest::keyClick(window_.get(), Qt::Key_L, Qt::ControlModifier);
    play_selected();
    QVERIFY(is_playing(short_path_));
    QTRY_VERIFY_WITH_TIMEOUT(is_playing(long_path_), 4000);
    QCOMPARE(dialog_count_, 0);
}

void playlist_ui_tests::sequential_playback_gives_up_once_data()
{
    QTest::addColumn<int>("broken_count");
    QTest::newRow("到达列表末尾") << 3;
    QTest::newRow("连续失败过多") << 40;
}

void playlist_ui_tests::sequential_playback_gives_up_once()
{
    QFETCH(int, broken_count);
    QStringList paths = {short_path_};
    for (int index = 0; index < broken_count; ++index)
    {
        paths.append(broken_file(index));
    }
    if (broken_count == 40)
    {
        paths.append(long_path_);
    }
    set_playlist(paths);
    open_window();
    QTest::keyClick(window_.get(), Qt::Key_L, Qt::ControlModifier);
    play_selected();
    QTRY_VERIFY_WITH_TIMEOUT(!slider()->isEnabled(), 4000);
    QTRY_COMPARE(dialog_count_, 1);
    QTest::qWait(300);
    QCOMPARE(dialog_count_, 1);
    QVERIFY(!slider()->isEnabled());

    // 当前行应停在最后尝试的文件上，而不是退回已播放完的文件。
    QCOMPARE(button("播放下一个")->isEnabled(), broken_count == 40);
    QVERIFY(button("播放上一个")->isEnabled());
}

void playlist_ui_tests::repeat_one_restarts_in_place()
{
    set_playlist({short_path_, long_path_});
    open_window();
    window_->set_play_order(play_order::repeat_one);
    play_selected();
    QSignalSpy restarted(window_.get(), &main_window::seeked);
    QTRY_VERIFY_WITH_TIMEOUT(restarted.size() >= 2, 6000);
    QCOMPARE(restarted.last().first().toDouble(), 0.0);
    QVERIFY(is_playing(short_path_));
}

void playlist_ui_tests::repeat_all_returns_to_first()
{
    set_playlist({long_path_, broken_file(0), short_path_, broken_file(1)});
    open_window();
    window_->set_play_order(play_order::repeat_all);
    window_->open_media({QUrl::fromLocalFile(short_path_)});
    QVERIFY(is_playing(short_path_));
    QVERIFY(button("播放下一个")->isEnabled());
    QTRY_VERIFY_WITH_TIMEOUT(is_playing(long_path_), 4000);
    QVERIFY(button("播放上一个")->isEnabled());
    QCOMPARE(dialog_count_, 0);
}

void playlist_ui_tests::play_order_is_remembered()
{
    open_window();
    QCOMPARE(window_->status().order, play_order::single);
    window_->set_play_order(play_order::shuffle);
    window_.reset();
    open_window();
    QCOMPARE(window_->status().order, play_order::shuffle);
    window_.reset();
    QSettings("gyl30", "VideoPlayer").setValue("playback/order", 99);
    open_window();
    QCOMPARE(window_->status().order, play_order::single);
}

void playlist_ui_tests::passing_by_keeps_saved_progress()
{
    set_playlist({short_path_, long_path_, other_path_});
    open_window();
    play_selected();
    trigger("on_play_next");
    seek_to(20);
    trigger("on_stop_pressed");

    trigger("on_play_previous");
    trigger("on_play_next");
    QVERIFY(is_playing(long_path_));
    QCOMPARE(slider()->value(), 0);
    QTest::qWait(1500);
    QVERIFY(slider()->value() < 10);
    trigger("on_play_next");
    trigger("on_play_previous");
    QVERIFY(is_playing(long_path_));
    trigger("on_stop_pressed");

    play_selected();
    QVERIFY(is_playing(long_path_));
    QVERIFY2(slider()->value() >= 20, qPrintable(QString::number(slider()->value())));
}

void playlist_ui_tests::continued_playback_replaces_saved_progress()
{
    set_playlist({short_path_, long_path_});
    open_window();
    play_selected();
    trigger("on_play_next");
    seek_to(20);
    trigger("on_stop_pressed");

    trigger("on_play_previous");
    trigger("on_play_next");
    seek_to(15);
    trigger("on_stop_pressed");

    play_selected();
    QVERIFY(is_playing(long_path_));
    QCOMPARE(slider()->value(), 15);
}

void playlist_ui_tests::appending_enables_next()
{
    set_playlist({long_path_});
    open_window();
    play_selected();
    QPushButton *next = button("播放下一个");
    QVERIFY(!next->isEnabled());

    drop(other_path_);
    QTRY_VERIFY(next->isEnabled());
    next->click();
    QVERIFY(is_playing(other_path_));
}

void playlist_ui_tests::appending_keeps_scroll_position_data()
{
    QTest::addColumn<bool>("playing");
    QTest::newRow("播放中") << true;
    QTest::newRow("未播放") << false;
}

void playlist_ui_tests::appending_keeps_scroll_position()
{
    QFETCH(bool, playing);
    QStringList paths = {long_path_};
    for (int index = 0; index < 200; ++index)
    {
        paths.append(directory_.filePath(QString("missing%1.wav").arg(index)));
    }
    set_playlist(paths);
    open_window();
    trigger("on_toggle_playlist");
    if (playing)
    {
        play_selected();
        QVERIFY(is_playing(long_path_));
    }
    QTest::qWait(50);

    auto *scrollbar = window_->findChild<QTreeWidget *>()->verticalScrollBar();
    const int position = scrollbar->maximum() / 2;
    QVERIFY(position > 50);
    scrollbar->setValue(position);
    drop(other_path_);
    QTest::qWait(50);
    QCOMPARE(scrollbar->value(), position);
}

void playlist_ui_tests::starting_reveals_playing_item()
{
    QStringList paths;
    for (int index = 0; index < 100; ++index)
    {
        paths.append(directory_.filePath(QString("missing%1.wav").arg(index)));
    }
    paths += {long_path_, other_path_};
    const QString playlist_id = set_playlist(paths);
    QSettings("gyl30", "VideoPlayer").setValue(QString("playlists/%1/current_row").arg(playlist_id), 100);
    open_window();
    trigger("on_toggle_playlist");
    play_selected();
    QVERIFY(is_playing(long_path_));

    auto *view = window_->findChild<QTreeWidget *>();
    view->verticalScrollBar()->setValue(0);
    trigger("on_play_next");
    QVERIFY(is_playing(other_path_));
    QTest::qWait(50);
    QVERIFY(view->viewport()->rect().intersects(view->visualItemRect(view->topLevelItem(0)->child(101))));
}

void playlist_ui_tests::progress_is_saved_sparingly()
{
    set_playlist({long_path_});
    open_window();
    play_selected();
    QTest::qWait(500);
    const auto read_settings = []()
    {
        QFile file(QSettings("gyl30", "VideoPlayer").fileName());
        return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
    };
    const QByteArray before = read_settings();
    QVERIFY(!before.isEmpty());
    QTest::qWait(2500);
    QCOMPARE(read_settings(), before);
    QTRY_VERIFY_WITH_TIMEOUT(read_settings() != before, 5000);
}

void playlist_ui_tests::pausing_saves_progress()
{
    const QString playlist_id = set_playlist({long_path_});
    open_window();
    play_selected();
    const auto saved_second = [&]()
    {
        return QSettings("gyl30", "VideoPlayer")
            .value(QString("playback/by_playlist/%1/positions/%2").arg(playlist_id, QString::fromLatin1(QUrl::toPercentEncoding(long_path_))))
            .toInt();
    };
    seek_to(30);
    QCOMPARE(saved_second(), 30);
    QTRY_COMPARE_WITH_TIMEOUT(slider()->value(), 32, 5000);
    trigger("on_toggle_pause");
    QVERIFY2(saved_second() >= 32, qPrintable(QString::number(saved_second())));
    // 暂停时的小幅跳转也要保存，之后不会再有定时保存。
    seek_to(31);
    QCOMPARE(saved_second(), 31);
}

void playlist_ui_tests::repeated_remote_seeks_keep_last_position()
{
    const QString id = set_playlist({long_path_});
    open_window();
    play_selected();
    trigger("on_toggle_pause");
    const auto saved = [&]()
    {
        return QSettings("gyl30", "VideoPlayer")
            .value(QString("playback/by_playlist/%1/positions/%2").arg(id, QString::fromLatin1(QUrl::toPercentEncoding(long_path_))))
            .toInt();
    };
    QSignalSpy committed(window_.get(), &main_window::seeked);
    for (int target : {24, 39, 17})
    {
        committed.clear();
        window_->seek_to(target);
        QVERIFY(committed.wait(2000));
    }
    QTRY_COMPARE(saved(), 17);
    committed.clear();
    window_->seek_to(32);
    QVERIFY(committed.wait(2000));
    trigger("on_stop_pressed");
    QCOMPARE(saved(), 32);
}

void playlist_ui_tests::drag_hover_does_not_scan()
{
    open_window();
    const QString text_path = directory_.filePath("notes.txt");
    QFile text(text_path);
    QVERIFY(text.open(QIODevice::WriteOnly));
    QVERIFY(QDir(directory_.path()).mkpath("empty"));

    QVERIFY(hover(long_path_));
    QVERIFY(!hover(text_path));
    // 空目录也被接受，说明悬停阶段没有查看目录内容。
    QVERIFY(hover(directory_.filePath("empty")));
}

void playlist_ui_tests::drop_adds_directory_contents()
{
    QVERIFY(QDir(directory_.path()).mkpath("album/disc"));
    QVERIFY(QFile::copy(short_path_, directory_.filePath("album/disc/nested.wav")));
    QVERIFY(QFile::copy(directory_.filePath("broken0.mp4"), directory_.filePath("album/readme.txt")));

    open_window();
    drop(directory_.filePath("album"));
    auto *view = window_->findChild<QTreeWidget *>();
    QTRY_COMPARE(view->topLevelItem(0)->childCount(), 1);
    QCOMPARE(view->topLevelItem(0)->child(0)->text(0), QString("nested.wav"));
}

void playlist_ui_tests::open_selected_files()
{
    open_window();
    const auto buttons = window_->findChild<QWidget *>("emptyState")->findChildren<QPushButton *>();
    QCOMPARE(buttons.size(), 1);
    QCOMPARE(buttons.first()->text(), QString("打开媒体"));

    QTimer::singleShot(0, this, [this]()
    {
        auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget());
        QVERIFY(dialog);
        QTimer::singleShot(3000, dialog, &QDialog::reject);
        QCOMPARE(dialog->fileMode(), QFileDialog::ExistingFiles);
        dialog->setDirectory(directory_.path());
        auto *name = dialog->findChild<QLineEdit *>();
        QVERIFY(name);
        name->setText("\"long.wav\" \"other.wav\"");
        QTest::keyClick(name, Qt::Key_Return);
    });
    buttons.first()->click();
    QVERIFY(is_playing(long_path_));
    auto *list = window_->findChild<QTreeWidget *>()->topLevelItem(0);
    QCOMPARE(list->childCount(), 2);
    QCOMPARE(list->child(1)->text(0), QString("other.wav"));
}

void playlist_ui_tests::open_tracks_persists_selection_and_history()
{
    const QString id = set_playlist({long_path_});
    open_window();
    window_->open_media({QUrl::fromLocalFile(long_path_)});
    QVERIFY(is_playing(long_path_));
    const QString bad = broken_file(0);
    window_->open_media({QUrl::fromLocalFile(bad), QUrl::fromLocalFile(other_path_)});
    QTRY_COMPARE(dialog_count_, 1);

    QSettings settings("gyl30", "VideoPlayer");
    playlist_store saved;
    saved.load(settings);
    QCOMPARE(saved.active_playlist_id(), id);
    QCOMPARE(saved.current_row(id), 1);
    QCOMPARE(settings.value("history/order").toStringList(), QStringList{long_path_});
    trigger("on_play_next");
    QVERIFY(is_playing(other_path_));
    saved.load(settings);
    QCOMPARE(saved.current_row(id), 2);
    QCOMPARE(settings.value("history/order").toStringList(), QStringList({other_path_, long_path_}));
}

void playlist_ui_tests::open_current_folder()
{
    set_playlist({long_path_});
    open_window();
    play_selected();
    QTemporaryDir album;
    QVERIFY(album.isValid());
    QVERIFY(QDir(album.path()).mkpath("disc"));
    QVERIFY(QFile::copy(short_path_, album.filePath("disc/nested.wav")));
    QVERIFY(QFile::copy(short_path_, album.filePath("track.wav")));
    QVERIFY(QFile::copy(short_path_, album.filePath("notes.txt")));

    QTimer::singleShot(0, window_.get(), [path = album.path()]()
    {
        auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget());
        QVERIFY(dialog);
        QTimer::singleShot(3000, dialog, &QDialog::reject);
        dialog->setDirectory(path);
        dialog->selectFile("track.wav");
        auto *folder = dialog->findChild<QPushButton *>("openCurrentFolder");
        QVERIFY(folder);
        folder->click();
    });
    button("打开媒体")->click();
    QVERIFY(is_playing(long_path_));
    auto *view = window_->findChild<QTreeWidget *>();
    QVERIFY(view->isVisible());
    auto *list = view->topLevelItem(0);
    QCOMPARE(list->childCount(), 3);
    QCOMPARE(list->child(1)->text(0), QString("nested.wav"));
    QCOMPARE(list->child(2)->text(0), QString("track.wav"));
}

void playlist_ui_tests::cancel_open_media()
{
    set_playlist({long_path_});
    open_window();
    QTimer cancel;
    cancel.setSingleShot(true);
    cancel.callOnTimeout([]()
    {
        auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget());
        QVERIFY(dialog);
        dialog->reject();
    });
    cancel.start(0);
    QTest::keyClick(window_.get(), Qt::Key_O, Qt::ControlModifier);
    QVERIFY(!cancel.isActive());
    QVERIFY(!slider()->isEnabled());
    QCOMPARE(window_->findChild<QTreeWidget *>()->topLevelItem(0)->childCount(), 1);
}

void playlist_ui_tests::fullscreen_requires_video_data()
{
    QTest::addColumn<QString>("path");
    QTest::addColumn<bool>("audio_only");
    QTest::newRow("没有媒体") << QString() << false;
    QTest::newRow("纯音频文件") << long_path_ << false;
    QTest::newRow("仅音频模式") << video_path_ << true;
}

void playlist_ui_tests::fullscreen_requires_video()
{
    QFETCH(QString, path);
    QFETCH(bool, audio_only);
    set_playlist(path.isEmpty() ? QStringList{} : QStringList{path});
    open_window();
    if (audio_only)
    {
        action("仅音频")->trigger();
    }
    if (!path.isEmpty())
    {
        play_selected();
        QVERIFY(is_playing(path));
    }
    auto *fullscreen = action("全屏\tF11");
    QVERIFY(fullscreen && !fullscreen->isEnabled());
    for (const Qt::Key key : {Qt::Key_F, Qt::Key_F11})
    {
        QTest::keyClick(window_.get(), key);
        QVERIFY(window_->isVisible() && !window_->isFullScreen());
    }
}

void playlist_ui_tests::fullscreen_can_always_exit()
{
    set_playlist({video_path_});
    open_window();
    play_selected();
    QTest::keyClick(window_.get(), Qt::Key_F);
    QVERIFY(window_->isFullScreen());

    action("仅音频")->trigger();
    trigger("on_stop_pressed");
    QTRY_VERIFY(QApplication::activeWindow() != nullptr);
    QWidget *fullscreen = QApplication::activeWindow();
    QCOMPARE(fullscreen, window_.get());
    auto *exit = action("退出全屏\tF11");
    QVERIFY(exit && exit->isEnabled());
    QTest::keyClick(fullscreen, Qt::Key_F);
    QVERIFY(window_->isVisible() && !window_->isFullScreen());
}

void playlist_ui_tests::audio_shows_placeholder()
{
    const QString long_name = directory_.filePath(QString("很长的文件名").repeated(12) + ".wav");
    QVERIFY(QFile::copy(short_path_, long_name));
    set_playlist({long_path_, video_path_, long_name});
    open_window();
    auto *placeholder = window_->findChild<QWidget *>("audioPlaceholder");
    auto *title = placeholder->findChild<QLabel *>("placeholderTitle");
    QVERIFY(!placeholder->isVisible());

    play_selected();
    QVERIFY(is_playing(long_path_));
    QVERIFY(placeholder->isVisible());
    QCOMPARE(title->text(), QString("long.wav"));

    trigger("on_play_next");
    QVERIFY(is_playing(video_path_));
    QVERIFY(!placeholder->isVisible());
    action("仅音频")->trigger();
    QVERIFY(placeholder->isVisible());
    QCOMPARE(title->text(), QString("video.mkv"));
    action("仅音频")->trigger();
    QVERIFY(!placeholder->isVisible());

    trigger("on_play_next");
    QVERIFY(is_playing(long_name));
    window_->resize(window_->minimumSize());
    QTRY_VERIFY(title->text().contains(QChar(0x2026)));
    QVERIFY(title->fontMetrics().horizontalAdvance(title->text()) <= title->width());

    trigger("on_stop_pressed");
    QVERIFY(!placeholder->isVisible());
}

void playlist_ui_tests::audio_has_own_icon()
{
    set_playlist({long_path_, video_path_, other_path_});
    open_window();
    const QTreeWidgetItem *list = window_->findChild<QTreeWidget *>()->topLevelItem(0);
    const auto icon = [list](int row) { return list->child(row)->icon(0).pixmap(16, 16).toImage(); };
    QCOMPARE(icon(0), icon(2));
    QVERIFY(icon(0) != icon(1));
}

void playlist_ui_tests::legacy_progress_data()
{
    QTest::addColumn<bool>("recorded_zero");
    QTest::addColumn<int>("start");
    QTest::newRow("没有新记录") << false << 20;
    QTest::newRow("新记录为零") << true << 0;
}

void playlist_ui_tests::legacy_progress()
{
    QFETCH(bool, recorded_zero);
    QFETCH(int, start);
    const QString playlist_id = set_playlist({long_path_});
    {
        QSettings settings("gyl30", "VideoPlayer");
        settings.setValue(legacy_key(long_path_), 20);
        if (recorded_zero)
        {
            settings.setValue(QString("playback/by_playlist/%1/positions/%2")
                                  .arg(playlist_id, QString::fromLatin1(QUrl::toPercentEncoding(long_path_))),
                              0);
        }
    }
    open_window();
    play_selected();
    QVERIFY(is_playing(long_path_));
    QCOMPARE(slider()->value(), start);
}

void playlist_ui_tests::finishing_clears_legacy_progress()
{
    set_playlist({long_path_});
    QSettings("gyl30", "VideoPlayer").setValue(legacy_key(long_path_), 20);
    open_window();
    play_selected();
    QCOMPARE(slider()->value(), 20);
    seek_to(59);
    QTRY_VERIFY_WITH_TIMEOUT(!slider()->isEnabled(), 4000);

    play_selected();
    QVERIFY(is_playing(long_path_));
    QCOMPARE(slider()->value(), 0);
    QCOMPARE(QSettings("gyl30", "VideoPlayer").value(legacy_key(long_path_), 0).toInt(), 0);
}

void playlist_ui_tests::manage_transfers_and_save()
{
    playlist_store store;
    const QString target = store.create_playlist("收藏");
    const QString source = store.create_playlist("旅行");
    store.set_active_playlist(source);
    store.add_paths(source, {short_path_, video_path_});
    store.add_paths(target, {video_path_});
    playlist_management_dialog dialog(store);
    const auto find_button = [&dialog](const QString &text) -> QPushButton *
    {
        for (auto *button : dialog.findChildren<QPushButton *>())
        {
            if (button->text() == text)
            {
                return button;
            }
        }
        return nullptr;
    };
    auto *copy = find_button("复制");
    auto *move = find_button("移动");
    auto *save = find_button("保存更改");
    auto *all = find_button("全选");
    QVERIFY(copy && move && save && all);
    QVERIFY(!copy->isEnabled() && !move->isEnabled());
    all->click();
    QVERIFY(copy->isEnabled() && move->isEnabled());
    copy->click();
    const auto &draft = dialog.result_store();
    QCOMPARE(draft.playlist_by_id(source)->paths.size(), 2);
    QCOMPARE(draft.playlist_by_id(target)->paths, QStringList({video_path_, short_path_}));
    copy->click();
    QCOMPARE(draft.playlist_by_id(target)->paths.size(), 2);
    move->click();
    QVERIFY(draft.playlist_by_id(source)->paths.isEmpty());
    QCOMPARE(draft.playlist_by_id(target)->paths.size(), 2);
    QVERIFY(!move->isEnabled() && !copy->isEnabled());
    QCOMPARE(store.playlist_by_id(source)->paths.size(), 2);
    save->click();
    QCOMPARE(dialog.result(), QDialog::Accepted);
}

void playlist_ui_tests::manage_single_playlist_and_cancel()
{
    playlist_store store;
    const QString source = store.create_playlist("默认");
    store.add_paths(source, {short_path_});
    playlist_management_dialog dialog(store);
    dialog.show();
    auto *files = dialog.findChild<QListWidget *>();
    QVERIFY(files);
    files->selectAll();
    QPushButton *remove = nullptr;
    QPushButton *create = nullptr;
    for (auto *action : dialog.findChildren<QPushButton *>())
    {
        if (action->text() == "从列表移除")
        {
            remove = action;
        }
        if (action->text() == "新建列表")
        {
            create = action;
        }
        if (action->text() == "复制" || action->text() == "移动")
        {
            QVERIFY(!action->isEnabled());
        }
    }
    QVERIFY(remove && create && remove->isEnabled());
    QTimer::singleShot(0, &dialog, []() {
        auto *name = qobject_cast<playlist_name_dialog *>(QApplication::activeModalWidget());
        if (name != nullptr)
        {
            name->findChild<QLineEdit *>()->setText("新目标");
            name->accept();
        }
    });
    create->click();
    QCOMPARE(dialog.result_store().playlist_count(), 2);
    QVERIFY(remove->isEnabled());
    remove->click();
    QVERIFY(dialog.result_store().playlist_by_id(source)->paths.isEmpty());
    QTest::keyClick(&dialog, Qt::Key_Escape);
    QCOMPARE(dialog.result(), QDialog::Rejected);
    QCOMPARE(store.playlist_count(), 1);
    QCOMPARE(store.playlist_by_id(source)->paths, QStringList({short_path_}));
    QVERIFY(QFile::exists(short_path_));
}

QTEST_MAIN(playlist_ui_tests)
#include "playlist_ui_tests.moc"
