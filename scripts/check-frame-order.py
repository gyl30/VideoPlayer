#!/usr/bin/env python3
"""用独立的 SDL 窗口检查 X11 读回顺序，不启动播放器。"""
import argparse
import json
from pathlib import Path
import runpy
import shlex
import subprocess as sp
import sys
from time import monotonic, sleep

from Xlib import display

from benchmark_video import configure_desktop, frame_id, isolated_session

bench = runpy.run_path(str(Path(__file__).with_name("benchmark-frontends.py")))


def run(args):
    root = args.isolated
    configure_desktop(root, nvidia=args.nvidia)
    exe = root / "counter"
    flags = sp.check_output(["pkg-config", "--cflags", "--libs", "sdl2", "gl"], text=True)
    sp.run(["cc", "-O2", Path(__file__).with_name("frame-counter.c"), "-o", exe, *shlex.split(flags)], check=True)
    screen = display.Display()
    desktop = screen.screen()
    size = desktop.width_in_pixels, desktop.height_in_pixels
    with bench["window_manager"](root, nvidia=args.nvidia):
        sleep(.8)
        with bench["child"](root / "counter.log", exe) as app:
            window = bench["find_window"](screen, app.pid, size)
            surfaces = {"window": window, "root": desktop.root}
            last = {}
            reversals = []
            samples = 0
            start = monotonic()
            while last.get("window", 0) < 2100:
                if app.poll() is not None or monotonic() - start > 60:
                    raise RuntimeError(f"计数器未完成，最后读数 {last}")
                for name, surface in surfaces.items():
                    value = frame_id(surface, size)
                    if value is None and name not in last:
                        continue
                    if value is None or value >= 2400:
                        raise RuntimeError(f"{name} 帧号无效 {value}")
                    if value < last.get(name, 0):
                        reversals.append([name, last[name], value])
                    last[name] = value
                samples += 1
                sleep(.002)
            elapsed = monotonic() - start
            print(json.dumps(dict(samples=samples, seconds=round(elapsed, 2), last=last, reversals=reversals)))
            if samples <= 120 * elapsed or last.get("root", 0) < 2000:
                raise RuntimeError("采样不足或桌面没有显示计数器")
            return int(bool(reversals))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nvidia", action="store_true", help="使用隔离的 NVIDIA Xwayland 桌面")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if not args.isolated:
        sys.exit(isolated_session("vp-counter-", nvidia=args.nvidia))
    sys.exit(run(args))
