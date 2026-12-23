#ifndef EMPTY_STATE_H
#define EMPTY_STATE_H

#include <QWidget>

// 没有播放媒体时显示在画面区域的引导。
class empty_state : public QWidget
{
    Q_OBJECT

   public:
    explicit empty_state(QWidget *parent = nullptr);

   signals:
    void open_file_requested();
    void open_folder_requested();
};

#endif
