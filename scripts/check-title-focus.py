#!/usr/bin/env python3
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from time import sleep

from PIL import Image, ImageChops, ImageStat
from Xlib import X, display

themes = runpy.run_path(str(Path(__file__).with_name("check-title-themes.py")))
xdo, check, child, wait = (themes[k] for k in ("xdo", "check", "child", "wait"))
frontends = themes["ui"]["frontends"]
sizes = themes["THEMES"]


def capture(screen, peer, folder, name, theme):
    folder.mkdir(parents=True)
    exe = themes["setup"](folder, theme, name)
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    with child(folder / "player.log", exe) as process:
        def windows():
            check(process.poll() is None, f"{name} 提前退出")
            ids = xdo("search", "--onlyvisible", "--pid", process.pid)
            if not ids and name == "makepad":
                ids = xdo("search", "--onlyvisible", "--name", "视频播放器|VideoPlayer")
            return [screen.create_resource_object("window", int(i)) for i in ids]

        win = max(wait(windows), key=lambda w: w.get_geometry().width)
        root = screen.screen().root
        height = sizes[theme][0]
        wait(win.get_geometry, lambda box: (box.width, box.height) == (1080, 680))
        xdo("windowsize", win.id, 1000, 650, "windowmove", win.id, 60, 60)
        xdo("mousemove", 15, 15)
        wait(lambda: win.get_geometry().width == 1000)

        def title_image():
            origin = root.translate_coords(win, 0, 0)
            data = root.get_image(origin.x, origin.y, 1000, height, X.ZPixmap, 0xffffff)
            return Image.frombytes("RGB", (1000, height), data.data, "raw", "BGRX")

        wait(title_image, lambda image: image.getcolors(1) is None)

        def snapshot(target, stage):
            xdo("windowactivate", "--sync", target.id)
            wait(lambda: xdo("getactivewindow") == [str(target.id)])
            sleep(.65)
            check(xdo("getactivewindow") == [str(target.id)], "焦点意外变化")
            image = title_image()
            image.save(folder / f"{stage}.png")
            return image

        return snapshot(win, "active"), snapshot(peer, "inactive"), snapshot(win, "restored")


def compare(name, theme, frames, reference):
    active, inactive, restored = frames
    diffs = [ImageChops.difference(actual, expected) for actual, expected in zip(frames, reference)]
    counts = [sum(any(pixel) for pixel in diff.getdata()) for diff in diffs]
    print(name, theme, "激活、失焦、恢复差异像素", *counts, flush=True)
    check(ImageChops.difference(active, restored).getbbox() is None, "重新激活后外观未恢复")
    if theme in ("dark", "light"):
        check(ImageChops.difference(active, inactive).getbbox() is None, "失焦不应改变外观")
    else:
        check(ImageChops.difference(active, inactive).getbbox() is not None, "失焦后外观未改变")
    left, right = {"macos": (6, 68), "xp": (922, 996)}.get(theme, (866, 999))
    for stage, diff in zip(("激活", "失焦", "恢复"), diffs):
        h = diff.height
        for x in (0, 250, 750, 999):
            error = max(ImageStat.Stat(diff.crop((x, 0, x + 1, h))).mean)
            check(error <= 3, f"{stage}背景或边框不匹配 x={x}，平均通道误差 {error:.2f}")
        for i in range(3):
            box = (left + (right-left)*i//3, 5, left + (right-left)*(i+1)//3, h-5)
            error = max(ImageStat.Stat(diff.crop(box)).mean)
            check(error <= 14, f"{stage}按钮 {i+1} 不匹配，平均通道误差 {error:.2f}")


def run(folder, names, selected):
    os.environ.update(XDG_RUNTIME_DIR=str(folder), GDK_BACKEND="x11", GSK_RENDERER="cairo",
                      QT_QPA_PLATFORM="xcb", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1")
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ.pop("WAYLAND_SOCKET", None)
    wm = ["openbox"] if shutil.which("openbox") else [
        "compiz", "--sm-disable", "core", "composite", "opengl", "place", "move", "resize"]
    with child(folder / "wm.log", *wm):
        sleep(.75)
        screen = display.Display()
        peer = screen.screen().root.create_window(1150, 220, 100, 120, 0, X.CopyFromParent)
        peer.set_wm_name("Focus probe")
        peer.map()
        screen.sync()
        wait(lambda: peer.get_attributes().map_state == X.IsViewable)
        xdo("windowmove", peer.id, 1150, 220)
        failures = []
        for theme in selected:
            reference = capture(screen, peer, folder / theme / "cpp", "cpp", theme)
            compare("cpp", theme, reference, reference)
            for name in names:
                try:
                    compare(name, theme, capture(screen, peer, folder / theme / name, name, theme), reference)
                except (RuntimeError, sp.TimeoutExpired) as error:
                    print(name, theme, error, flush=True)
                    failures.append(f"{name}/{theme}")
        check(not failures, f"焦点检查失败 {failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="在 X11 下切换窗口焦点，对照 Qt 的四种标题栏主题。")
    parser.add_argument("names", nargs="*")
    parser.add_argument("--theme", choices=sizes, action="append")
    parser.add_argument("--isolated", type=Path)
    args = parser.parse_args()
    names = args.names or frontends
    check(set(names) <= set(frontends + ["cpp"]), "前端名无效")
    if args.isolated:
        run(args.isolated, [n for n in names if n != "cpp"], args.theme or sizes)
    else:
        work = Path(tempfile.mkdtemp(prefix="vp-focus-"))
        print(f"焦点截图保存在 {work}", flush=True)
        config = work / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24", "dbus-run-session",
                          f"--config-file={config}", "--", sys.executable, __file__,
                          "--isolated", work, *sys.argv[1:]]))
