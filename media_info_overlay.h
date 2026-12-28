#ifndef MEDIA_INFO_OVERLAY_H
#define MEDIA_INFO_OVERLAY_H

#include <QWidget>

class playback_session;
class QPushButton;

// 媒体元数据只在切换文件或音轨时组装，实时数据由播放界面的定时器采样。
class media_info_overlay : public QWidget
{
    Q_OBJECT

   public:
    explicit media_info_overlay(QWidget *parent);
    void set_media(const playback_session &session, const QString &path);
    void refresh(const playback_session &session, double position, double rate, int volume);
    void place(const QRect &video_rect);

   signals:
    void close_requested();

   protected:
    void paintEvent(QPaintEvent *event) override;

   private:
    struct info_row
    {
        QString name;
        QString value;
        double fill = -1.0;
    };

    QPushButton *close_ = nullptr;
    QString file_;
    QString container_;
    QString resolution_;
    QString video_;
    QString color_;
    QString audio_;
    QString duration_;
    QList<info_row> rows_;
};

#endif
