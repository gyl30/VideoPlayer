#!/usr/bin/env bash
# Cage 自带的 Xwayland 会将窗口强制铺满，另开一个带根窗口的 X 服务器供 Compiz 管理。
set -euo pipefail
dir=$1
shift
[[ $dir == "$XDG_RUNTIME_DIR" && -f $dir/bus.conf ]]
export XAUTHORITY="$dir/xauth"
touch "$XAUTHORITY"
cookie=$(mcookie)
echo "add :0 . $cookie" | xauth
Xwayland -displayfd 3 -nolisten tcp -noreset -auth "$XAUTHORITY" \
    3>"$dir/display" >"$dir/xwayland.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" || true' EXIT
for _ in {1..200}; do
    [[ -s "$dir/display" ]] && break
    kill -0 "$pid" || break
    sleep .03
done
if ! read -r number <"$dir/display"; then
    cat "$dir/xwayland.log" >&2
    exit 1
fi
export DISPLAY=:$number
echo "add $DISPLAY . $cookie" | xauth
unset WAYLAND_DISPLAY
glxinfo -B >"$dir/glx.log"
grep -q 'OpenGL renderer string: NVIDIA' "$dir/glx.log" || {
    cat "$dir/glx.log" >&2
    exit 1
}
status=0
"$@" || status=$?
echo "$status" >"$dir/exit-status"
exit "$status"
