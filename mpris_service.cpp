#include <QCryptographicHash>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QFileInfo>
#include <QMetaProperty>
#include <QTimer>
#include <QUrl>
#include <algorithm>
#include <cmath>
#include "log.h"
#include "main_window.h"
#include "mpris_service.h"

namespace
{
constexpr const char *k_service = "org.mpris.MediaPlayer2.VideoPlayer";
constexpr const char *k_object_path = "/org/mpris/MediaPlayer2";
constexpr double k_microseconds = 1000000.0;
constexpr double k_minimum_rate = 0.5;
constexpr double k_maximum_rate = 2.0;

qlonglong to_microseconds(double seconds) { return static_cast<qlonglong>(std::llround(seconds * k_microseconds)); }

QVariantMap read_properties(const QDBusAbstractAdaptor &adaptor)
{
    QVariantMap properties;
    const QMetaObject *meta = adaptor.metaObject();
    for (int index = meta->propertyOffset(); index < meta->propertyCount(); ++index)
    {
        const QMetaProperty property = meta->property(index);
        // 规范要求播放位置不随属性变化通知，由查询方自行推算。
        if (qstrcmp(property.name(), "Position") != 0)
        {
            properties.insert(property.name(), property.read(&adaptor));
        }
    }
    return properties;
}

void notify_changed(const QDBusAbstractAdaptor &adaptor, QVariantMap &known)
{
    const QVariantMap current = read_properties(adaptor);
    QVariantMap changed;
    for (auto item = current.cbegin(); item != current.cend(); ++item)
    {
        if (known.value(item.key()) != item.value())
        {
            changed.insert(item.key(), item.value());
        }
    }
    known = current;
    if (changed.isEmpty())
    {
        return;
    }
    QDBusMessage message = QDBusMessage::createSignal(k_object_path, "org.freedesktop.DBus.Properties", "PropertiesChanged");
    const QMetaObject *meta = adaptor.metaObject();
    message << QString(meta->classInfo(meta->indexOfClassInfo("D-Bus Interface")).value()) << changed << QStringList();
    QDBusConnection::sessionBus().send(message);
}
}    // namespace

mpris_service::mpris_service(main_window &window, QObject *parent) : QObject(parent)
{
    auto *root = new mpris_root_adaptor(window, this);
    auto *player = new mpris_player_adaptor(window, this);
    root_properties_ = read_properties(*root);
    player_properties_ = read_properties(*player);

    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.registerObject(k_object_path, this) || !bus.registerService(k_service))
    {
        LOG_WARN("mpris is unavailable {}", bus.lastError().message().toStdString());
        return;
    }
    connect(&window,
            &main_window::status_changed,
            this,
            [this, root, player]()
            {
                notify_changed(*root, root_properties_);
                notify_changed(*player, player_properties_);
            });
    connect(&window, &main_window::seeked, player, [player](double position) { emit player->Seeked(to_microseconds(position)); });
}

mpris_service::~mpris_service()
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.unregisterService(k_service);
    bus.unregisterObject(k_object_path);
}

bool mpris_root_adaptor::fullscreen() const { return window_.status().fullscreen; }

void mpris_root_adaptor::set_fullscreen(bool fullscreen)
{
    if (fullscreen != window_.status().fullscreen)
    {
        window_.execute(player_command::toggle_fullscreen);
    }
}

void mpris_root_adaptor::Raise() { window_.open_media({}); }

// 先答复调用方，再关闭窗口。
void mpris_root_adaptor::Quit() { QTimer::singleShot(0, &window_, &QWidget::close); }

QString mpris_player_adaptor::playback_status() const
{
    switch (window_.status().state)
    {
        case playback_state::playing:
            return "Playing";
        case playback_state::paused:
            return "Paused";
        case playback_state::stopped:
            break;
    }
    return "Stopped";
}

QString mpris_player_adaptor::loop_status() const
{
    const play_order order = window_.status().order;
    if (order == play_order::repeat_one)
    {
        return "Track";
    }
    return order == play_order::repeat_all || order == play_order::shuffle ? "Playlist" : "None";
}

void mpris_player_adaptor::set_loop_status(const QString &status)
{
    if (status == "Track")
    {
        window_.set_play_order(play_order::repeat_one);
    }
    else if (status == "Playlist")
    {
        window_.set_play_order(play_order::repeat_all);
    }
    else if (status == "None")
    {
        window_.set_play_order(play_order::sequential);
    }
}

double mpris_player_adaptor::rate() const { return window_.status().rate; }

void mpris_player_adaptor::set_rate(double rate)
{
    // 规范规定倍速为 0 等同暂停。
    if (rate == 0.0)
    {
        window_.execute(player_command::pause);
    }
    else if (rate > 0.0)
    {
        window_.set_playback_rate(std::clamp(rate, k_minimum_rate, k_maximum_rate));
    }
}

double mpris_player_adaptor::minimum_rate() const { return k_minimum_rate; }

double mpris_player_adaptor::maximum_rate() const { return k_maximum_rate; }

bool mpris_player_adaptor::shuffle() const { return window_.status().order == play_order::shuffle; }

void mpris_player_adaptor::set_shuffle(bool shuffle)
{
    if (shuffle != this->shuffle())
    {
        window_.set_play_order(shuffle ? play_order::shuffle : play_order::sequential);
    }
}

QDBusObjectPath mpris_player_adaptor::track_id() const
{
    const QString path = window_.status().path;
    if (path.isEmpty())
    {
        return QDBusObjectPath("/org/mpris/MediaPlayer2/TrackList/NoTrack");
    }
    // 对象路径只允许字母和数字，用摘要代表文件。
    const QByteArray digest = QCryptographicHash::hash(path.toUtf8(), QCryptographicHash::Sha1).toHex();
    return QDBusObjectPath("/VideoPlayer/track/" + QString::fromLatin1(digest));
}

QVariantMap mpris_player_adaptor::metadata() const
{
    const player_status status = window_.status();
    QVariantMap values = {{"mpris:trackid", QVariant::fromValue(track_id())}};
    if (!status.path.isEmpty())
    {
        values.insert("mpris:length", to_microseconds(status.duration));
        values.insert("xesam:title", QFileInfo(status.path).completeBaseName());
        values.insert("xesam:url", QUrl::fromLocalFile(status.path).toString(QUrl::FullyEncoded));
    }
    return values;
}

double mpris_player_adaptor::volume() const { return window_.status().volume / 100.0; }

void mpris_player_adaptor::set_volume(double volume)
{
    if (!std::isnan(volume))
    {
        window_.set_volume(static_cast<int>(std::lround(std::clamp(volume, 0.0, 1.0) * 100.0)));
    }
}

qlonglong mpris_player_adaptor::position() const { return to_microseconds(window_.position()); }

bool mpris_player_adaptor::can_go_next() const { return window_.status().can_go_next; }

bool mpris_player_adaptor::can_go_previous() const { return window_.status().can_go_previous; }

bool mpris_player_adaptor::can_seek() const { return window_.status().state != playback_state::stopped; }

void mpris_player_adaptor::Next() { window_.execute(player_command::next); }

void mpris_player_adaptor::Previous() { window_.execute(player_command::previous); }

void mpris_player_adaptor::Pause() { window_.execute(player_command::pause); }

void mpris_player_adaptor::PlayPause() { window_.execute(player_command::toggle_pause); }

void mpris_player_adaptor::Stop() { window_.execute(player_command::stop); }

void mpris_player_adaptor::Play() { window_.execute(player_command::play); }

void mpris_player_adaptor::Seek(qlonglong Offset)
{
    const double target = window_.position() + static_cast<double>(Offset) / k_microseconds;
    const double duration = window_.status().duration;
    // 规范规定超过结尾时等同切换到下一个。
    if (duration > 0.0 && target > duration)
    {
        Next();
        return;
    }
    window_.seek_to(target);
}

void mpris_player_adaptor::SetPosition(const QDBusObjectPath &TrackId, qlonglong Position)
{
    const double target = static_cast<double>(Position) / k_microseconds;
    if (TrackId == track_id() && target >= 0.0 && target <= window_.status().duration)
    {
        window_.seek_to(target);
    }
}

void mpris_player_adaptor::OpenUri(const QString &Uri)
{
    const QUrl url(Uri);
    if (url.isLocalFile())
    {
        // 打开文件可能弹出提示，先答复调用方。
        QTimer::singleShot(0, &window_, [&window = window_, url]() { window.open_media({url}); });
    }
}
