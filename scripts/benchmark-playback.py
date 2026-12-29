#!/usr/bin/env python3
"""在隔离 X11 桌面逐帧读取画面编号，交替运行指定版本的同一播放器。"""
import argparse
import json
import os
from pathlib import Path
import runpy
import sys
from time import monotonic, sleep

import dbus
from Xlib import display

from benchmark_video import (WINDOW, configure_desktop, fixture,
                             frame_id, isolated_session, sample_frames)

common = runpy.run_path(str(Path(__file__).with_name("compare-players.py")))
child, wait, check = (common[k] for k in ("child", "await_value", "check"))
interface = common["PLAYER"]


def measure(root, exe, clip, fps, bus, screen):
    root.mkdir(mode=0o700)
    os.environ["XDG_CONFIG_HOME"] = str(root)
    service = common["SERVICE"] + "_" + exe.name.removeprefix("player-")
    begin = monotonic()
    with child(root / "player.log", exe, clip) as app:
        title = "视频播放器|VideoPlayer" if exe.name == "player-makepad" else None
        window = common["window_for"](app.pid, screen, WINDOW, title=title)
        wait(window.get_geometry, lambda box: (box.width, box.height) == WINDOW)
        wait(lambda: frame_id(window), lambda value: value is not None)
        startup = monotonic() - begin
        wait(lambda: bus.name_has_owner(service))
        obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
        player = dbus.Interface(obj, interface)
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        sleep(.6)
        last = wait(lambda: frame_id(window), lambda value: value is not None)
        cpu = common["cpu_seconds"](app.pid)
        data = sample_frames(window, WINDOW, last, 3, fps, screenshot=root / "bad.png")
        playing = common["cpu_seconds"](app.pid) - cpu
        elapsed, advanced = data.pop("elapsed"), data["advanced"]
        check(abs(advanced - fps * elapsed) < fps * .2, f"帧号推进异常 {advanced}")
        rss = int(Path(f"/proc/{app.pid}/statm").read_text().split()[1]) * os.sysconf("SC_PAGE_SIZE")
        player.Pause()
        wait(lambda: props.Get(interface, "PlaybackStatus"), lambda v: v == "Paused")
        track = props.Get(interface, "Metadata")["mpris:trackid"]
        start = monotonic()
        player.SetPosition(track, 7_000_000)
        while frame_id(window) != 7 * fps:
            check(monotonic() - start < 3, "暂停跳转未显示目标帧")
            sleep(.003)
        seek = monotonic() - start
        sleep(.3)
        cpu = common["cpu_seconds"](app.pid)
        sleep(2)
        paused = common["cpu_seconds"](app.pid) - cpu
        check(frame_id(window) == 7 * fps, "暂停后帧号发生变化")
        check(abs(props.Get(interface, "Position") - 7_000_000) < 100_000, "暂停位置不符")
        dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
        check(app.wait(timeout=5) == 0, "播放器退出失败")
    return dict(exe=str(exe), fps=fps, **data,
                visible_fps=round(data["changes"] / elapsed, 2), startup_ms=round(startup * 1000),
                seek_ms=round(seek * 1000), cpu_pct=round(100 * playing / elapsed, 1),
                paused_pct=round(50 * paused, 1), rss_mib=round(rss / 2**20, 1))


def run(args):
    root = args.isolated
    configure_desktop(root)
    clip = root / "frames.webm"
    fixture(clip, args.fps, args.height)
    bus, screen = dbus.SessionBus(), display.Display()
    with child(root / "wm.log", "compiz", "--sm-disable", "core", "composite", "opengl", "place"):
        sleep(.7)
        for j, exe in enumerate(args.players):
            measure(root / f"warm-{j}", exe, clip, args.fps, bus, screen)
        for i in range(args.rounds):
            for j, exe in enumerate(args.players):
                result = measure(root / f"{i}-{j}", exe, clip, args.fps, bus, screen)
                print(json.dumps(dict(result, height=args.height)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("players", type=Path, nargs="+")
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--fps", type=int, choices=(24, 30, 60), default=60)
    parser.add_argument("--height", type=int, choices=(540, 1080), default=1080,
                        help="16:9 样片高度，用于对比纹理放大与缩小")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("轮数必须为正数")
    if not args.isolated:
        sys.exit(isolated_session("vp-playback-"))
    sys.exit(run(args))
