#!/usr/bin/env python3
"""在隔离 X11 桌面逐帧读取画面编号，交替运行指定版本的同一播放器。"""
import argparse
import json
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

import dbus
from Xlib import X, display

common = runpy.run_path(str(Path(__file__).with_name("compare-players.py")))
child, wait, check = (common[k] for k in ("child", "await_value", "check"))
interface = common["PLAYER"]
WINDOW = (1080, 680)
FRAME_BITS = 8
FRAME_MODULUS = 1 << FRAME_BITS
BANDS = FRAME_BITS + 2
BAND = 960 // BANDS


def fixture(path, fps, height):
    frames = bytearray()
    for i in range(10 * fps):
        row = [16] + [235 if i & (1 << bit) else 16 for bit in range(FRAME_BITS)] + [235]
        frames.extend(b"".join(bytes([v]) * (160 // BANDS) for v in row) * 90)
        frames.extend(bytes([128]) * (160 * 90 // 2))
    sp.run(["gst-launch-1.0", "-q", "fdsrc", "!", "rawvideoparse", "format=i420",
            "width=160", "height=90", f"framerate={fps}/1", "!", "videoscale", "method=0",
            "!", f"video/x-raw,width={height * 16 // 9},height={height}", "!", "vp8enc", "deadline=1",
            "cpu-used=16", "threads=4", f"keyframe-max-dist={fps}", "!", "webmmux", "!", "filesink",
            f"location={path}"], input=frames, check=True, timeout=90)


def frame_id(window):
    span = (BANDS - 1) * BAND
    x = (WINDOW[0] - span) // 2
    data = window.get_image(x, WINDOW[1] // 2, span + 1, 1, X.ZPixmap, 0xffffff).data
    row = data[::4 * BAND]
    if row[0] > 35 or row[-1] < 220:
        return None
    return sum((value > 128) << bit for bit, value in enumerate(row[1:-1]))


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
        start = monotonic()
        changes = advanced = samples = 0
        while monotonic() - start < 3:
            value = frame_id(window)
            if value is None:
                sp.run(["import", "-window", str(window.id), str(root / "bad.png")])
            check(value is not None, "未读到帧号标记")
            samples += 1
            if value != last:
                changes += 1
                advanced += (value - last) % FRAME_MODULUS
                last = value
            sleep(.003)
        elapsed = monotonic() - start
        playing = common["cpu_seconds"](app.pid) - cpu
        check(samples > 2 * fps * elapsed, "采样速度不足")
        check(abs(advanced - fps * elapsed) < fps * .2, f"帧号推进异常 {advanced}")
        rss = int(Path(f"/proc/{app.pid}/statm").read_text().split()[1]) * os.sysconf("SC_PAGE_SIZE")
        player.Pause()
        wait(lambda: props.Get(interface, "PlaybackStatus"), lambda v: v == "Paused")
        track = props.Get(interface, "Metadata")["mpris:trackid"]
        start = monotonic()
        player.SetPosition(track, 7_000_000)
        while frame_id(window) != (7 * fps) % FRAME_MODULUS:
            check(monotonic() - start < 3, "暂停跳转未显示目标帧")
            sleep(.003)
        seek = monotonic() - start
        sleep(.3)
        cpu = common["cpu_seconds"](app.pid)
        sleep(2)
        paused = common["cpu_seconds"](app.pid) - cpu
        check(frame_id(window) == (7 * fps) % FRAME_MODULUS, "暂停后帧号发生变化")
        check(abs(props.Get(interface, "Position") - 7_000_000) < 100_000, "暂停位置不符")
        dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
        check(app.wait(timeout=5) == 0, "播放器退出失败")
    return dict(exe=str(exe), fps=fps, changes=changes, advanced=advanced, samples=samples,
                visible_fps=round(changes / elapsed, 2), startup_ms=round(startup * 1000),
                seek_ms=round(seek * 1000), cpu_pct=round(100 * playing / elapsed, 1),
                paused_pct=round(50 * paused, 1), rss_mib=round(rss / 2**20, 1))


def run(args):
    root = args.isolated
    os.environ.update(XDG_RUNTIME_DIR=str(root), XDG_CACHE_HOME=str(root / "cache"),
                      XDG_DATA_HOME=str(root / "data"), GDK_BACKEND="x11", GSK_RENDERER="cairo",
                      LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3")
    os.environ.pop("WAYLAND_DISPLAY", None)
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
    if args.isolated:
        run(args)
    else:
        root = Path(tempfile.mkdtemp(prefix="vp-playback-"))
        print(f"测试记录位于 {root}", file=sys.stderr)
        config = root / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1200x800x24", "dbus-run-session",
                          f"--config-file={config}", "--", sys.executable, __file__, "--isolated", root,
                          *sys.argv[1:]]))
