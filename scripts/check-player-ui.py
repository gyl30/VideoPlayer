#!/usr/bin/env python3
"""在独立 X11 会话记录 Qt 和指定 Rust 前端的同尺寸窗口，逐像素比较。"""
import os
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path
from time import sleep

import dbus
from PIL import Image, ImageChops
from Xlib import X, display

common = runpy.run_path(str(Path(__file__).with_name("compare-players.py")))
child, check, wait = (common[k] for k in ("child", "check", "await_value"))
service, interface = common["SERVICE"], common["PLAYER"]
frontends = "gpui gtk4 egui slint cxx-qt iced dioxus tauri makepad floem xilem".split()


def xdo(*args):
    return sp.run(["xdotool", *map(str, args)], text=True, capture_output=True, timeout=6).stdout.split()


def controls_visible(image):
    return any(g > 140 and g > r + 50 and g > b + 30
               for r, g, b in image.crop((0, 824, 1380, 920)).getdata())


def capture(folder, name, screen, bus, clips):
    qt = name == "cpp"
    target = Path(os.getenv("CARGO_TARGET_DIR", "target"))
    exe = os.getenv("VP_CPP_PLAYER", "build/VideoPlayer") if qt else target / "debug" / f"player-{name}"
    dest = service if qt else service + "_" + name.replace("-", "_")
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    with child(folder / f"{name}.log", exe, *clips) as process:
        wait(lambda: bus.name_has_owner(dest))
        obj = bus.get_object(dest, "/org/mpris/MediaPlayer2")
        player = dbus.Interface(obj, interface)
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        status = lambda: str(props.Get(interface, "PlaybackStatus"))
        wait(status, lambda v: v == "Playing")
        player.Pause()
        wait(status, lambda v: v == "Paused")
        track = props.Get(interface, "Metadata")["mpris:trackid"]
        player.SetPosition(track, 12000000)

        def window():
            ids = xdo("search", "--onlyvisible", "--pid", process.pid)
            if not ids and name == "makepad":
                ids = xdo("search", "--onlyvisible", "--name", "VideoPlayer")
            return max((screen.create_resource_object("window", int(v)) for v in ids),
                       key=lambda w: w.get_geometry().width, default=None)

        win = wait(window)
        root = screen.screen().root
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
        xdo("windowmove", win.id, 30, 40, "windowsize", win.id, 1000, 650)
        xdo("mousemove", 1300, 850)
        sleep(.55)

        def snap(tag, full=False):
            sleep(.3)
            pos = root.translate_coords(win, 0, 0) if not full else None
            rect = (pos.x, pos.y, 1000, 650) if pos else (0, 0, 1380, 920)
            pixels = root.get_image(*rect, X.ZPixmap, 0xffffff)
            image = Image.frombytes("RGB", rect[2:], pixels.data, "raw", "BGRX")
            image.save(folder / f"{name}-{tag}.png")
            if not qt:
                with Image.open(folder / f"cpp-{tag}.png") as ref:
                    diff = ImageChops.difference(ref, image)
                red, green, blue = diff.split()
                changed = ImageChops.lighter(red, ImageChops.lighter(green, blue))
                count = image.width * image.height - changed.histogram()[0]
                print(name, tag, "差异像素", count, "总像素", image.width * image.height, flush=True)
            return image

        snap("paused")
        if not qt:
            check(clips[0].name in " ".join(xdo("getwindowname", win.id)), f"{name} 标题没有文件名")
        xdo("key", "ctrl+i")
        snap("info")
        xdo("key", "ctrl+i")
        if qt:
            xdo("mousemove", "--window", win.id, 931, 615, "click", 1)
        else:
            xdo("key", "F10")
        snap("menu")
        xdo("key", "Escape")
        sleep(.25)
        xdo("mousemove", "--window", win.id, 763, 568)
        sleep(.5)
        preview = snap("preview")
        check(preview.getpixel((763, 427))[0] < 80 and preview.getpixel((763, 514))[0] > 175,
              f"{name} 指针上方未显示渐变缩略图")
        xdo("mousemove", 1300, 850)
        xdo("key", "--delay", 220, "l", "Right", "l")
        sleep(3.3)
        loop = snap("loop")
        band = loop.crop((450, 555, 580, 566))
        check(sum(g > r + 60 and g > b + 25 for r, g, b in band.getdata()) >= band.width,
              f"{name} 进度条上方缺少 A–B 循环区间")
        if qt:
            xdo("mousemove", "--window", win.id, 885, 615, "click", 1)
        else:
            xdo("key", "--delay", 100, "ctrl+p")
        snap("list")
        if qt:
            xdo("click", 1)
        else:
            xdo("key", "Escape")
        sleep(.25)
        xdo("key", "f")
        wait(lambda: bool(props.Get("org.mpris.MediaPlayer2", "Fullscreen")))
        sleep(.7)
        xdo("mousemove", 640, 877)
        snap("full", True)
        sleep(3.5)
        idle = snap("hover", True)
        visible = controls_visible(idle)
        xdo("mousemove", 640, 320)
        sleep(3.5)
        hidden = not controls_visible(snap("hidden", True))
        print(name, "停留时可见", visible, "移开后隐藏", hidden, flush=True)
        xdo("key", "Escape")
        wait(lambda: not props.Get("org.mpris.MediaPlayer2", "Fullscreen"))
        sleep(.65)
        win = wait(window)
        if not qt:
            xdo("key", "l")
            sleep(.2)
            position = lambda: int(props.Get(interface, "Position"))
            before = position()
            xdo("mousemove", "--window", win.id, 310, 568, "mousedown", 1)
            sleep(.15)
            xdo("mousemove", "--window", win.id, 725, 568)
            sleep(.4)
            during = position()
            xdo("mouseup", 1)
            sleep(.55)
            after = position()
            print(name, "拖动前、中、后（微秒）", before, during, after, flush=True)
            check(abs(during - before) < 500000 and 29000000 < after < 33000000,
                  f"{name} 拖动没有在松开时定位")
        player.Stop()
        wait(status, lambda v: v == "Stopped")
        snap("empty")
        dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
        check(process.wait(timeout=6) == 0, f"{name} 退出异常")
        return visible and hidden


def run(folder, names):
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb", GDK_BACKEND="x11",
                      GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1")
    os.environ.pop("WAYLAND_DISPLAY", None)
    for key in ["XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"]:
        (folder / key).mkdir(mode=0o700)
        os.environ[key] = str(folder / key)
    clips = [folder / f"{i}-观测.webm" for i in range(1, 4)]
    sp.run(["gst-launch-1.0", "-q", "videotestsrc", "num-buffers=600", "pattern=gradient", "!",
            "video/x-raw,width=640,height=360,framerate=15/1", "!", "vp8enc", "deadline=1",
            "!", "webmmux", "!", "filesink", f"location={clips[0]}"], timeout=30, check=True)
    for f in clips[1:]:
        shutil.copyfile(clips[0], f)
    wm = ["openbox"] if shutil.which("openbox") else ["compiz", "--sm-disable", "core", "composite", "opengl", "place"]
    with child(folder / "wm.log", *wm):
        sleep(.7)
        screen, bus = display.Display(), dbus.SessionBus()
        failed = []
        for name in ["cpp", *names]:
            if not capture(folder, name, screen, bus, clips):
                failed.append(name)
        check(not failed, f"全屏控制栏显隐错误 {failed}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--isolated"]:
        run(Path(sys.argv[2]), sys.argv[3:])
    else:
        names = sys.argv[1:] or frontends
        check(set(names) <= set(frontends + ["cpp"]), "前端名无效")
        folder = Path(tempfile.mkdtemp(prefix="vp-ui-check-"))
        print(f"对照截图保存在 {folder}", flush=True)
        config = folder / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24",
                          "dbus-run-session", f"--config-file={config}", "--", sys.executable, __file__,
                          "--isolated", folder, *[n for n in names if n != "cpp"]]))
