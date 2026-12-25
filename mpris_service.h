#ifndef MPRIS_SERVICE_H
#define MPRIS_SERVICE_H

#include <QDBusAbstractAdaptor>
#include <QDBusObjectPath>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

class main_window;

// 通过 MPRIS 让 Linux 桌面的媒体键和媒体面板控制播放，会话总线不可用时不起作用。
class mpris_service : public QObject
{
   public:
    explicit mpris_service(main_window &window, QObject *parent = nullptr);
    ~mpris_service() override;

   private:
    // 上次通知过的属性，只发送有变化的部分。
    QVariantMap root_properties_;
    QVariantMap player_properties_;
};

// 以下两个类的成员名称由 MPRIS 规范规定。
class mpris_root_adaptor : public QDBusAbstractAdaptor
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.mpris.MediaPlayer2")
    Q_PROPERTY(bool CanQuit READ yes)
    Q_PROPERTY(bool CanRaise READ yes)
    Q_PROPERTY(bool HasTrackList READ no)
    Q_PROPERTY(bool Fullscreen READ fullscreen WRITE set_fullscreen)
    Q_PROPERTY(bool CanSetFullscreen READ yes)
    Q_PROPERTY(QString Identity READ identity)
    Q_PROPERTY(QString DesktopEntry READ desktop_entry)
    Q_PROPERTY(QStringList SupportedUriSchemes READ uri_schemes)
    Q_PROPERTY(QStringList SupportedMimeTypes READ mime_types)

   public:
    mpris_root_adaptor(main_window &window, QObject *parent) : QDBusAbstractAdaptor(parent), window_(window) {}

    [[nodiscard]] bool yes() const { return true; }
    [[nodiscard]] bool no() const { return false; }
    [[nodiscard]] bool fullscreen() const;
    void set_fullscreen(bool fullscreen);
    [[nodiscard]] QString identity() const { return "视频播放器"; }
    [[nodiscard]] QString desktop_entry() const { return "VideoPlayer"; }
    [[nodiscard]] QStringList uri_schemes() const { return {"file"}; }
    [[nodiscard]] QStringList mime_types() const { return {"video/mp4", "video/x-matroska", "video/webm", "video/mp2t", "video/mpeg", "audio/mpeg", "audio/flac"}; }

   public slots:
    void Raise();
    void Quit();

   private:
    main_window &window_;
};

class mpris_player_adaptor : public QDBusAbstractAdaptor
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.mpris.MediaPlayer2.Player")
    Q_PROPERTY(QString PlaybackStatus READ playback_status)
    Q_PROPERTY(QString LoopStatus READ loop_status WRITE set_loop_status)
    Q_PROPERTY(double Rate READ rate WRITE set_rate)
    Q_PROPERTY(bool Shuffle READ shuffle WRITE set_shuffle)
    Q_PROPERTY(QVariantMap Metadata READ metadata)
    Q_PROPERTY(double Volume READ volume WRITE set_volume)
    Q_PROPERTY(qlonglong Position READ position)
    Q_PROPERTY(double MinimumRate READ minimum_rate)
    Q_PROPERTY(double MaximumRate READ maximum_rate)
    Q_PROPERTY(bool CanGoNext READ can_go_next)
    Q_PROPERTY(bool CanGoPrevious READ can_go_previous)
    Q_PROPERTY(bool CanPlay READ yes)
    Q_PROPERTY(bool CanPause READ yes)
    Q_PROPERTY(bool CanSeek READ can_seek)
    Q_PROPERTY(bool CanControl READ yes)

   public:
    mpris_player_adaptor(main_window &window, QObject *parent) : QDBusAbstractAdaptor(parent), window_(window) {}

    [[nodiscard]] bool yes() const { return true; }
    [[nodiscard]] QString playback_status() const;
    [[nodiscard]] QString loop_status() const;
    void set_loop_status(const QString &status);
    [[nodiscard]] double rate() const;
    void set_rate(double rate);
    [[nodiscard]] double minimum_rate() const;
    [[nodiscard]] double maximum_rate() const;
    [[nodiscard]] bool shuffle() const;
    void set_shuffle(bool shuffle);
    [[nodiscard]] QVariantMap metadata() const;
    [[nodiscard]] double volume() const;
    void set_volume(double volume);
    [[nodiscard]] qlonglong position() const;
    [[nodiscard]] bool can_go_next() const;
    [[nodiscard]] bool can_go_previous() const;
    [[nodiscard]] bool can_seek() const;

   public slots:
    void Next();
    void Previous();
    void Pause();
    void PlayPause();
    void Stop();
    void Play();
    void Seek(qlonglong Offset);
    void SetPosition(const QDBusObjectPath &TrackId, qlonglong Position);
    void OpenUri(const QString &Uri);

   signals:
    void Seeked(qlonglong Position);

   private:
    [[nodiscard]] QDBusObjectPath track_id() const;

   private:
    main_window &window_;
};

#endif
