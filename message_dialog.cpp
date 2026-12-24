#include <QLayout>
#include <QMessageBox>
#include <QPushButton>
#include <QStyle>
#include <QVariant>
#include "dialog_title_bar.h"
#include "icon_loader.h"
#include "message_dialog.h"
#include "style_loader.h"

namespace
{
constexpr int k_icon_size = 28;

void prepare_dialog(QMessageBox &dialog, const QString &title, const QString &text, const QString &icon, icon_color color)
{
    dialog.setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
    dialog.setObjectName("messageDialog");
    dialog.setWindowTitle(title);
    dialog.setTextFormat(Qt::PlainText);
    dialog.setText(text);
    dialog.setStyleSheet(load_stylesheet_resource(":/styles/message_dialog.qss"));
    dialog.setIconPixmap(load_icon(icon, color).pixmap(QSize(k_icon_size, k_icon_size), dialog.devicePixelRatioF()));
    // 带窗口边框的主题里，消息框与其他对话框一样显示标题栏。
    if (current_theme().frame_width > 0)
    {
        dialog.layout()->setMenuBar(create_dialog_title_bar(&dialog, title));
    }
}

QPushButton *add_button(QMessageBox &dialog, QMessageBox::StandardButton button, const QString &text, const char *role)
{
    QPushButton *widget = dialog.addButton(button);
    widget->setText(text);
    widget->setIcon(QIcon());
    widget->setProperty("role", QString::fromLatin1(role));
    // 按钮加入时样式已生效，role 改变后需要重新计算。
    widget->style()->unpolish(widget);
    widget->style()->polish(widget);
    return widget;
}
}    // namespace

void show_error_message(QWidget *parent, const QString &text)
{
    QMessageBox dialog(parent);
    prepare_dialog(dialog, "错误", text, "error.svg", &theme_colors::error);
    add_button(dialog, QMessageBox::Ok, "确定", "primary");
    dialog.exec();
}

bool confirm_action(QWidget *parent, const QString &text, const QString &accept_text)
{
    QMessageBox dialog(parent);
    prepare_dialog(dialog, accept_text, text, "warning.svg", &theme_colors::warning);
    add_button(dialog, QMessageBox::Yes, accept_text, "primary");
    dialog.setDefaultButton(add_button(dialog, QMessageBox::No, "取消", "secondary"));
    return dialog.exec() == QMessageBox::Yes;
}
