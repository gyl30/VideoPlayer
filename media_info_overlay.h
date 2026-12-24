#ifndef MEDIA_INFO_OVERLAY_H
#define MEDIA_INFO_OVERLAY_H

#include <QFrame>

class QLabel;
class QString;
class playback_session;

// 叠加在画面左上角的媒体信息，不响应鼠标。
class media_info_overlay : public QFrame
{
   public:
    explicit media_info_overlay(QWidget *parent);

    void set_media(const playback_session &session, const QString &path, double rate);
    // 按画面所在的位置调整大小和位置，隐藏时不处理。
    void place(const QRect &video_rect);

   private:
    QLabel *label_ = nullptr;
};

#endif
