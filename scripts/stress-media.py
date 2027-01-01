#!/usr/bin/env python3
"""在隔离桌面验证本地视频长播、倍速和连续切换。输入应有持续变化的画面。"""
import argparse
import json
import os
from math import isfinite
from pathlib import Path
import runpy
import sys
from time import monotonic, sleep
from urllib.parse import unquote, urlsplit

import dbus
import psutil
from Xlib import X, display

from benchmark_decoder import prepare
from benchmark_video import WINDOW, configure_desktop, isolated_session

bench = runpy.run_path(str(Path(__file__).with_name("benchmark-frontends.py")))
child, wait, check, PLAYER = (bench[k] for k in ("child", "wait", "check", "PLAYER"))


def run(args):
    root = args.isolated
    configure_desktop(root, nvidia=args.nvidia)
    frontend = "slint" if args.slint else "cpp"
    env = os.environ | prepare(root, frontend, args.hardware)
    env.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb")
    bus, screen = dbus.SessionBus(), display.Display()
    service = bench["common"]["SERVICE"] + ("_slint" if args.slint else "")
    with bench["window_manager"](root, nvidia=args.nvidia):
        sleep(.8)
        with child(root / "player.log", args.slint or args.cpp, *args.files, env=env) as app:
            win = bench["find_window"](screen, app.pid, WINDOW)
            wait(lambda: bus.name_has_owner(service))
            obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
            player = dbus.Interface(obj, PLAYER)
            props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
            process = psutil.Process(app.pid)

            def resources():
                values = dict(rss_mib=round(process.memory_info().rss / 2**20, 1),
                              threads=process.num_threads(), fds=process.num_fds())
                if args.nvidia:
                    memory = bench["graphics_memory"](app.pid)["memory"]
                    values["vram_mib"] = int(memory.removesuffix(" MiB"))
                return values

            def position():
                return int(props.Get(PLAYER, "Position")) / 1e6

            def picture():
                return win.get_image(300, 200, 440, 220, X.ZPixmap, 0xffffff).data[::16]

            def sample(index):
                wait(lambda: props.Get(PLAYER, "Metadata").get("xesam:url"),
                     lambda u: u and unquote(urlsplit(u).path) == str(args.files[index]))
                wait(lambda: props.Get(PLAYER, "PlaybackStatus") == "Playing")
                wait(position, lambda t: t > 0)
                first = picture()
                wait(picture, lambda p: p != first)

            sample(0)
            index, step = 0, 1
            for count in range(args.switches):
                if not 0 <= index + step < len(args.files):
                    step = -step
                index += step
                start = monotonic()
                (player.Next if step > 0 else player.Previous)()
                command_ms = round(1000 * (monotonic() - start), 1)
                sample(index)
                print(json.dumps(dict(switch=count + 1, index=index, command_ms=command_ms, ms=round(1000 * (monotonic() - start)),
                                      **resources())), flush=True)

            if args.seconds:
                low, high = (float(props.Get(PLAYER, key)) for key in ("MinimumRate", "MaximumRate"))
                expected = min(high, max(low, args.rate))
                props.Set(PLAYER, "Rate", dbus.Double(args.rate))
                wait(lambda: float(props.Get(PLAYER, "Rate")), lambda value: abs(value - expected) < 1e-6)
                sleep(.5)
                start, initial = monotonic(), position()
                previous = initial
                while monotonic() - start < args.seconds:
                    sleep(min(10, max(.25, args.seconds - (monotonic() - start))))
                    first = picture()
                    wait(picture, lambda p: p != first)
                    t = position()
                    elapsed = monotonic() - start
                    check(props.Get(PLAYER, "PlaybackStatus") == "Playing" and t > previous, "播放停滞或倒退")
                    check(abs(t - initial - elapsed * expected) < max(.5, elapsed * expected * .03), "播放进度与倍速不符")
                    previous = t
                    print(json.dumps(dict(requested_rate=args.rate, rate=expected,
                                          seconds=round(elapsed, 2), position=round(t, 3),
                                          **resources())), flush=True)
            dbus.Interface(obj, bench["ROOT"]).Quit()
            check(app.wait(timeout=5) == 0, "退出失败")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", type=Path, nargs="+")
    frontend = parser.add_mutually_exclusive_group()
    frontend.add_argument("--slint", type=Path, help="Rust Slint 可执行文件")
    frontend.add_argument("--cpp", type=Path, default=Path("build/VideoPlayer"))
    parser.add_argument("--seconds", type=int, default=0)
    parser.add_argument("--switches", type=int, default=0)
    parser.add_argument("--rate", type=float, default=1)
    parser.add_argument("--hardware", action="store_true")
    parser.add_argument("--nvidia", action="store_true")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    args.files = [file.resolve(strict=True) for file in args.files]
    if args.switches and (len(args.files) < 2 or len(set(args.files)) != len(args.files)):
        parser.error("切换需要至少两个文件，路径不能重复")
    if min(args.seconds, args.switches) < 0 or not (args.seconds or args.switches) or not isfinite(args.rate) or args.rate <= 0:
        parser.error("请指定正时长或切换次数，倍速应为正数，超出范围按播放器公布的上下限检查")
    if not args.isolated:
        sys.exit(isolated_session("vp-media-", nvidia=args.nvidia))
    run(args)
