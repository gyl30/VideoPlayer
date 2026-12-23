#ifndef MESSAGE_DIALOG_H
#define MESSAGE_DIALOG_H

#include <QString>

class QWidget;

void show_error_message(QWidget *parent, const QString &text);
// 默认选中取消，避免误触执行有损操作。
bool confirm_action(QWidget *parent, const QString &text, const QString &accept_text);

#endif
