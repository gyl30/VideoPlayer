#ifndef SLEEP_INHIBITOR_H
#define SLEEP_INHIBITOR_H

#include <QObject>

// 播放视频时阻止系统息屏和锁屏，析构时恢复。
// Linux 由桌面环境的会话服务实现，没有该服务时不起作用。
class sleep_inhibitor : public QObject
{
   public:
    explicit sleep_inhibitor(QObject *parent = nullptr) : QObject(parent) {}
    ~sleep_inhibitor() override;

    void set_active(bool active);

   private:
    void acquire();
    void release();

   private:
    bool active_ = false;
    // 系统返回的凭据，0 表示没有。
    unsigned int cookie_ = 0;
    // Linux 的申请是异步的，结果返回前不重复申请。
    bool pending_ = false;
};

#endif
