#ifndef BOUNDED_DIALOG_H
#define BOUNDED_DIALOG_H

class QDialog;
class QSize;
class QWidget;

// 在父窗口范围内移动和缩放无边框模态对话框。
void exec_bounded_dialog(QDialog &dialog, QWidget *title_bar, const QSize &preferred, const QSize &minimum);

#endif
