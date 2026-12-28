#!/usr/bin/env bash
# 在独立 X11 会话中验证画面、按键、桌面控制和跨进程打开文件。
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${VP_TEST_SESSION:-} ]]; then
    bus=$(mktemp)
    sed "/<standard_session_servicedirs/d" /usr/share/dbus-1/session.conf >"$bus"
    trap 'rm -f "$bus"' EXIT
    xvfb-run -a -s "-screen 0 1200x800x24" dbus-run-session --config-file="$bus" -- env VP_TEST_SESSION=1 bash scripts/test-rust-players.sh "$@"
    exit
fi
bin=${CARGO_TARGET_DIR:-target}/debug
tmp=$(mktemp -d)
export XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data"
export XDG_RUNTIME_DIR="$tmp/runtime" GDK_BACKEND=x11 GSK_RENDERER=cairo
export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=3
unset WAYLAND_DISPLAY
mkdir -m700 "$XDG_RUNTIME_DIR"
echo "运行记录保存在 $tmp"
if command -v openbox >/dev/null; then
    window_manager=(openbox)
elif command -v compiz >/dev/null; then
    # 只启用虚拟桌面需要的插件，避免加载用户的桌面会话。
    window_manager=(compiz --sm-disable core composite opengl place)
else
    echo "找不到窗口管理器，请安装 openbox 或 compiz" >&2
    exit 1
fi
"${window_manager[@]}" >"$tmp/wm.log" 2>&1 &
wm=$!
pid=
monitor=
cleanup() {
    if [[ -n $monitor ]]; then kill "$monitor" 2>/dev/null || true; fi
    if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; fi
    kill "$wm" 2>/dev/null || true
}
trap cleanup EXIT
for color in red blue; do
    gst-launch-1.0 -q videotestsrc num-buffers=600 pattern="$color" ! video/x-raw,width=320,height=180,framerate=15/1 ! vp8enc deadline=1 ! webmmux ! filesink location="$tmp/$color.webm"
done
if ! kill -0 "$wm" 2>/dev/null; then
    echo "窗口管理器启动失败，见 $tmp/wm.log" >&2
    exit 1
fi
if [[ $# == 0 ]]; then
    set -- gpui iced egui slint gtk4 dioxus tauri makepad floem xilem
fi
interface=org.mpris.MediaPlayer2.Player
call() {
    gdbus call --session --dest "$name" --object-path /org/mpris/MediaPlayer2 --method "$@"
}
property() {
    call org.freedesktop.DBus.Properties.Get "${2:-$interface}" "$1" 2>/dev/null
}
expect_property() {
    for _ in {1..60}; do
        if property "$1" "${3:-$interface}" | grep -q "$2"; then return; fi
        kill -0 "$pid"
        sleep .15
    done
    echo "$id 未达到 $1 = $2" >&2
    tail -8 "$tmp/$id.log" >&2
    exit 1
}
main_window() {
    if [[ $id == makepad ]]; then
        xdotool search --onlyvisible --name '视频播放器|VideoPlayer' | tail -1
    else
        xdotool search --onlyvisible --pid "$pid" | tail -1
    fi
}
expect_window_size() {
    local visible
    for _ in {1..50}; do
        visible=$(main_window || true)
        if [[ -n $visible ]] && xdotool getwindowgeometry "$visible" 2>/dev/null | grep -Fq "Geometry: $1"; then
            window=$visible
            return
        fi
        kill -0 "$pid"
        sleep .1
    done
    echo "$id 窗口未切换到 $1" >&2
    exit 1
}
expect_color() {
    local window file="$tmp/$id-$1.png"
    for _ in {1..35}; do
        window=$(main_window || true)
        if [[ -n $window ]] && import -window "$window" "$file" 2>/dev/null &&
            [[ $(convert "$file" -gravity center -crop 16x16+0+0 -format "%[fx:mean.$1>0.8&&mean.g<0.2]" info:) == 1 ]]; then
            return
        fi
        sleep .18
    done
    echo "$id 画面颜色不符，见 $file" >&2
    exit 1
}
for id in "$@"; do
    name="org.mpris.MediaPlayer2.VideoPlayer_${id//-/_}"
    app="$bin/player-$id"
    flags=()
    # 在 Xvfb 下让 GPUI 使用软件 OpenGL，避免 Vulkan 无显示输出。
    if [[ $id == gpui ]]; then flags+=(VK_ICD_FILENAMES=/dev/null); fi
    env "${flags[@]}" "$app" "$tmp/red.webm" >"$tmp/$id.log" 2>&1 &
    pid=$!
    expect_property PlaybackStatus Playing
    expect_color r
    # 首帧可能先于窗口管理器分配焦点。把暂停键发给已经激活的播放器。
    window=$(main_window)
    timeout 5 xdotool windowactivate --sync "$window" windowfocus --sync "$window"
    xdotool key --clearmodifiers space
    expect_property PlaybackStatus Paused
    # 开头快退时，总线信号和实际位置都应为零。
    signals="$tmp/$id.signals"
    gdbus monitor --session --dest "$name" --object-path /org/mpris/MediaPlayer2 >"$signals" &
    monitor=$!
    for _ in {1..30}; do
        if grep -q "$name" "$signals"; then break; fi
        sleep .05
    done
    xdotool key Left
    expect_property Position 'int64 0>'
    for _ in {1..30}; do
        if grep -q 'Seeked (int64 0,)' "$signals"; then break; fi
        sleep .05
    done
    kill "$monitor"
    wait "$monitor" || true
    monitor=
    grep -q 'Seeked (int64 0,)' "$signals" || { echo "$id 快退信号错误，见 $signals" >&2; exit 1; }
    call "$interface.Seek" 5000000 >/dev/null
    expect_property Position 'int64 [5-9][0-9]\{6\}'
    call "$interface.Play" >/dev/null
    expect_property PlaybackStatus Playing
    timeout 12 env "${flags[@]}" "$app" "$tmp/blue.webm" >>"$tmp/$id.log" 2>&1
    expect_property Metadata blue.webm
    expect_color b
    window=$(main_window)
    xdotool windowactivate "$window" windowsize "$window" 500 340
    xdotool mousemove 5 5
    sleep .4
    # 打开历史，直接清空记录后仍应继续播放。
    xdotool key --delay 100 ctrl+h End Return
    expect_property PlaybackStatus Playing
    if [[ $id == dioxus || $id == tauri ]]; then
        # 依次经过进度条、静音、音量条，验证停止按钮能响应 Enter 和空格。
        for key in Return space; do
            call "$interface.Pause" >/dev/null
            expect_property PlaybackStatus Paused
            sleep .2
            xdotool mousemove --window "$window" 300 200 click 1 sleep .15 key --delay 100 Tab Tab Tab Tab "$key"
            expect_property PlaybackStatus Stopped
            call "$interface.Play" >/dev/null
            expect_property PlaybackStatus Playing
        done
    fi
    # 在最小窗口中通过画面右键菜单进入全屏，再按 Esc 返回。
    sleep .35
    import -window "$window" "$tmp/$id-compact.png"
    size=$(identify -format "%wx%h" "$tmp/$id-compact.png")
    if [[ $size != 680x420 ]]; then echo "$id 缩小窗口后得到 $size" >&2; exit 1; fi
    xdotool mousemove --window "$window" 300 200 click 3 sleep .15 key --delay 100 Home Return
    expect_property Fullscreen true org.mpris.MediaPlayer2
    if [[ $id == makepad || $id == floem ]]; then expect_window_size 1200x800; fi
    xdotool key Escape
    expect_property Fullscreen false org.mpris.MediaPlayer2
    if [[ $id == makepad || $id == floem ]]; then expect_window_size "$size"; fi
    call "$interface.Stop" >/dev/null
    expect_property PlaybackStatus Stopped
    call org.mpris.MediaPlayer2.Raise >/dev/null
    if [[ $id == makepad ]]; then
        # 退出全屏后，窗口管理器的关闭请求应恢复为退出应用。
        xdotool windowactivate --sync "$window" key alt+F4
    else
        call org.mpris.MediaPlayer2.Quit >/dev/null
    fi
    for _ in {1..30}; do
        if ! kill -0 "$pid" 2>/dev/null; then break; fi
        sleep .1
    done
    if kill -0 "$pid" 2>/dev/null; then echo "$id 未退出" >&2; exit 1; fi
    wait "$pid"
    pid=
    echo "$id 通过"
done
