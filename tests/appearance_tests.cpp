#include <QtTest>
#include <QAction>
#include <QDialogButtonBox>
#include <QFileDialog>
#include <QLabel>
#include <QMenu>
#include <QMessageBox>
#include <QPushButton>
#include <QSettings>
#include <QTemporaryDir>
#include <QToolButton>
#include <QTreeView>
#include <algorithm>
#include <cmath>
#include "icon_loader.h"
#include "log.h"
#include "media_fixture.h"
#include "main_window.h"
#include "message_dialog.h"
#include "system_appearance.h"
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
    void boosted_volume_follows_theme_data();
    void boosted_volume_follows_theme();
    void disabled_button_is_dimmed();
    void play_button_emphasis_data();
    void play_button_emphasis();
    void media_dialog_follows_theme();
    void rate_menu_opens_above_control_bar();
    void error_dialog_matches_theme();
    void confirm_dialog_shows_full_text();
    void theme_switches_immediately();
    void placeholders_follow_theme();
    void theme_is_remembered();
    void system_theme_restores_light_style();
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
double relative_luminance(const QColor &color)
{
    const auto linear = [](double c) { return c <= 0.04045 ? c / 12.92 : std::pow((c + 0.055) / 1.055, 2.4); };
    return 0.2126 * linear(color.redF()) + 0.7152 * linear(color.greenF()) + 0.0722 * linear(color.blueF());
}

double contrast_ratio(const QColor &foreground, const QColor &background)
{
    const auto fg = relative_luminance(foreground);
    const auto bg = relative_luminance(background);
    return (std::max(fg, bg) + 0.05) / (std::min(fg, bg) + 0.05);
}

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
    auto *percent = window_->findChild<QLabel *>("volumePercent");
    QVERIFY(percent != nullptr);
    volume()->change_value(35);
    QCOMPARE(percent->text(), QString("35%"));
    QPushButton *mute = button("静音");
    QVERIFY(mute != nullptr);
    const QImage audible = mute->grab().toImage();
    mute->click();
    QCOMPARE(volume()->value(), 0);
    QCOMPARE(mute->toolTip(), QString("取消静音"));
    QCOMPARE(percent->text(), QString("0%"));
    QVERIFY(mute->grab().toImage() != audible);
    mute->click();
    QCOMPARE(volume()->value(), 35);
    for (int level = 1; level <= 150; ++level)
    {
        volume()->change_value(level);
        QCOMPARE(percent->text(), QString("%1%").arg(level));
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
    QTest::mouseClick(volume(), Qt::RightButton, {}, QPoint(5, middle));
    QCOMPARE(volume()->value(), 130);
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(volume()->width() - 1, middle));
    QCOMPARE(volume()->value(), 100);
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(volume()->width() / 2, middle));
    QVERIFY2(std::abs(volume()->value() - 50) <= 1, qPrintable(QString::number(volume()->value())));
    QTest::mouseClick(volume(), Qt::LeftButton, {}, QPoint(0, middle));
    QCOMPARE(volume()->value(), 0);
}

void appearance_tests::boosted_volume_follows_theme_data() { volume_handle_is_visible_data(); }

void appearance_tests::boosted_volume_follows_theme()
{
    QFETCH(QString, theme_name);
    auto *percent = window_->findChild<QLabel *>("volumePercent");
    QVERIFY(percent);
    volume()->change_value(105);
    choose_theme(theme_name);
    const auto geometry = volume()->geometry();
    const QColor boosted_text = percent->palette().color(QPalette::WindowText);
    for (int level : {105, 125, 150})
    {
        volume()->change_value(level);
        const auto image = volume()->grab().toImage();
        for (int x : {image.width() / 4, 3 * image.width() / 4})
        {
            QCOMPARE(image.pixelColor(x, image.height() / 2), current_theme().colors.warning);
        }
        QCOMPARE(percent->text(), QString("%1%").arg(level));
    }
    volume()->change_value(100);
    QVERIFY(percent->palette().color(QPalette::WindowText) != boosted_text);
    QCOMPARE(volume()->geometry(), geometry);
    const auto image = volume()->grab().toImage();
    QCOMPARE(image.pixelColor(image.width() / 2, image.height() / 2), current_theme().colors.slider_fill);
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

void appearance_tests::play_button_emphasis_data() { volume_handle_is_visible_data(); }

void appearance_tests::play_button_emphasis()
{
    QFETCH(QString, theme_name);
    choose_theme(theme_name);
    QTest::mouseMove(window_.get(), QPoint(8, 8));
    QPushButton *play = button("播放/暂停");
    const QPushButton *stop = button("停止");
    QVERIFY(play != nullptr && stop != nullptr);
    QVERIFY(play->width() > stop->width() && play->height() > stop->height());
    QCOMPARE(play->width(), play->height());

    QVERIFY(play->iconSize().width() > stop->iconSize().width());

    // 在同一高度取样，渐变主题下也应透出底栏原色。
    auto *panel = window_->findChild<QWidget *>("controlPanel");
    QVERIFY(panel);
    const QImage image = panel->grab().toImage();
    const auto center = play->mapTo(panel, play->rect().center());
    const auto sample = [&](int dx) { return image.pixelColor((center + QPoint(dx, 0)) * image.devicePixelRatio()); };
    const auto background = sample(-play->width() / 2 - 1);
    QCOMPARE(sample(-14), background);
    QCOMPARE(sample(14), background);
    QVERIFY(contrast_ratio(sample(0), background) >= 3.0);
}

void appearance_tests::media_dialog_follows_theme()
{
    for (const theme &style : available_themes())
    {
        choose_theme(style.name);
        QTimer check;
        check.setSingleShot(true);
        check.callOnTimeout([]()
        {
            auto *dialog = qobject_cast<QFileDialog *>(QApplication::activeModalWidget());
            QVERIFY(dialog);
            QTimer::singleShot(0, dialog, &QDialog::reject);
            auto *buttons = dialog->findChild<QDialogButtonBox *>();
            auto *folder = dialog->findChild<QPushButton *>("openCurrentFolder");
            QVERIFY(buttons && folder);
            QVERIFY(folder->isVisible() && buttons->isVisible());
            QVERIFY(folder->geometry().right() < buttons->geometry().left());
            auto *bar = dialog->findChild<QWidget *>("dialogTitleBar");
            auto *close = dialog->findChild<QPushButton *>("dialogCloseButton");
            auto *view = dialog->findChild<QTreeView *>();
            QVERIFY(bar && close && view);
            QVERIFY(dialog->windowFlags().testFlag(Qt::FramelessWindowHint));
            QCOMPARE(bar->height(), current_theme().title_bar_height);
            QCOMPARE(close->geometry().center().x() < bar->width() / 2, current_theme().buttons_on_left);
            QVERIFY(bar->geometry().bottom() < view->mapTo(dialog, QPoint()).y());
            const bool light = current_theme().colors.text.lightness() < 128;
            QCOMPARE(view->palette().base().color().lightness() > 128, light);
            QVERIFY(contrast_ratio(view->palette().text().color(), view->palette().base().color()) >= 4.5);
            for (auto *label : dialog->findChildren<QLabel *>())
            {
                if (label->isVisible() && !label->text().isEmpty() && !bar->isAncestorOf(label))
                {
                    QVERIFY(contrast_ratio(label->palette().windowText().color(), dialog->palette().window().color()) >= 4.5);
                }
            }
            auto *up = dialog->findChild<QToolButton *>("toParentButton");
            QVERIFY(up && !up->icon().isNull() && !up->accessibleName().isEmpty());
            QVERIFY(up->size().width() >= 32 && up->size().height() >= 32);
            close->click();
            QVERIFY(!dialog->isVisible());
        });
        check.start(0);
        button("打开媒体")->click();
        QVERIFY(!check.isActive());
    }
}

void appearance_tests::rate_menu_opens_above_control_bar()
{
    // 窗口贴近屏幕底部时最容易遮挡。
    const QRect screen = window_->screen()->availableGeometry();
    window_->resize(960, 480);
    window_->move(0, screen.bottom() - window_->height() + 1);
    QPushButton *source = button("播放速度：1x");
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
    QCOMPARE(accept_color, QColor("#41da98"));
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
    const QImage open = button("打开媒体")->grab().toImage();
    QCOMPARE(background(), QColor("#191c21"));

    choose_theme("Windows XP");
    QCOMPARE(background(), QColor("#ece9d8"));
    // 图标已创建，也应换成新主题的颜色。
    QVERIFY(button("打开媒体")->grab().toImage() != open);

    choose_theme("普通模式");
    QCOMPARE(background(), QColor("#ffffff"));
    QVERIFY(button("打开媒体")->grab().toImage() != open);

    choose_theme("夜间模式");
    QCoreApplication::processEvents();
    QCOMPARE(window_->grab().toImage(), dark);
}

void appearance_tests::placeholders_follow_theme()
{
    // 在同一窗口连续切换，包含当前隐藏的纯音频页。
    for (const auto *name : {"emptyState", "audioPlaceholder"})
    {
        auto *page = window_->findChild<QWidget *>(name);
        QVERIFY(page);
        auto *artwork = page->findChild<QLabel *>("placeholderArtwork");
        QVERIFY(artwork);
        QList<QImage> seen;
        for (const theme &style : available_themes())
        {
            choose_theme(style.name);
            const auto image = artwork->pixmap().toImage();
            QVERIFY2(!image.isNull() && !seen.contains(image), qPrintable(style.name));
            seen.append(image);
            const QImage surface = page->grab().toImage();
            for (const auto *id : {"placeholderTitle", "placeholderHint"})
            {
                const auto *label = page->findChild<QLabel *>(id);
                QVERIFY(label);
                const auto background = surface.pixelColor(4, qRound(label->geometry().center().y() * surface.devicePixelRatio()));
                const double ratio = contrast_ratio(label->palette().windowText().color(), background);
                QVERIFY2(ratio >= 4.5, qPrintable(style.name + " " + id + " " + QString::number(ratio)));
            }
        }
    }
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

void appearance_tests::system_theme_restores_light_style()
{
    const auto follow = [this](bool dark)
    {
        auto *appearance = window_->findChild<system_appearance *>();
        QVERIFY(appearance);
        emit appearance->changed(dark);
        for (auto *action : window_->findChildren<QAction *>())
        {
            if (action->data().toString() == current_theme().id)
            {
                QVERIFY(action->isChecked());
                return;
            }
        }
        QFAIL("未找到当前主题菜单项");
    };
    follow(false);
    QCOMPARE(current_theme().id, QString("light"));
    for (const theme &style : available_themes())
    {
        if (style.id == "dark")
        {
            continue;
        }
        choose_theme(style.name);
        follow(true);
        QCOMPARE(current_theme().id, QString("dark"));
        window_.reset();
        window_ = std::make_unique<main_window>();
        follow(true);
        QCOMPARE(current_theme().id, QString("dark"));
        follow(false);
        QCOMPARE(current_theme().id, style.id);
    }

    choose_theme("Windows XP");
    choose_theme("夜间模式");
    follow(false);
    QCOMPARE(current_theme().id, QString("dark"));
    follow(true);
    follow(false);
    QCOMPARE(current_theme().id, QString("xp"));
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
