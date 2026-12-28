#!/usr/bin/env python3
"""用 Qt 参照检查各主题的窗口按钮和文件名滚动。"""
import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from time import sleep

import dbus
from PIL import Image, ImageChops
from Xlib import X, display

ui = runpy.run_path(str(Path(__file__).with_name("check-player-ui.py")))
xdo, check, child, wait = (ui[k] for k in ("xdo", "check", "child", "wait"))
THEMES = {"dark": (44, 934, 978), "light": (44, 933, 977),
          "xp": (28, 958, 983), "macos": (28, 57, 17)}


def setup(root, theme, name):
    for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
        (root / key).mkdir(mode=0o700)
        os.environ[key] = str(root / key)
    config = root / "XDG_CONFIG_HOME"
    if name == "cpp":
        (config / "gyl30").mkdir()
        (config / "gyl30/VideoPlayer.conf").write_text(f"[appearance]\ntheme={theme}\n")
        return Path(os.getenv("VP_CPP_PLAYER", "build/VideoPlayer"))
    folder = config / f"videoplayer-{name}"
    folder.mkdir()
    (folder / "library.json").write_text(json.dumps({"theme": theme}))
    return Path(os.getenv("CARGO_TARGET_DIR", "target")) / "debug" / f"player-{name}"


def exercise(folder, screen, bus, theme, name, clip):
    height, maximize, close = THEMES[theme]
    dest = ui["service"] if name == "cpp" else ui["service"] + "_" + name.replace("-", "_")
    root = folder / theme / name
    root.mkdir(parents=True)
    exe = setup(root, theme, name)
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    with child(root / "player.log", exe, clip) as process:
        def window():
            check(process.poll() is None, f"{name} 提前退出")
            ids = xdo("search", "--onlyvisible", "--pid", process.pid)
            if not ids and name == "makepad":
                ids = xdo("search", "--onlyvisible", "--name", "视频播放器|VideoPlayer")
            return max((screen.create_resource_object("window", int(v)) for v in ids),
                       key=lambda w: w.get_geometry().width, default=None)

        wait(lambda: bus.name_has_owner(dest))
        obj = bus.get_object(dest, "/org/mpris/MediaPlayer2")
        player = dbus.Interface(obj, ui["interface"])
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        status = lambda: str(props.Get(ui["interface"], "PlaybackStatus"))
        wait(status, lambda v: v == "Playing")
        player.Pause()
        wait(status, lambda v: v == "Paused")
        win = wait(window)
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
        xdo("windowsize", win.id, 1000, 650, "windowmove", win.id, 70, 70)
        xdo("mousemove", 15, 15)
        wait(lambda: win.get_geometry().width == 1000)
        wait(lambda: clip.name in " ".join(xdo("getwindowname", win.id)))

        def snap(tag):
            xroot = screen.screen().root
            pos = xroot.translate_coords(win, 0, 0)
            data = xroot.get_image(pos.x, pos.y, 1000, height, X.ZPixmap, 0xffffff)
            image = Image.frombytes("RGB", (1000, height), data.data, "raw", "BGRX")
            image.save(root / f"{tag}.png")
            return image

        sleep(.65)
        center = (180, 0, 810, height)
        frames = []
        for n in range(4):
            frames.append(snap(f"long-{n}").crop(center).tobytes())
            sleep(.41)
        short = folder / "短片.webm"
        player.OpenUri(short.as_uri())
        wait(lambda: short.name in " ".join(xdo("getwindowname", win.id)))
        sleep(.55)
        first = snap("short")
        sleep(.48)
        still = first.crop(center).tobytes() == snap("short-2").crop(center).tobytes()
        player.Stop()
        wait(status, lambda v: v == "Stopped")
        sleep(.55)
        empty = snap("empty")
        with Image.open(folder / theme / "cpp" / "empty.png") as baseline:
            diff = ImageChops.difference(baseline, empty)
            changed = sum(any(rgb) for rgb in diff.getdata())
        print(name, theme, f"空标题差异 {changed}/{1000*height}，长标题 {len(set(frames))} 帧，短标题静止 {still}", flush=True)
        check(len(set(frames)) >= 3, "长标题没有持续滚动")
        check(still and first.crop(center).tobytes() != empty.crop(center).tobytes(), "短标题异常")
        check(changed < 1000 * height // 2, "主题与 Qt 不匹配")

        def click(x):
            xdo("mousemove", "--window", win.id, x, height // 2, "sleep", ".2", "click", 1)
            sleep(.4)

        click(maximize)
        width = wait(lambda: win.get_geometry().width, lambda w: w > 1000)
        click(maximize if theme == "macos" else width - 1000 + maximize)
        wait(lambda: win.get_geometry().width, lambda w: w == 1000)
        click(close)
        check(process.wait(timeout=6) == 0, "关闭失败")


def run(folder, names, themes):
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb", GDK_BACKEND="x11",
                      GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1", XDG_RUNTIME_DIR=str(folder))
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ.pop("WAYLAND_SOCKET", None)
    clip = folder / ("第01场-春江花月夜-花絮-A长镜头-02-未剪辑片段-B镜头-03-演示文件-" * 2 + "终.webm")
    sp.run(["gst-launch-1.0", "-q", "videotestsrc", "num-buffers=600", "pattern=black", "!",
            "video/x-raw,width=320,height=180,framerate=15/1", "!", "vp8enc", "deadline=1",
            "!", "webmmux", "!", "filesink", f"location={clip}"], check=True, timeout=30)
    shutil.copyfile(clip, folder / "短片.webm")
    wm = ["openbox"] if shutil.which("openbox") else [
        "compiz", "--sm-disable", "core", "composite", "opengl", "place", "move", "resize"]
    with child(folder / "wm.log", *wm):
        sleep(.75)
        screen = display.Display()
        bus = dbus.SessionBus()
        failures = []
        for theme in themes:
            for name in ["cpp", *names]:
                try:
                    exercise(folder, screen, bus, theme, name, clip)
                except (RuntimeError, sp.TimeoutExpired, dbus.DBusException) as error:
                    print(name, theme, error, flush=True)
                    failures.append(f"{name}/{theme}")
        check(not failures, f"标题栏检查失败 {failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("names", nargs="*")
    parser.add_argument("--theme", choices=THEMES, action="append")
    parser.add_argument("--isolated", type=Path)
    args = parser.parse_args()
    names = args.names or ui["frontends"]
    check(set(names) <= set(ui["frontends"] + ["cpp"]), "前端名无效")
    if args.isolated:
        run(args.isolated, [n for n in names if n != "cpp"], args.theme or THEMES)
    else:
        work = Path(tempfile.mkdtemp(prefix="vp-themes-"))
        print(f"主题截图保存在 {work}", flush=True)
        config = work / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24", "dbus-run-session",
                          f"--config-file={config}", "--", sys.executable, __file__,
                          "--isolated", work, *sys.argv[1:]]))
