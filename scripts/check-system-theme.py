#!/usr/bin/env python3
"""在独立会话总线模拟系统明暗变化，核对实际窗口与重启后的主题。"""
import argparse
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys
import tempfile
from time import sleep

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
from Xlib import X, display

titles = runpy.run_path(str(Path(__file__).with_name("check-title-themes.py")))
ui = titles["ui"]
child, check, wait, xdo = (ui[key] for key in ("child", "check", "wait", "xdo"))
SERVICE = "org.freedesktop.portal.Desktop"
INTERFACE = "org.freedesktop.portal.Settings"
GROUP = "org.freedesktop.appearance"
KEY = "color-scheme"
COLORS = {"xp": (10, 90, 216), "macos": (191, 191, 191), "dark": (25, 28, 33), "light": (255, 255, 255)}


class Portal(dbus.service.Object):
    scheme = 1
    reads = 0

    @dbus.service.method(INTERFACE, in_signature="ss", out_signature="v")
    def Read(self, group, key):
        if (group, key) != (GROUP, KEY):
            raise dbus.exceptions.DBusException("unknown setting")
        self.reads += 1
        return dbus.UInt32(self.scheme, variant_level=2)

    @dbus.service.signal(INTERFACE, signature="ssv")
    def SettingChanged(self, group, key, value):
        pass

    def switch(self, value):
        self.scheme = value
        self.SettingChanged(GROUP, KEY, dbus.UInt32(value))


def exercise(root, screen, bus, portal, name, theme):
    folder = root / name
    folder.mkdir()
    exe = titles["setup"](folder, theme, name)
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    dest = ui["service"] if name == "cpp" else ui["service"] + "_" + name.replace("-", "_")
    context = GLib.MainContext.default()

    def read_requested():
        while context.pending():
            context.iteration(False)
        return portal.reads

    for start, mode in enumerate((1, 0)):
        portal.scheme = mode
        portal.reads = 0
        with child(folder / f"run-{start}.log", exe) as process:
            wait(read_requested)
            wait(lambda: read_requested() and bus.name_has_owner(dest))

            def window():
                read_requested()
                check(process.poll() is None, f"{name} 提前退出")
                ids = xdo("search", "--onlyvisible", "--pid", process.pid)
                if not ids and name == "makepad":
                    ids = xdo("search", "--onlyvisible", "--name", "视频播放器|VideoPlayer")
                return max((screen.create_resource_object("window", int(i)) for i in ids),
                           key=lambda w: w.get_geometry().width, default=None)

            win = wait(window)
            xdo("windowactivate", "--sync", win.id, "mousemove", 8, 8)

            def title_color():
                read_requested()
                pixel = win.get_image(206, 15, 1, 1, X.ZPixmap, 0xffffff).data
                return tuple(pixel[2::-1])

            def expect(style):
                wait(title_color, lambda color: color == COLORS[style])

            if start == 0:
                expect("dark")
                portal.switch(2)
                expect(theme)
                portal.switch(1)
                expect("dark")
                portal.switch(1)
                portal.SettingChanged(GROUP, "contrast", dbus.UInt32(2))
                sleep(.25)
                check(title_color() == COLORS["dark"], f"{name} 无关通知改变主题")
            else:
                expect(theme)
                portal.switch(1)
                expect("dark")
                portal.switch(0)
                expect(theme)
            dbus.Interface(bus.get_object(dest, "/org/mpris/MediaPlayer2"), "org.mpris.MediaPlayer2").Quit()
            check(process.wait(timeout=6) == 0, f"{name} 退出异常")
    print(f"{name} 通过，夜间退出后重启恢复 {theme}", flush=True)


def run(root, names):
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb", GDK_BACKEND="x11",
                      GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="2",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1", XDG_RUNTIME_DIR=str(root))
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ.pop("WAYLAND_SOCKET", None)
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    owner = dbus.service.BusName(SERVICE, bus=bus, do_not_queue=True)
    portal = Portal(owner, "/org/freedesktop/portal/desktop")
    with child(root / "wm.log", "compiz", "--sm-disable", "core", "composite", "opengl", "place", "move", "resize"):
        sleep(.7)
        screen = display.Display()
        for i, name in enumerate(names):
            exercise(root, screen, bus, portal, name, ("xp", "macos", "light")[i % 3])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("names", nargs="*")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    players = ["cpp", *ui["frontends"]]
    check(set(args.names) <= set(players), "前端名无效")
    if args.isolated:
        run(args.isolated, args.names or players)
    else:
        root = Path(tempfile.mkdtemp(prefix="vp-system-theme-"))
        print(f"系统主题测试记录保存在 {root}", flush=True)
        config = root / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24", "dbus-run-session",
                          f"--config-file={config}", "--", sys.executable, __file__, "--isolated", root, *args.names]))
