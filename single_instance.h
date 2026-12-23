#ifndef SINGLE_INSTANCE_H
#define SINGLE_INSTANCE_H

#include <QList>
#include <QLocalServer>
#include <QLockFile>
#include <QObject>
#include <QString>
#include <QUrl>

class QDeadlineTimer;
class QLocalSocket;

enum class instance_role
{
    primary,
    forwarded,
    unresponsive
};

// 锁文件决定谁是唯一实例，本地 socket 只负责转交启动请求。
class single_instance : public QObject
{
    Q_OBJECT

   public:
    explicit single_instance(const QString &base_path, QObject *parent = nullptr);

    // 每个用户的每份设置对应一个实例。
    [[nodiscard]] static QString default_base_path();

    // 成为唯一实例，或把 urls 转交给已运行的实例。
    instance_role acquire(const QList<QUrl> &urls, int timeout_ms = 5000);

   signals:
    void media_requested(const QList<QUrl> &urls);

   private:
    void listen();
    bool forward(const QByteArray &request, const QDeadlineTimer &deadline) const;
    void accept_connections();
    void read_request(QLocalSocket *socket);

   private:
    QString server_name_;
    // 锁必须晚于服务端释放，否则会删掉下一个实例的 socket。
    QLockFile lock_;
    QLocalServer server_;
};

#endif
