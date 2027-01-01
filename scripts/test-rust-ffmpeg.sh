#!/usr/bin/env bash
# 在没有图形桌面的环境中验证本地文件、关键帧定位和片尾排空。
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export VP_FFMPEG_TEST_VIDEO="$tmp/本地 视频.mp4"
ffmpeg -loglevel error -f lavfi -i color=red:s=160x90:r=10:d=1 \
    -f lavfi -i color=blue:s=160x90:r=10:d=2 \
    -f lavfi -i sine=sample_rate=48000:duration=3 -c:a aac -ac 2 \
    -filter_complex '[0:v][1:v]concat=n=2:v=1:a=0' \
    -r 10 -c:v mpeg4 -g 10 -bf 2 -force_key_frames 1,2 "$VP_FFMPEG_TEST_VIDEO"
export VP_FFMPEG_H264="$tmp/hardware.mp4"
ffmpeg -loglevel error -f lavfi -i color=black:s=1280x720:r=30:d=2 \
    -vf "drawbox=c=white:t=fill:enable='gte(t,1)'" -c:v libx264 -preset veryfast \
    -g 60 -bf 3 -sc_threshold 0 "$VP_FFMPEG_H264"
export VP_FFMPEG_VFR="$tmp/variable.mp4"
vfr_option=-vsync
if ffmpeg -hide_banner -h full 2>&1 | grep -E '^[[:space:]]*-fps_mode' >/dev/null; then
    vfr_option=-fps_mode
fi
ffmpeg -loglevel error -f lavfi -i testsrc2=s=160x96:r=30:d=3 \
    -vf "setpts=PTS+gte(N\,34)/TB" "$vfr_option" vfr -c:v libx264 -preset veryfast \
    -g 120 -bf 3 -x264-params b-adapt=0:scenecut=0 "$VP_FFMPEG_VFR"
if [[ ${MSYSTEM:-} == MINGW64 || ${MSYSTEM:-} == UCRT64 ]]; then
    VP_FFMPEG_VFR=$(cygpath -w "$VP_FFMPEG_VFR")
    VP_FFMPEG_H264=$(cygpath -w "$VP_FFMPEG_H264")
    VP_FFMPEG_TEST_VIDEO=$(cygpath -w "$VP_FFMPEG_TEST_VIDEO")
fi
cargo test --locked -p player-ffmpeg "$@" -- --include-ignored --show-output
