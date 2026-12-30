#!/usr/bin/env bash
# 与 tests/subtitle_tests.cpp 共用图形字幕的样片构造方式。FFmpeg 只用于准备样片。
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${VP_SUBTITLE_TEST_DIR:-} ]]; then
    tmp=$(mktemp -d)
    echo "字幕截图保存在 $tmp"
    sed '/<standard_session_servicedirs/d' /usr/share/dbus-1/session.conf >"$tmp/session.conf"
    exec xvfb-run -a -s "-screen 0 1200x800x24" dbus-run-session --config-file="$tmp/session.conf" -- \
        env VP_SUBTITLE_TEST_DIR="$tmp" bash scripts/test-subtitles.sh
fi
tmp=$VP_SUBTITLE_TEST_DIR
export XDG_CONFIG_HOME="$tmp/config" LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY
if command -v openbox >/dev/null; then
    openbox >"$tmp/wm.log" 2>&1 &
else
    compiz --sm-disable core composite opengl place >"$tmp/wm.log" 2>&1 &
fi

# 720×480 红色背景上，在 (144, 402) 绘制 180×64 白色矩形，3 秒清除。
python3 - "$tmp/pictures.sup" <<'PY'
import sys
from struct import pack

def event(second, visible):
    def segment(kind, data):
        return pack(">2sIIBH", b"PG", second * 90000, 0, kind, len(data)) + data

    canvas = pack(">HH", 720, 480) + bytes.fromhex("100000800000")
    if not visible:
        return segment(0x16, canvas + b"\0") + segment(0x80, b"")
    size = pack(">HH", 180, 64)
    origin = pack(">HH", 144, 402)
    pixels = pack(">BHBBB", 0, 0xC000 | 180, 1, 0, 0) * 64
    obj = bytes.fromhex("000000c0") + (len(pixels) + 4).to_bytes(3, "big")
    return (segment(0x16, canvas + bytes.fromhex("0100000000") + origin)
            + segment(0x17, b"\x01\x00" + origin + size)
            + segment(0x14, bytes.fromhex("000001eb8080ff"))
            + segment(0x15, obj + size + pixels) + segment(0x80, b""))

with open(sys.argv[1], "xb") as stream:
    for second, visible in [(0, True), (3, False), (5, True), (7, False)]:
        stream.write(event(second, visible))
PY
ffmpeg -v error -f lavfi -i color=c=red:size=720x480:rate=10:duration=8 \
    -c:v libvpx -deadline realtime "$tmp/base.webm"
ffmpeg -v error -i "$tmp/base.webm" -i "$tmp/pictures.sup" -map 0:v -map 1 -c copy "$tmp/pgs.mkv"
ffmpeg -v error -i "$tmp/base.webm" -fix_sub_duration -i "$tmp/pictures.sup" \
    -map 0:v -map 1 -c:v copy -c:s dvdsub -s:s 720x480 "$tmp/dvd.mkv"

# Slint 默认窗口中，矩形中心在宽度的 35%、高度的 78% 附近。
expect_color() {
    local file="$tmp/$codec-$1.png" y=${3:-.78} full=0
    [[ $1 != raised ]] || full=1
    for _ in {1..45}; do
        local window
        window=$(xdotool search --onlyvisible --pid "$pid" | tail -1 || true)
        if [[ -n $window ]] && import -window "$window" "$file" 2>/dev/null &&
           [[ $(convert "$file" -format "%[fx:((w==1200 && h==800)==$full) && p{w*.35,h*$y}.r>.8 && p{w*.50,h*$y}.g<.2 && p{w*.35,h*$y}.g$2]" info:) == 1 ]]; then
            return
        fi
        kill -0 "$pid"
        sleep .1
    done
    echo "$codec 未达到 $1，见 $file" >&2
    exit 1
}
for codec in pgs dvd; do
    "${CARGO_TARGET_DIR:-target}/debug/player-slint" "$tmp/$codec.mkv" >"$tmp/$codec.log" 2>&1 &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true' EXIT
    expect_color visible '>.8'
    xdotool windowfocus "$(xdotool search --onlyvisible --pid "$pid" | tail -1)" key space f
    # 全屏默认隐藏控制栏，移动到屏幕底部后再检查字幕避让。
    xdotool mousemove 600 400 mousemove 600 790
    expect_color raised '>.8' .81
    xdotool key Escape
    expect_color restored '>.8'
    xdotool key space
    expect_color cleared '<.2'
    kill "$pid"
    wait "$pid" || true
    trap - EXIT
    echo "$codec 通过"
done
