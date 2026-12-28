#!/usr/bin/env bash
# 客户端通过 Wayland 创建窗口，xdotool 只向隔离 Xvfb 中的 Cage 发键。
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
echo "Wayland 运行记录保存在 $tmp"
export XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config"
export XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state"
mkdir -m700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY WAYLAND_SOCKET
sed '/<standard_session_servicedirs/d' /usr/share/dbus-1/session.conf >"$tmp/session.conf"
xvfb-run -a -s "-screen 0 1200x800x24" dbus-run-session --config-file="$tmp/session.conf" \
    -- bash -euo pipefail -s -- "$tmp" "$@" <<'SESSION'
tmp=$1
shift
if [[ $# == 0 ]]; then
    set -- egui gtk4 slint xilem gpui iced cxx-qt dioxus tauri floem
    makepad=${CARGO_TARGET_DIR:-target}/debug/player-makepad
    if [[ -x $makepad ]]; then
        status=0
        env -u DISPLAY WAYLAND_DISPLAY=wayland-0 timeout 5 "$makepad" >"$tmp/makepad.log" 2>&1 || status=$?
        if [[ $status != 1 ]] || ! grep -Fq XWayland "$tmp/makepad.log"; then
            cat "$tmp/makepad.log" >&2
            exit 1
        fi
        echo "Makepad 缺少 XWayland 时正常报错"
    fi
fi
export WLR_BACKENDS=x11 WLR_RENDERER=pixman LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=3
export WEBKIT_DISABLE_DMABUF_RENDERER=1 GDK_BACKEND=wayland GSK_RENDERER=cairo QT_QPA_PLATFORM=wayland
gst-launch-1.0 -q videotestsrc num-buffers=600 pattern=red ! video/x-raw,width=320,height=180,framerate=15/1 \
    ! vp8enc deadline=1 ! webmmux ! filesink location="$tmp/red.webm"
call() {
    gdbus call --session --dest "$name" --object-path /org/mpris/MediaPlayer2 --method "$@"
}
expect() {
    for _ in {1..100}; do
        if "$@"; then return; fi
        kill -0 "$pid"
        sleep .1
    done
    echo "$id 未达到 $*" >&2
    exit 1
}
property() {
    call org.freedesktop.DBus.Properties.Get "org.mpris.MediaPlayer2${3-.Player}" "$1" 2>/dev/null | grep -Eq "$2"
}
frame() {
    import -window "$window" "$tmp/$id-$1.png" &&
        [[ $(convert "$tmp/$id-$1.png" -gravity "$2" -crop "$3" -format "%[fx:$4]" info:) == 1 ]]
}
locate_video_edge() {
    local edge
    import -window "$window" "$tmp/$id-before.png" || return 1
    edge=$(convert "$tmp/$id-before.png" -gravity southwest -crop 1x220+22+0 +repage -flip \
        -fx 'r>0.45&&g<0.07?1:0' -bordercolor black -border 1 -trim -format '%Y' info:) || return 1
    ((edge > 90 && edge < 160)) || return 1
    region="164x60+22+$((edge + 3))"
    [[ $(convert "$tmp/$id-before.png" -gravity southwest -crop "$region" -format '%[fx:mean.g<0.07]' info:) == 1 ]]
}
for id in "$@"; do
    name="org.mpris.MediaPlayer2.VideoPlayer_${id//-/_}"
    log="$tmp/$id.log"
    setsid cage -- env -u DISPLAY WAYLAND_DEBUG=client "${CARGO_TARGET_DIR:-target}/debug/player-$id" \
        "$tmp/red.webm" >"$log" 2>&1 &
    pid=$!
    trap 'kill -- "-$pid" 2>/dev/null || true; tail -10 "$log" >&2' EXIT
    expect property PlaybackStatus Playing
    expect grep -Eq 'xdg_surface[@#][0-9]+\.get_toplevel\(' "$log"
    window=$(xdotool search --onlyvisible --maxdepth 1 --name '.*' | tail -1)
    expect frame video center 16x16+0+0 'mean.r>0.8&&mean.g<0.2'
    xdotool windowfocus "$window" key space
    expect property PlaybackStatus Paused
    if [[ $id == gtk4 ]]; then
        xdotool key shift+slash
        expect grep -Eq 'xdg_toplevel[@#][0-9]+\.set_parent\(xdg_toplevel' "$log"
        expect frame help center 16x16+0+0 'mean.r<0.5'
        read -r width height < <(identify -format '%w %h\n' "$tmp/$id-help.png")
        xdotool mousemove --window "$window" "$((width / 2))" "$((height / 2 - 192))" \
            mousedown 1 sleep .1 mousemove_relative 55 44 sleep .1 mouseup 1
        expect grep -Eq 'xdg_toplevel[@#][0-9]+\.move\(wl_seat' "$log"
        xdotool key --delay 120 space Escape
        expect frame help-closed center 16x16+0+0 'mean.r>0.8&&mean.g<0.2'
        expect property PlaybackStatus Paused
    fi
    xdotool key Left
    expect property Position 'int64 0>'
    xdotool key Right
    expect property Position 'int64 15000000>'
    xdotool key f
    expect property Fullscreen true ''
    expect grep -Fq '.set_fullscreen(' "$log"
    # Floem 另开全屏窗口，Esc 应将键盘焦点交还给原窗口。
    if [[ $id == floem ]]; then
        expect awk '/\.set_fullscreen\(/{entered=1} entered && /wl_keyboard.*\.enter\(/{focused=1} END{exit !focused}' "$log"
    fi
    xdotool key Escape
    expect property Fullscreen false ''
    if [[ $id == floem ]]; then
        expect awk '
            /\.set_fullscreen\(/ {entered=1}
            entered && /xdg_toplevel[@#][0-9]+\.destroy\(/ {left=1}
            /wl_keyboard.*\.enter\(/ && match($0, /wl_surface[@#][0-9]+/) {
                surface=substr($0, RSTART, RLENGTH)
                if (!entered) normal=surface
                if (left && surface==normal) focused=1
            }
            END {exit !focused}' "$log"
    else
        expect awk '/\.set_fullscreen\(/{entered=1} entered && /\.unset_fullscreen\(/{left=1} END{exit !left}' "$log"
    fi
    # 红色视频左下角在按 T 后才应出现浅色提示文字。
    expect locate_video_edge
    xdotool key t
    expect frame hint southwest "$region" 'mean.r>0.25&&mean.g>0.09&&maxima.g>0.7'
    read -r width height < <(identify -format '%w %h\n' "$tmp/$id-hint.png")
    bar=$(convert "$tmp/$id-hint.png" -gravity South -crop 80x130+0+0 +repage -flip \
        -fx 'g>r+0.2&&g>b+0.08?1:0' -bordercolor black -border 1 -trim -format '%Y' info:)
    ((bar > 0 && bar < 100))
    xdotool mousemove --window "$window" 100 100 sleep .15 mousemove --window "$window" "$((width - 115))" "$((height - bar - 16))" sleep .2 click 1 \
        sleep .3 key --delay 140 Home Return Return a b c Return
    expect grep -Esq '"name"[[:space:]]*:[[:space:]]*"abc"' "$XDG_CONFIG_HOME/videoplayer-$id/library.json"
    call org.mpris.MediaPlayer2.Quit >/dev/null
    timeout 8 tail -s .1 --pid="$pid" -f /dev/null
    wait "$pid"
    trap - EXIT
    echo "$id Wayland 通过"
done
SESSION
