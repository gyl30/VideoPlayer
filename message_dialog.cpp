#include <QMessageBox>
#include <QPushButton>
#include <QStyle>
#include <QVariant>
#include "icon_loader.h"
#include "message_dialog.h"
#include "style_loader.h"

namespace
{
constexpr int k_icon_size = 28;

void prepare_dialog(QMessageBox &dialog, const QString &title, const QString &text, const QColor &icon_color)
{
    dialog.setWindowFlags(Qt::Dialog | Qt::FramelessWindowHint);
    dialog.setObjectName("messageDialog");
    dialog.setWindowTitle(title);
    dialog.setTextFormat(Qt::PlainText);
    dialog.setText(text);
    dialog.setStyleSheet(load_stylesheet_resource(":/styles/message_dialog.qss"));
    dialog.setIconPixmap(load_icon(":/icons/alert.svg", icon_color).pixmap(QSize(k_icon_size, k_icon_size), dialog.devicePixelRatioF()));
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
    prepare_dialog(dialog, "错误", text, QColor("#f2605c"));
    add_button(dialog, QMessageBox::Ok, "确定", "primary");
    dialog.exec();
}

bool confirm_action(QWidget *parent, const QString &text, const QString &accept_text)
{
    QMessageBox dialog(parent);
    prepare_dialog(dialog, accept_text, text, QColor("#e5a83b"));
    add_button(dialog, QMessageBox::Yes, accept_text, "primary");
    dialog.setDefaultButton(add_button(dialog, QMessageBox::No, "取消", "secondary"));
    return dialog.exec() == QMessageBox::Yes;
}
