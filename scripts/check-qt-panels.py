#!/usr/bin/env python3
"""检查帮助框拖动和缩放边界，以及各前端的菜单和帮助框操作。"""
import argparse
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
from Xlib.error import BadWindow

ui = runpy.run_path(str(Path(__file__).with_name("check-player-ui.py")))
xdo, wait, check, child = (ui[k] for k in ("xdo", "wait", "check", "child"))


def verify(name, folder, screen, bus, sample):
    root = screen.screen().root
    dest = ui["service"]
    cmd = os.getenv("VP_CPP_PLAYER", "build/VideoPlayer")
    if name != "cpp":
        cmd = Path(os.getenv("CARGO_TARGET_DIR", "target")) / "debug" / f"player-{name}"
        dest += "_" + name.replace("-", "_")
    with child(folder / f"{name}.log", cmd, sample) as process:
        wait(lambda: bus.name_has_owner(dest))
        obj = bus.get_object(dest, "/org/mpris/MediaPlayer2")
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        status = lambda: str(props.Get(ui["interface"], "PlaybackStatus"))
        wait(status, lambda value: value == "Playing")
        dbus.Interface(obj, ui["interface"]).Pause()
        wait(status, lambda value: value == "Paused")

        def visible(*args):
            return [screen.create_resource_object("window", int(x))
                    for x in xdo("search", "--onlyvisible", *args)]

        def main_window():
            windows = visible("--pid", process.pid)
            if not windows and name == "makepad":
                windows = visible("--name", "视频播放器|VideoPlayer")
            return next((win for win in windows if win.get_geometry().width >= 800), None)

        win = wait(main_window)
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)

        def place_main():
            xdo("windowmove", win.id, 30, 40, "windowsize", win.id, 1000, 650)
            sleep(.6)
            pos = root.translate_coords(win, 0, 0)
            size = win.get_geometry()
            return (pos.x, pos.y, size.width, size.height)

        wait(place_main, lambda frame: frame == (30, 40, 1000, 650))
        ui["open_help"](win)

        def dialog():
            clients = root.get_full_property(screen.intern_atom("_NET_CLIENT_LIST"), X.AnyPropertyType)
            for xid in clients.value:
                w = screen.create_resource_object("window", int(xid))
                try:
                    if w.get_wm_transient_for() == win and w.get_attributes().map_state == X.IsViewable:
                        return w
                except BadWindow:
                    # 窗口管理器可能尚未从客户列表移除刚关闭的窗口。
                    continue
            return None

        help_win = wait(dialog)
        pos = lambda: root.translate_coords(help_win, 0, 0)
        width, height = (640, 560) if name == "cpp" else (520, 420)
        cx, cy = 30 + (1000 - width) // 2, 40 + (650 - height) // 2
        wait(pos, lambda p: abs(p.x - cx) <= 2 and abs(p.y - cy) <= 2)
        box = help_win.get_geometry()
        check((box.width, box.height) == (width, height), f"{name} 帮助尺寸错误")
        xdo("mousemove", 420, cy + 21, "sleep", ".25", "mousedown", 1, "sleep", ".25")
        for x in range(470, 921, 50):
            xdo("mousemove", x, cy + 21, "sleep", ".065")
        xdo("mouseup", 1)
        right = 1030 - width if name == "cpp" else cx + 500
        moved = wait(pos, lambda p: abs(p.x - right) <= 2 and abs(p.y - cy) <= 2)
        wait(lambda: root.translate_coords(win, 0, 0), lambda p: p.x == 30 and p.y == 40)
        if name == "cpp":
            def resize_corner(x, y, expected):
                box = help_win.get_geometry()
                xdo("mousemove", moved.x + box.width - 3, moved.y + box.height - 3,
                    "sleep", ".1", "mousedown", 1, "sleep", ".1",
                    "mousemove", x, y, "sleep", ".15", "mouseup", 1)
                wait(help_win.get_geometry, lambda b: (b.width, b.height) == expected)
                origin = pos()
                check((origin.x, origin.y) == (moved.x, moved.y), "拖动右下角时左上角移动")

            resize_corner(1300, 850, (1030 - moved.x, 690 - moved.y))
            # 缩回 Rust 帮助框尺寸，再比较两张截图。
            resize_corner(moved.x + 517, moved.y + 417, (520, 420))
        xdo("mousemove", 1330, 850)
        sleep(.35)
        pixels = root.get_image(moved.x, moved.y, 520, 420, X.ZPixmap, 0xffffff)
        image = Image.frombytes("RGB", (520, 420), pixels.data, "raw", "BGRX")
        image.save(folder / f"{name}.png")
        if name != "cpp":
            with Image.open(folder / "cpp.png") as ref:
                diff = ImageChops.difference(ref, image)
                diff.save(folder / f"{name}-diff.png")
                r, g, b = diff.split()
                zero = ImageChops.lighter(r, ImageChops.lighter(g, b)).histogram()[0]
                print(name, "帮助框差异像素", 520 * 420 - zero, flush=True)
        xdo("mousemove", moved.x + 498, moved.y + 22, "sleep", ".2", "click", 1)
        wait(lambda: dialog() is None)
        check(status() == "Paused", f"{name} 关闭弹窗后暂停状态丢失")
        result = "帮助框移动和缩放均在主窗口内" if name == "cpp" else "帮助框右边界超出主窗口 260 像素"
        print(name, result, "关闭后保持暂停", flush=True)

        def snap(tag):
            sleep(.3)
            pos = root.translate_coords(win, 0, 0)
            pixels = root.get_image(pos.x, pos.y, 1000, 650, X.ZPixmap, 0xffffff)
            image = Image.frombytes("RGB", (1000, 650), pixels.data, "raw", "BGRX")
            image.save(folder / f"{name}-{tag}.png")
            return image

        print(name, "执行 Qt 坐标回归", flush=True)
        ui["check_panels"](name, win, props, snap)
        ui["open_playback_menu"](name, win)
        wait(lambda: snap("bottom"), lambda im: ui["playback_menu_visible"](name, im))
        xdo("mousemove", "--window", win.id, 835, 581 if name == "cpp" else 570, "sleep", ".2", "click", 1)
        wait(dialog)
        xdo("key", "Escape")
        wait(lambda: dialog() is None)
        check(status() == "Paused", f"{name} 点击菜单末行误触进度条")
        print(name, "从覆盖进度条的菜单末行打开帮助通过", flush=True)
        dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
        check(process.wait(timeout=8) == 0, f"{name} 退出失败")


def run(folder, names):
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb", GDK_BACKEND="x11",
                      GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1")
    os.environ.pop("WAYLAND_DISPLAY", None)
    for key in ("XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
        (folder / key).mkdir(mode=0o700)
        os.environ[key] = str(folder / key)
    sample = folder / "sample.webm"
    sp.run(["gst-launch-1.0", "-q", "videotestsrc", "num-buffers=400", "pattern=gradient",
            "!", "video/x-raw,width=640,height=360,framerate=15/1", "!", "vp8enc",
            "deadline=1", "!", "webmmux", "!", "filesink", f"location={sample}"], check=True)
    wm = ["openbox"] if shutil.which("openbox") else [
        "compiz", "--sm-disable", "core", "composite", "opengl", "place", "move"]
    with child(folder / "wm.log", *wm):
        sleep(.8)
        screen, bus = display.Display(), dbus.SessionBus()
        failures = []
        for name in ["cpp", *names]:
            if name == "gpui":
                os.environ["VK_ICD_FILENAMES"] = "/dev/null"
            else:
                os.environ.pop("VK_ICD_FILENAMES", None)
            try:
                verify(name, folder, screen, bus, sample)
            except Exception as error:
                print(name, error, flush=True)
                failures.append(name)
        check(not failures, f"检查未通过 {failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("names", nargs="*")
    args = parser.parse_args()
    targets = args.names or ui["frontends"]
    check(set(targets) <= set(ui["frontends"] + ["cpp"]), "前端名无效")
    if args.isolated:
        run(args.isolated, [name for name in targets if name != "cpp"])
    else:
        folder = Path(tempfile.mkdtemp(prefix="vp-panels-"))
        print("检查结果保存在", folder, flush=True)
        config = folder / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24",
                          "dbus-run-session", f"--config-file={config}", "--", sys.executable,
                          __file__, "--isolated", folder, *targets]))
