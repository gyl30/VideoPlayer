#!/usr/bin/env python3
"""暂停 4K60 视频，逐张核对进度条缩略图并测量悬停到显示的耗时。"""
import argparse
import json
import os
from pathlib import Path
import runpy
import sys
from time import monotonic, sleep

import dbus
import psutil
from Xlib import X, display
from Xlib.ext import xtest

from benchmark_decoder import detect, prepare
from benchmark_video import BANDS, WINDOW, configure_desktop, fixture, frame_id, isolated_session

bench = runpy.run_path(str(Path(__file__).with_name("benchmark-frontends.py")))
wait, check, PLAYER = (bench[key] for key in ("wait", "check", "PLAYER"))
SERVICE = bench["common"]["SERVICE"] + "_slint"


def thumbnail(win, x):
    band = 208 // BANDS
    row = win.get_image(x - 104 + band // 2, 490, 208, 1, X.ZPixmap, 0xffffff).data[::4 * band]
    if row[0] > 35 or row[-1] < 220:
        return None
    return sum((v > 128) << bit for bit, v in enumerate(row[1:-1]))


def measure(folder, exe, clip, bus, screen, leave):
    env = os.environ | prepare(folder, "slint", False)
    env["VP_PREVIEW_TRACE"] = "1"
    xtest.fake_input(screen, X.MotionNotify, x=1150, y=40)
    screen.sync()
    with bench["child"](folder / "player.log", exe, clip, env=env) as app:
        win = bench["find_window"](screen, app.pid, WINDOW)
        wait(lambda: frame_id(win), lambda n: n is not None)
        wait(lambda: bus.name_has_owner(SERVICE))
        obj = bus.get_object(SERVICE, "/org/mpris/MediaPlayer2")
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        dbus.Interface(obj, PLAYER).Pause()
        wait(lambda: props.Get(PLAYER, "PlaybackStatus") == "Paused")
        sleep(.4)
        paused = frame_id(win)
        check(paused is not None, "暂停帧不可见")
        origin = screen.screen().root.translate_coords(win, 0, 0)
        proc = psutil.Process(app.pid)

        def move(x, y):
            xtest.fake_input(screen, X.MotionNotify, x=origin.x + x, y=origin.y + y)
            screen.flush()

        def open_files():
            return sum(file.path == str(clip) for file in proc.open_files())

        initial = open_files()
        check(initial > 0, "未检测到主视频文件")

        def hover(second):
            x = round(88 + (WINDOW[0] - 176) * second / 10)
            start = monotonic()
            move(x, 598)
            while (frame := thumbnail(win, x)) != second * 60:
                check(monotonic() - start < 4, f"第 {second} 秒预览超时，读到 {frame}")
                sleep(.003)
            return round(1000 * (monotonic() - start), 1), x

        cpu = bench["cpu_seconds"](proc)
        times = []
        for second in range(2, 9):
            elapsed, x = hover(second)
            times.append(elapsed)
            if leave or second == 8:
                move(x, 200)
                wait(lambda: thumbnail(win, x) != second * 60)
                sleep(.1)
        sleep(1.5)
        used = bench["cpu_seconds"](proc) - cpu
        check(open_files() == initial, "移开后预览仍占用视频文件")
        rss = round(proc.memory_info().rss / 2**20, 1)
        check(frame_id(win) == paused and props.Get(PLAYER, "PlaybackStatus") == "Paused", "悬停改变主画面")
        hover(1)
        dbus.Interface(obj, bench["ROOT"]).Quit()
        check(app.wait(timeout=6) == 0, "播放器退出异常")
        log = (folder / "player.log").read_text(errors="replace").splitlines()
        previews = {line.split()[1] for line in log if line.startswith(("preview ffmpeg ", "preview gstreamer "))}
        return dict(ms=times, cpu_ms=round(1000 * used), idle_mib=rss, decoder=detect(folder, "slint"),
                    preview=sorted(previews))


def run(args):
    root = args.isolated
    configure_desktop(root)
    clip = root / "frames.mkv"
    fixture(clip, 60, 2160, h264=True)
    bus, screen = dbus.SessionBus(), display.Display()
    with bench["window_manager"](root, nvidia=False):
        sleep(.8)
        for trial in range(args.rounds + 1):
            for i, exe in enumerate(args.players):
                folder = root / f"{trial}-{i}"
                folder.mkdir()
                row = measure(folder, exe, clip, bus, screen, args.leave)
                print(json.dumps(dict(trial=trial, exe=str(exe), leave=args.leave, **row)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("players", nargs="+", type=Path)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--leave", action="store_true", help="每次预览后移开指针再返回")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    options = parser.parse_args()
    if options.rounds < 0:
        parser.error("轮次不能为负数")
    if not options.isolated:
        sys.exit(isolated_session("vp-preview-"))
    run(options)
