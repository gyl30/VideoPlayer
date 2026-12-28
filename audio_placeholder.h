#ifndef AUDIO_PLACEHOLDER_H
#define AUDIO_PLACEHOLDER_H

#include <QString>
#include <QWidget>

class QLabel;

// 只有声音时显示在画面区域的图标和文件名，不响应鼠标。
class audio_placeholder : public QWidget
{
   public:
    explicit audio_placeholder(QWidget *parent = nullptr);

    void apply_theme();
    void set_title(const QString &title);
    void set_hint(const QString &hint);

   protected:
    void resizeEvent(QResizeEvent *event) override;

   private:
    void update_title();

   private:
    QString full_title_;
    QLabel *artwork_ = nullptr;
    QLabel *title_ = nullptr;
    QLabel *hint_ = nullptr;
};

#endif
