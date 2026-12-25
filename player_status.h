#ifndef PLAYER_STATUS_H
#define PLAYER_STATUS_H

#include <QString>
#include "play_order.h"

enum class playback_state
{
    stopped,
    playing,
    paused,
};

// 供窗口之外的功能查看的播放状态。
struct player_status
{
    playback_state state = playback_state::stopped;
    // 正在显示会变化的画面，封面和仅音频模式不算。
    bool video_visible = false;
    bool fullscreen = false;
    bool can_go_next = false;
    bool can_go_previous = false;
    QString path;
    double duration = 0.0;
    double rate = 1.0;
    int volume = 0;
    play_order order = play_order::single;
};

enum class player_command
{
    play,
    pause,
    toggle_pause,
    stop,
    next,
    previous,
    toggle_fullscreen,
};

#endif
