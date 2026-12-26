#include <QtTest>
#include <QAction>
#include <QLabel>
#include <QMenu>
#include <QMessageBox>
#include <QPushButton>
#include <QSettings>
#include <QTemporaryDir>
#include "icon_loader.h"
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "message_dialog.h"
#include "theme.h"
#include "volumemeter.h"

class appearance_tests : public QObject
{
    Q_OBJECT

   private slots:
    void initTestCase();
    void init();
    void cleanup();
    void mute_button_restores_volume();
    void low_volume_is_visible();
    void click_sets_volume();
    void disabled_button_is_dimmed();
    void play_button_is_largest();
    void menus_open_above_control_bar_data();
    void menus_open_above_control_bar();
    void error_dialog_matches_theme();
    void confirm_dialog_shows_full_text();
    void theme_switches_immediately();
    void theme_is_remembered();
    void selected_icon_is_readable();
    void xp_frame_hides_when_maximized();
    void message_dialog_has_title_bar_data();
    void message_dialog_has_title_bar();
    void dialog_follows_title_bar();
    void volume_handle_is_visible_data();
    void volume_handle_is_visible();
    void macos_buttons_on_left();
    void icons_follow_theme();
    void control_bar_is_stable_data();
    void control_bar_is_stable();

   private:
    [[nodiscard]] QPushButton *button(const QString &tool_tip) const;
    void choose_theme(const QString &name);
    [[nodiscard]] volume_meter *volume() const { return window_->findChild<volume_meter *>("volumeMeter"); }

    QTemporaryDir directory_;
    std::unique_ptr<main_window> window_;
};

namespace
{
int brightest_pixel(QWidget *widget)
{
    const QImage image = widget->grab().toImage();
    int brightest = 0;
    for (int y = 0; y < image.height(); ++y)
    {
        for (int x = 0; x < image.width(); ++x)
        {
            brightest = std::max(brightest, qGray(image.pixel(x, y)));
        }
    }
    return brightest;
}
}    // namespace

void appearance_tests::initTestCase()
{
    QVERIFY(media_fixture::isolate_settings(directory_));
    set_level("err");
}

void appearance_tests::init()
{
    QSettings("gyl30", "VideoPlayer").clear();
    window_ = std::make_unique<main_window>();
    window_->show();
    QVERIFY(QTest::qWaitForWindowExposed(window_.get()));
}

void appearance_tests::cleanup() { window_.reset(); }

QPushButton *appearance_tests::button(const QString &tool_tip) const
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

void appearance_tests::mute_button_restores_volume()
{
    volume()->change_value(35);
    QPushButton *mute = button("静音");
    QVERIFY(mute != nullptr);
    const QImage audible = mute->grab().toImage();
    mute->click();
    QCOMPARE(volume()->value(), 0);
    QCOMPARE(mute->toolTip(), QString("取消静音"));
    QVERIFY(mute->grab().toImage() != audible);
    mute->click();
    QCOMPARE(volume()->value(), 35);
    for (int level = 1; level <= 150; ++level)
    {
        volume()->change_value(level);
        mute->click();
        QCOMPARE(volume()->value(), 0);
        mute->click();
        QCOMPARE(volume()->value(), level);
    }
}

void appearance_tests::low_volume_is_visible()
{
    volume()->change_value(0);
    const QImage muted = volume()->grab().toImage();
    volume()->change_value(5);
    QVERIFY(volume()->grab().toImage() != muted);
}

void appearance_tests::click_sets_volume()
{
    const int middle = volume()->height() / 2;
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(volume()->width() - 1, middle));
    QCOMPARE(volume()->value(), 100);
    // 放大只能用滚轮或按键，点击最右端仍是满格。
    const QImage full = volume()->grab().toImage();
    volume()->change_value(130);
    QCOMPARE(volume()->value(), 130);
    QVERIFY(volume()->grab().toImage() != full);
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(volume()->width() - 1, middle));
    QCOMPARE(volume()->value(), 100);
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(volume()->width() / 2, middle));
    QVERIFY2(std::abs(volume()->value() - 50) <= 1, qPrintable(QString::number(volume()->value())));
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(0, middle));
    QCOMPARE(volume()->value(), 0);
}

void appearance_tests::disabled_button_is_dimmed()
{
    QPushButton *next = button("播放下一个");
    QVERIFY(next != nullptr);
    next->setEnabled(true);
    const int enabled = brightest_pixel(next);
    next->setEnabled(false);
    QVERIFY2(brightest_pixel(next) < enabled / 2, qPrintable(QString("可用 %1 禁用 %2").arg(enabled).arg(brightest_pixel(next))));
}

void appearance_tests::play_button_is_largest()
{
    const QPushButton *play = button("播放/暂停");
    const QPushButton *stop = button("停止");
    QVERIFY(play != nullptr && stop != nullptr);
    QVERIFY(play->width() > stop->width() && play->height() > stop->height());
}

void appearance_tests::menus_open_above_control_bar_data()
{
    QTest::addColumn<QString>("tool_tip");
    QTest::newRow("打开媒体") << "打开媒体";
    QTest::newRow("播放速度") << "播放速度：1x";
}

void appearance_tests::menus_open_above_control_bar()
{
    QFETCH(QString, tool_tip);
    // 窗口贴近屏幕底部时最容易遮挡。
    const QRect screen = window_->screen()->availableGeometry();
    window_->resize(960, 480);
    window_->move(0, screen.bottom() - window_->height() + 1);
    QPushButton *source = button(tool_tip);
    QVERIFY(source != nullptr);
    source->click();
    auto *menu = qobject_cast<QMenu *>(QApplication::activePopupWidget());
    QVERIFY(menu != nullptr);
    const int menu_bottom = menu->geometry().bottom();
    menu->close();
    QVERIFY(menu_bottom < source->mapToGlobal(QPoint(0, 0)).y());
}

void appearance_tests::error_dialog_matches_theme()
{
    QString text;
    int background = 255;
    QColor accept_color;
    QTimer::singleShot(200,
                       this,
                       [&]()
                       {
                           auto *dialog = qobject_cast<QMessageBox *>(QApplication::activeModalWidget());
                           if (dialog == nullptr)
                           {
                               return;
                           }
                           QAbstractButton *accept = dialog->button(QMessageBox::Ok);
                           text = accept->text();
                           accept_color = accept->grab().toImage().pixelColor(accept->width() / 2, 4);
                           background = qGray(dialog->grab().toImage().pixel(4, 4));
                           dialog->accept();
                       });
    window_->open_media({QUrl::fromLocalFile(directory_.filePath("missing.mp4"))});
    QCOMPARE(text, QString("确定"));
    QVERIFY(background < 64);
    QCOMPARE(accept_color, QColor("#07c160"));
}

void appearance_tests::confirm_dialog_shows_full_text()
{
    bool complete = false;
    QTimer::singleShot(200,
                       this,
                       [&]()
                       {
                           QWidget *dialog = QApplication::activeModalWidget();
                           const auto *label = dialog->findChild<QLabel *>("qt_msgbox_label");
                           complete = label->wordWrap() ? label->height() >= label->heightForWidth(label->width()) : label->width() >= label->sizeHint().width();
                           dialog->close();
                       });
    QVERIFY(!confirm_action(window_.get(), "/home/user/图片/一个很长的截图文件名称.png 已存在，是否覆盖？", "覆盖"));
    QVERIFY(complete);
}

void appearance_tests::choose_theme(const QString &name)
{
    for (auto *action : window_->findChildren<QAction *>())
    {
        if (action->text() == name)
        {
            action->trigger();
            QVERIFY(action->isChecked());
            return;
        }
    }
    QFAIL(qPrintable(name));
}

void appearance_tests::theme_switches_immediately()
{
    auto *panel = window_->findChild<QWidget *>("controlPanel");
    const auto background = [panel]() { return panel->grab().toImage().pixelColor(4, 60); };
    const QImage dark = window_->grab().toImage();
    const QImage more = button("更多")->grab().toImage();
    QCOMPARE(background(), QColor("#1f1f1f"));

    choose_theme("Windows XP");
    QCOMPARE(background(), QColor("#ece9d8"));
    // 图标已创建，也应换成新主题的颜色。
    QVERIFY(button("更多")->grab().toImage() != more);

    choose_theme("普通模式");
    QCOMPARE(background(), QColor("#ffffff"));
    QVERIFY(button("更多")->grab().toImage() != more);

    choose_theme("夜间模式");
    QCoreApplication::processEvents();
    QCOMPARE(window_->grab().toImage(), dark);
}

void appearance_tests::theme_is_remembered()
{
    choose_theme("Windows XP");
    window_.reset();
    window_ = std::make_unique<main_window>();
    QCOMPARE(current_theme().id, QString("xp"));

    // 配置中的未知主题按默认处理。
    window_.reset();
    QSettings("gyl30", "VideoPlayer").setValue("appearance/theme", "unknown");
    window_ = std::make_unique<main_window>();
    QCOMPARE(current_theme().id, QString("dark"));
}

void appearance_tests::selected_icon_is_readable()
{
    const QIcon icon = load_icon("play.svg");
    const auto color = [&icon](QIcon::Mode mode) { return icon.pixmap(QSize(16, 16), 1.0, mode).toImage().pixelColor(8, 8); };
    QCOMPARE(color(QIcon::Selected), color(QIcon::Normal));
    choose_theme("Windows XP");
    QCOMPARE(color(QIcon::Selected), QColor(Qt::white));
    QVERIFY(qGray(color(QIcon::Normal).rgb()) < 100);
}

void appearance_tests::xp_frame_hides_when_maximized()
{
    choose_theme("Windows XP");
    const QWidget *bar = window_->findChild<QWidget *>("controlPanel");
    QTRY_VERIFY(bar->mapTo(window_.get(), QPoint()).x() > 0);
    QTest::mouseClick(button("最大化"), Qt::LeftButton);
    QTRY_COMPARE(bar->mapTo(window_.get(), QPoint()).x(), 0);
    QTest::mouseClick(button("还原"), Qt::LeftButton);
    QTRY_VERIFY(bar->mapTo(window_.get(), QPoint()).x() > 0);
}

void appearance_tests::message_dialog_has_title_bar_data()
{
    QTest::addColumn<QString>("theme_name");
    QTest::newRow("普通模式") << "普通模式";
    QTest::newRow("Windows XP") << "Windows XP";
    QTest::newRow("Mac OS X") << "Mac OS X";
}

void appearance_tests::volume_handle_is_visible_data()
{
    QTest::addColumn<QString>("theme_name");
    for (const theme &item : available_themes())
    {
        QTest::newRow(qPrintable(item.name)) << item.name;
    }
}

void appearance_tests::volume_handle_is_visible()
{
    QFETCH(QString, theme_name);
    choose_theme(theme_name);
    volume()->setValue(50);
    const QImage image = window_->grab().toImage();
    const QPoint center = volume()->mapTo(window_.get(), volume()->rect().center());
    // 滑块上缘在滑槽之外，应与背景或自身描边有明显差别。
    int contrast = 0;
    for (int y = center.y() - 6; y <= center.y() - 3; ++y)
    {
        contrast = std::max(contrast, std::abs(qGray(image.pixel(center.x(), y)) - qGray(image.pixel(center.x(), center.y() - 9))));
    }
    QVERIFY2(contrast > 40, qPrintable(QString::number(contrast)));
}

void appearance_tests::message_dialog_has_title_bar()
{
    QFETCH(QString, theme_name);
    choose_theme(theme_name);
    QString title;
    bool covered = true;
    QTimer::singleShot(100,
                       this,
                       [&title, &covered]()
                       {
                           QWidget *dialog = QApplication::activeModalWidget();
                           const auto *bar = dialog->findChild<QWidget *>("dialogTitleBar");
                           title = dialog->findChild<QLabel *>("dialogTitleLabel")->text();
                           covered = bar->geometry().intersects(dialog->findChild<QLabel *>("qt_msgbox_label")->geometry());
                           QTest::mouseClick(dialog->findChild<QPushButton *>("dialogCloseButton"), Qt::LeftButton);
                       });
    // 关闭按钮等同于取消。
    QVERIFY(!confirm_action(window_.get(), "图片.png 已存在，是否覆盖？", "覆盖"));
    QCOMPARE(title, QString("覆盖"));
    QVERIFY(!covered);
}

void appearance_tests::dialog_follows_title_bar()
{
    QPoint moved;
    QTimer::singleShot(100,
                       this,
                       [&moved]()
                       {
                           QWidget *dialog = QApplication::activeModalWidget();
                           auto *bar = dialog->findChild<QWidget *>("dialogTitleBar");
                           const QPoint before = dialog->pos();
                           const QPoint start = bar->rect().center();
                           const QPoint target = bar->mapToGlobal(start) + QPoint(40, 30);
                           QTest::mousePress(bar, Qt::LeftButton, Qt::NoModifier, start);
                           // QTest 的移动事件不带按键状态。
                           QMouseEvent move(QEvent::MouseMove, bar->mapFromGlobal(target), target, Qt::NoButton, Qt::LeftButton, Qt::NoModifier);
                           QApplication::sendEvent(bar, &move);
                           QTest::mouseRelease(bar, Qt::LeftButton, Qt::NoModifier, bar->mapFromGlobal(target));
                           moved = dialog->pos() - before;
                           dialog->close();
                       });
    choose_theme("Windows XP");
    confirm_action(window_.get(), "图片.png 已存在，是否覆盖？", "覆盖");
    QCOMPARE(moved, QPoint(40, 30));
}

void appearance_tests::macos_buttons_on_left()
{
    const auto left_of = [this](const QWidget *widget) { return widget->mapTo(window_.get(), QPoint()).x(); };
    const auto *title = window_->findChild<QLabel *>("mediaTitle");
    choose_theme("Mac OS X");
    QTRY_VERIFY(left_of(button("最大化")) < 100);
    QVERIFY(left_of(button("关闭")) < left_of(button("最小化")));
    QVERIFY(left_of(button("最小化")) < left_of(button("最大化")));
    QCOMPARE(title->text(), QString("视频播放器"));
    const int title_center = title->mapTo(window_.get(), title->rect().center()).x();
    QVERIFY2(std::abs(title_center - window_->width() / 2) <= 2, qPrintable(QString::number(title_center)));

    choose_theme("夜间模式");
    QTRY_VERIFY(left_of(button("最小化")) > window_->width() - 150);
    QVERIFY(left_of(button("最小化")) < left_of(button("最大化")));
    QVERIFY(left_of(button("最大化")) < left_of(button("关闭")));
    QCOMPARE(title->text(), QString());
}

void appearance_tests::icons_follow_theme()
{
    const auto draw = [](const char *name) { return load_icon(name).pixmap(QSize(20, 20), 1.0).toImage(); };
    const auto is_colored = [](const QImage &image)
    {
        QSet<QRgb> colors;
        for (int y = 0; y < image.height(); ++y)
        {
            for (int x = 0; x < image.width(); ++x)
            {
                if (image.pixelColor(x, y).alpha() == 255)
                {
                    colors.insert(image.pixel(x, y));
                }
            }
        }
        return colors.size() > 3;
    };
    const QImage dark = draw("playlist-folder.svg");
    choose_theme("Windows XP");
    const QImage xp = draw("playlist-folder.svg");
    choose_theme("Mac OS X");
    const QImage macos = draw("playlist-folder.svg");
    QVERIFY(!is_colored(dark));
    QVERIFY(is_colored(xp));
    QVERIFY(!is_colored(macos));
    QVERIFY(macos != dark);

    // 占位图标不随主题变化。
    const QImage placeholder = load_icon("open-media.svg", &theme_colors::placeholder).pixmap(QSize(20, 20), 1.0).toImage();
    choose_theme("Windows XP");
    QCOMPARE(load_icon("open-media.svg", &theme_colors::placeholder).pixmap(QSize(20, 20), 1.0).toImage(), placeholder);
}

void appearance_tests::control_bar_is_stable_data() { volume_handle_is_visible_data(); }

void appearance_tests::control_bar_is_stable()
{
    QFETCH(QString, theme_name);
    choose_theme(theme_name);
    const auto *play = window_->findChild<QPushButton *>("playButton");
    const int minimum = window_->minimumWidth();
    for (const int width : {minimum, minimum + 1, minimum + 37, 1080, 1601})
    {
        window_->resize(width, window_->minimumHeight());
        QCoreApplication::processEvents();
        const int center = play->mapTo(window_.get(), play->rect().center()).x();
        QVERIFY2(std::abs(center - window_->rect().center().x()) <= 1, qPrintable(QString::number(center)));

        // 文案切换不应推动相邻控件。
        const int left = volume()->mapTo(window_.get(), QPoint()).x();
        for (const auto *rate : {"0.5x", "0.75x", "1x", "1.25x", "1.5x", "2x"})
        {
            choose_theme(rate);
            QCoreApplication::processEvents();
            QCOMPARE(volume()->mapTo(window_.get(), QPoint()).x(), left);
        }
    }
}

QTEST_MAIN(appearance_tests)
#include "appearance_tests.moc"
