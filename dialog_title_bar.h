#ifndef DIALOG_TITLE_BAR_H
#define DIALOG_TITLE_BAR_H

class QDialog;
class QString;
class QWidget;

// 无边框对话框共用的标题栏，可按住拖动，关闭按钮会取消对话框。
QWidget *create_dialog_title_bar(QDialog *dialog, const QString &title);

#endif
