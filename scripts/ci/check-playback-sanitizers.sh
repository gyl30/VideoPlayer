#!/usr/bin/env bash
set -euo pipefail
export QT_QPA_PLATFORM=offscreen SDL_AUDIODRIVER=dummy DBUS_SESSION_BUS_ADDRESS=disabled:
export UBSAN_OPTIONS=halt_on_error=1
exe=${1:?需要 player_tests 路径}
functions=$("$exe" -functions)
mapfile -t playback < <(sed -E '/^(control_layout|window_interaction)\(\)$/d; s/\(\)$//' <<<"$functions")
# 仅两个 OpenGL 用例跳过进程退出时的泄漏检查，Mesa 独立复现见 docs/hardening.md。
xvfb-run -a env QT_QPA_PLATFORM=xcb LIBGL_ALWAYS_SOFTWARE=1 ASAN_OPTIONS=detect_leaks=0 "$exe" control_layout window_interaction
"$exe" "${playback[@]}"
