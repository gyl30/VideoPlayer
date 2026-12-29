#!/usr/bin/env python3
import argparse
import os
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from contextlib import contextmanager
from pathlib import Path
from time import sleep

from PIL import Image, ImageChops
from Xlib import X, display

ui = runpy.run_path(str(Path(__file__).with_name("check-player-ui.py")))
xdo, check, child, wait = (ui[k] for k in ("xdo", "check", "child", "wait"))


@contextmanager
def window(folder, screen, name):
    exe = (os.getenv("VP_CPP_PLAYER", "build/VideoPlayer") if name == "cpp" else
           Path(os.getenv("CARGO_TARGET_DIR", "target")) / "debug" / f"player-{name}")
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    with child(folder / f"{name}.log", exe) as process:
        def windows():
            check(process.poll() is None, f"{name} 提前退出")
            ids = xdo("search", "--onlyvisible", "--pid", process.pid)
            if not ids and name == "makepad":
                ids = xdo("search", "--onlyvisible", "--name", "视频播放器|VideoPlayer")
            return [screen.create_resource_object("window", int(i)) for i in ids]

        win = max(wait(windows), key=lambda w: w.get_geometry().width)
        root = screen.screen().root
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
        def geometry():
            box = win.get_geometry()
            point = root.translate_coords(win, 0, 0)
            return point.x, point.y, box.width, box.height

        yield process, win, root, geometry


def restore(folder, screen, name):
    normal = (81, 93, 872, 518)
    for phase in range(3):
        with window(folder, screen, name) as (process, win, root, geometry):
            def maximize():
                xdo("mousemove", "--window", win.id, geometry()[2] - 66, 22, "sleep", ".2", "click", 1)

            sleep(.7)
            print(name, phase, geometry(), flush=True)
            if phase == 0:
                wait(geometry, lambda box: box == (149, 119, 1080, 680))
                xdo("windowsize", win.id, *normal[2:], "windowmove", win.id, *normal[:2])
            if phase == 2:
                wait(geometry, lambda box: box[2:] == (1380, 920))
                maximize()
            wait(geometry, lambda box: box == normal)
            sleep(.4)
            if phase == 1:
                maximize()
                wait(geometry, lambda box: box[2:] == (1380, 920))
            sleep(.4)
            xdo("key", "alt+F4")
            check(process.wait(timeout=6) == 0, f"{name} 关闭异常")
    print(name, "窗口恢复通过", flush=True)


def exercise(folder, screen, name):
    with window(folder, screen, name) as (process, win, root, geometry):
        wait(win.get_geometry, lambda box: (box.width, box.height) == (1080, 680))
        xdo("windowsize", win.id, 1000, 650, "windowmove", win.id, 70, 70)
        xdo("mousemove", 15, 15)

        def buttons_ready():
            x, y, width, _ = geometry()
            pixels = root.get_image(x + width - 132, y + 12, 132, 20, X.ZPixmap, 0xffffff)
            strip = Image.frombytes("RGB", (132, 20), pixels.data, "raw", "BGRX")
            return all(strip.crop((i, 0, i + 18, 20)).getextrema()[0][1] > 130 for i in (13, 57, 101))

        def click(x, times=1):
            wait(buttons_ready)
            xdo("mousemove", "--window", win.id, x, 22, "sleep", ".15",
                "click", "--repeat", times, "--delay", 100, 1)
            sleep(.4)

        def drag(x, y):
            xdo("mousemove", "--window", win.id, x, y, "sleep", ".12",
                "mousedown", 1, "sleep", ".15")
            for _ in range(6):
                xdo("mousemove_relative", 12, 8)
                sleep(.05)
            xdo("mouseup", 1)
            sleep(.35)

        def painted():
            x, y, width, height = geometry()
            if (width, height) != (1000, 650):
                return None
            pixels = root.get_image(x, y, width, 44, X.ZPixmap, 0xffffff)
            image = Image.frombytes("RGB", (width, 44), pixels.data, "raw", "BGRX")
            return image if has_icon(image) else None

        def has_icon(image):
            return any(b > r + 50 for r, g, b in image.crop((14, 9, 40, 35)).getdata())

        def resized(label, accept):
            try:
                return wait(geometry, lambda box: accept(*box[2:]))
            except RuntimeError as error:
                raise RuntimeError(f"{label}后 {geometry()}") from error

        sleep(.6)
        image = wait(painted)
        x, y, width, height = geometry()
        image.save(folder / f"{name}.png")
        with Image.open(folder / "cpp.png") as baseline:
            diff = ImageChops.difference(baseline, image)
            count = sum(pixel != (0, 0, 0) for pixel in diff.getdata())
        print(name, f"标题栏差异 {count}/44000", flush=True)
        check(has_icon(image), "未显示应用图标")
        drag(220, 22)
        _, _, w, h = wait(geometry, lambda box: box[0] > x and box[1] > y)
        check((w, h) == (width, height), f"拖动后 {geometry()}")
        drag(w - 2, h - 2)
        _, _, w, h = resized("缩放", lambda a, b: a > width and b > height)
        click(320, 2)
        resized("双击", lambda a, b: a > w and b > h)
        click(geometry()[2] - 66)
        resized("还原", lambda a, b: (a, b) == (w, h))
        click(w - 66)
        resized("最大化", lambda a, b: a > w and b > h)
        click(geometry()[2] - 66)
        resized("再次还原", lambda a, b: (a, b) == (w, h))
        click(w - 110)
        wait(lambda: win.get_attributes().map_state, lambda state: state != X.IsViewable)
        xdo("windowmap", win.id, "windowactivate", "--sync", win.id)
        wait(lambda: win.get_attributes().map_state == X.IsViewable)
        click(w - 22)
        check(process.wait(timeout=5) == 0, "关闭后进程退出异常")
        print(name, "标题栏交互通过", flush=True)


def run(folder, names, verify):
    os.environ.update(GDK_BACKEND="x11", GSK_RENDERER="cairo", QT_QPA_PLATFORM="xcb",
                      LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3", WEBKIT_DISABLE_DMABUF_RENDERER="1")
    os.environ.pop("WAYLAND_DISPLAY", None)
    for key in ["XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"]:
        (folder / key).mkdir(mode=0o700)
        os.environ[key] = str(folder / key)
    wm = ["openbox"] if shutil.which("openbox") else [
        "compiz", "--sm-disable", "core", "composite", "opengl", "place", "move", "resize"]
    with child(folder / "wm.log", *wm):
        sleep(.75)
        screen = display.Display()
        failures = []
        for name in ["cpp", *names]:
            try:
                verify(folder, screen, name)
            except (RuntimeError, sp.TimeoutExpired) as error:
                print(name, error, flush=True)
                failures.append(name)
        check(not failures, f"标题栏检查失败 {failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--restore", action="store_true", help="重启后检查普通窗口和最大化状态")
    parser.add_argument("names", nargs="*")
    args = parser.parse_args()
    names = args.names or ui["frontends"]
    check(set(names) <= set(ui["frontends"] + ["cpp"]), "前端名无效")
    if args.isolated:
        run(args.isolated, [n for n in names if n != "cpp"], restore if args.restore else exercise)
    else:
        folder = Path(tempfile.mkdtemp(prefix="vp-chrome-"))
        print(f"标题栏记录保存在 {folder}", flush=True)
        config = folder / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24", "dbus-run-session",
                          f"--config-file={config}", "--", sys.executable, __file__, "--isolated", folder,
                          *sys.argv[1:]]))
