#include <QCryptographicHash>
#include <QDeadlineTimer>
#include <QDir>
#include <QFileInfo>
#include <QLocalSocket>
#include <QSettings>
#include <QStandardPaths>
#include <QThread>
#include <QTimer>
#include <QtEndian>
#include "launch_request.h"
#include "log.h"
#include "single_instance.h"

namespace
{
// 请求格式为标识、大端长度和内容，服务端接受后回复 k_reply。
const QByteArray k_magic = QByteArrayLiteral("VPL1");
const QByteArray k_reply = QByteArrayLiteral("K");
constexpr qsizetype k_header_size = 4 + static_cast<qsizetype>(sizeof(quint32));
constexpr quint32 k_max_payload_size = 16 * 1024 * 1024;
constexpr int k_peer_timeout_ms = 5000;
constexpr int k_retry_interval_ms = 50;

QByteArray make_request(const QList<QUrl> &urls)
{
    const QByteArray payload = encode_launch_urls(urls);
    QByteArray size(sizeof(quint32), Qt::Uninitialized);
    qToBigEndian(static_cast<quint32>(payload.size()), size.data());
    return k_magic + size + payload;
}

int remaining_ms(const QDeadlineTimer &deadline) { return static_cast<int>(deadline.remainingTime()); }
}    // namespace

single_instance::single_instance(const QString &base_path, QObject *parent)
    : QObject(parent),
#ifdef Q_OS_WIN
      // 命名管道的名称不能包含目录。
      server_name_(QFileInfo(base_path).fileName()),
#else
      server_name_(base_path + ".sock"),
#endif
      lock_(base_path + ".lock")
{
    // 按时间判断失效会误伤长时间运行的实例，只依据持有者是否存活。
    lock_.setStaleLockTime(0);
    connect(&server_, &QLocalServer::newConnection, this, &single_instance::accept_connections);
}

QString single_instance::default_base_path()
{
#if defined(Q_OS_WIN) || defined(Q_OS_MACOS)
    const QString directory = QStandardPaths::writableLocation(QStandardPaths::AppLocalDataLocation);
#else
    const QString directory = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation);
#endif
    QDir().mkpath(directory);
    const QString scope = QDir::homePath() + '\n' + QSettings().fileName();
    const QByteArray digest = QCryptographicHash::hash(scope.toUtf8(), QCryptographicHash::Sha256).toHex().left(16);
    return QDir(directory).filePath("VideoPlayer-" + QString::fromLatin1(digest));
}

instance_role single_instance::acquire(const QList<QUrl> &urls, int timeout_ms)
{
    const QByteArray request = make_request(urls);
    const QDeadlineTimer deadline(timeout_ms);
    // 对方可能正在启动或退出，期限内反复尝试接管或转交。
    while (true)
    {
        if (lock_.tryLock(0))
        {
            listen();
            return instance_role::primary;
        }
        if (lock_.error() != QLockFile::LockFailedError)
        {
            LOG_ERROR("single instance lock unavailable error {}", static_cast<int>(lock_.error()));
            return instance_role::primary;
        }
        if (forward(request, deadline))
        {
            return instance_role::forwarded;
        }
        if (deadline.hasExpired())
        {
            break;
        }
        QThread::msleep(k_retry_interval_ms);
    }

    // 主机名变化或锁文件损坏时 Qt 无法判断持有者，而持有者存活时系统锁会阻止删除。
    if (lock_.removeStaleLockFile() && lock_.tryLock(0))
    {
        listen();
        return instance_role::primary;
    }
    LOG_ERROR("running instance did not respond");
    return instance_role::unresponsive;
}

void single_instance::listen()
{
    server_.setSocketOptions(QLocalServer::UserAccessOption);
    // 已持有锁，残留的 socket 只可能来自崩溃的实例。
    QLocalServer::removeServer(server_name_);
    if (!server_.listen(server_name_))
    {
        LOG_ERROR("single instance server failed {}", server_.errorString().toStdString());
    }
}

bool single_instance::forward(const QByteArray &request, const QDeadlineTimer &deadline) const
{
    QLocalSocket socket;
    socket.connectToServer(server_name_);
    if (!socket.waitForConnected(remaining_ms(deadline)))
    {
        return false;
    }

    socket.write(request);
    while (socket.bytesToWrite() > 0)
    {
        if (!socket.waitForBytesWritten(remaining_ms(deadline)))
        {
            return false;
        }
    }
    while (socket.bytesAvailable() < k_reply.size())
    {
        if (!socket.waitForReadyRead(remaining_ms(deadline)))
        {
            return false;
        }
    }
    return socket.readAll() == k_reply;
}

void single_instance::accept_connections()
{
    while (QLocalSocket *socket = server_.nextPendingConnection())
    {
        socket->setReadBufferSize(k_header_size + k_max_payload_size);
        connect(socket, &QLocalSocket::disconnected, socket, &QObject::deleteLater);
        connect(socket, &QLocalSocket::readyRead, this, [this, socket]() { read_request(socket); });
        QTimer::singleShot(k_peer_timeout_ms, socket, [socket]() { socket->abort(); });
        read_request(socket);
    }
}

void single_instance::read_request(QLocalSocket *socket)
{
    const QByteArray header = socket->peek(k_header_size);
    if (header.size() < k_header_size)
    {
        return;
    }

    const auto payload_size = qFromBigEndian<quint32>(header.constData() + k_magic.size());
    if (!header.startsWith(k_magic) || payload_size > k_max_payload_size)
    {
        LOG_WARN("rejected launch request header");
        socket->abort();
        return;
    }
    if (socket->bytesAvailable() < k_header_size + static_cast<qint64>(payload_size))
    {
        return;
    }

    socket->read(k_header_size);
    const std::optional<QList<QUrl>> urls = decode_launch_urls(socket->read(payload_size));
    if (!urls.has_value())
    {
        LOG_WARN("rejected launch request payload");
        socket->abort();
        return;
    }

    // 每个连接只处理一个请求。
    disconnect(socket, &QLocalSocket::readyRead, this, nullptr);
    socket->write(k_reply);
    socket->disconnectFromServer();
    // 打开媒体可能进入嵌套事件循环，不能在 socket 的信号回调里执行。
    QMetaObject::invokeMethod(
        this, [this, urls = *urls]() { emit media_requested(urls); }, Qt::QueuedConnection);
}
