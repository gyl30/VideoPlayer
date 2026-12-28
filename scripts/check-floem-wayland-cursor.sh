#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
echo "Floem 原生光标记录保存在 $tmp"
export XDG_RUNTIME_DIR="$tmp/runtime" XDG_CONFIG_HOME="$tmp/config"
export XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" XDG_STATE_HOME="$tmp/state"
mkdir -m700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY WAYLAND_SOCKET
sed '/<standard_session_servicedirs/d' /usr/share/dbus-1/session.conf >"$tmp/session.conf"
xvfb-run -a -s "-screen 0 1200x800x24" dbus-run-session --config-file="$tmp/session.conf" \
    -- bash -euo pipefail -s -- "$tmp" <<'SESSION'
tmp=$1
log=$tmp/protocol.log
: >"$log"
export WLR_BACKENDS=x11 WLR_RENDERER=pixman LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=3
gst-launch-1.0 -q videotestsrc num-buffers=600 pattern=red ! video/x-raw,width=320,height=180,framerate=15/1 \
    ! vp8enc deadline=1 ! webmmux ! filesink location="$tmp/video.webm"
setsid cage -- env -u DISPLAY WAYLAND_DEBUG=client "${CARGO_TARGET_DIR:-target}/debug/player-floem" \
    "$tmp/video.webm" >"$log" 2>&1 &
pid=$!
trap 'kill -- "-$pid" 2>/dev/null || true' EXIT
mark=1
expect() {
    for _ in {1..100}; do
        kill -0 "$pid"
        if awk -v start="$mark" -v pattern="$1" 'NR>=start && $0~pattern{found=1} END{exit !found}' "$log"; then
            return
        fi
        sleep .1
    done
    echo "未观察到 $1" >&2
    exit 1
}
checkpoint() {
    mark=$(( $(wc -l <"$log") + 1 ))
}
hide='wl_pointer[@#][0-9]+[.]set_cursor[(][0-9]+, (nil|null|[(]nil[)]),'
show='wl_pointer[@#][0-9]+[.]set_cursor[(][0-9]+, wl_surface|wp_cursor_shape_device_v1[@#][0-9]+[.]set_shape[(]'
expect 'wl_keyboard[@#][0-9]+[.]enter[(]'
window=$(xdotool search --onlyvisible --maxdepth 1 --name '.*' | tail -1)
xdotool windowfocus "$window" mousemove --window "$window" 300 260 key f
expect 'xdg_toplevel[@#][0-9]+[.]set_fullscreen[(]'
xdotool mousemove --window "$window" 350 270
expect "$hide"
checkpoint
xdotool mousemove --window "$window" 420 300
expect "$show"
expect "$hide"
checkpoint
xdotool key Escape
expect 'xdg_toplevel[@#][0-9]+[.]destroy[(]'
expect "$show"
gdbus call --session --dest org.mpris.MediaPlayer2.VideoPlayer_floem --object-path /org/mpris/MediaPlayer2 \
    --method org.mpris.MediaPlayer2.Quit >/dev/null
timeout 8 tail -s .1 --pid="$pid" -f /dev/null
wait "$pid"
trap - EXIT
echo 'Floem 原生 Wayland 全屏静止隐藏、移动恢复、再次隐藏和退出恢复通过'
SESSION
