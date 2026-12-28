#!/usr/bin/env python3
"""在独立 X11 会话记录 Qt 和指定 Rust 前端的同尺寸窗口，逐像素比较。"""
import argparse
import os
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path
from time import monotonic, sleep

import dbus
from PIL import Image, ImageChops
from Xlib import X, XK, display
from Xlib.ext import xtest

common = runpy.run_path(str(Path(__file__).with_name("compare-players.py")))
child, check, wait = (common[k] for k in ("child", "check", "await_value"))
service, interface = common["SERVICE"], common["PLAYER"]
frontends = "gpui gtk4 egui slint cxx-qt iced dioxus tauri makepad floem xilem".split()


# 1000×650 下控制栏的点击位置。Qt 将静音和音量条放在左侧，停止和倍速移到播放键两侧。
def control_x(name, button):
    qt, rust = {
        "mute": (30, 123),
        "volume": (96, 180),
        "stop": (331, 23),
        "rate": (669, 76),
        "playlist": (970, 885),
    }[button]
    return qt if name == "cpp" else rust


def xdo(*args):
    return sp.run(["xdotool", *map(str, args)], text=True, capture_output=True, timeout=6).stdout.split()


def controls_visible(image):
    return any(g > 140 and g > r + 50 and g > b + 30
               for r, g, b in image.crop((0, 824, 1380, 920)).getdata())


def check_close(name, bus, dest, props, status, window):
    def fullscreen():
        check(bus.name_has_owner(dest), f"{name} 全屏时关闭窗口退出了播放器")
        return bool(props.Get("org.mpris.MediaPlayer2", "Fullscreen"))

    props.Set("org.mpris.MediaPlayer2", "Fullscreen", dbus.Boolean(True))
    wait(fullscreen)
    sleep(.5)
    xdo("key", "alt+F4")
    wait(fullscreen, lambda value: not value)
    check(status() == "Paused", f"{name} 退出全屏后播放状态改变")
    check(abs(props.Get(interface, "Position") - 12000000) < 100000, f"{name} 退出全屏后位置改变")
    restored = wait(window)
    wait(restored.get_geometry, lambda box: (box.width, box.height) == (1000, 650))
    xdo("windowactivate", "--sync", restored.id, "windowfocus", restored.id, "key", "f")
    wait(fullscreen)
    sleep(.5)


def check_playlist(name, win, props, status, clips, snap):
    def click(y, clicks=1):
        xdo("mousemove", "--window", win.id, 821, y, "sleep", ".15",
            "click", "--repeat", clicks, "--delay", 130, 1)

    def playing():
        return props.Get(interface, "Metadata").get("xesam:url")

    def has_files(image):
        return any(g > r + 45 and g > b + 20 for r, g, b in image.crop((758, 138, 900, 158)).getdata())

    branch, second = 113, 181
    xdo("mousemove", "--window", win.id, control_x(name, "playlist"), 615, "sleep", ".15", "click", 1)
    wait(lambda: snap("expanded"), has_files)
    click(branch, 2)
    wait(lambda: snap("folded"), lambda image: not has_files(image))
    sleep(.6)
    click(branch, 2)
    wait(lambda: snap("reopened"), has_files)
    click(second)
    snap("selected")
    check(playing() == clips[0].as_uri() and status() == "Paused", f"{name} 折叠或选择改变了播放")

    def control(x):
        xdo("mousemove", "--window", win.id, x, 615, "sleep", ".2", "click", 1)

    control(control_x(name, "stop"))
    wait(status, lambda value: value == "Stopped")
    control(500)
    wait(status, lambda value: value == "Playing")
    check(playing() == clips[0].as_uri(), f"{name} 停止后重播错误地跟随了先前选区")
    sleep(.6)
    click(second, 2)
    wait(playing, lambda url: url == clips[1].as_uri())
    wait(status, lambda value: value == "Playing")
    print(name, "折叠、展开、选择、停止重播和双击播放通过", flush=True)


def check_menus(name, win, props, snap):
    rate_x = control_x(name, "rate")
    xdo("mousemove", "--window", win.id, rate_x, 615, "sleep", ".15", "click", 1)
    popup = snap("speed")
    dark = [y for y in range(190, 554) if max(popup.getpixel((rate_x - 14, y))) < 58]
    check(len(dark) > 130, f"{name} 速度菜单没有出现在倍速按钮上方")
    xdo("mousemove", "--window", win.id, rate_x + 34, dark[0] + 8 + 4 * 34 + 17, "sleep", ".15", "click", 1)
    sleep(.4)
    actual = props.Get(interface, "Rate")
    check(actual == 1.5, f"{name} 单击第 5 档后的速度为 {actual}")
    xdo("key", "ctrl+h")
    history = snap("history")
    check(max(history.getpixel((500, 105))) < 64 and max(history.getpixel((938, 396))) > 100,
          f"{name} 历史菜单未出现在窗口上方中央")
    xdo("mousemove", "--window", win.id, 507, 78)
    hovered = snap("history-hover")
    clear = (410, 102, 580, 122)
    check(not ImageChops.difference(history.crop(clear), hovered.crop(clear)).getbbox(),
          f"{name} 悬停历史记录遮住了清空操作")
    xdo("key", "Escape")
    print(name, "倍速菜单定位、点击选速和历史菜单通过", flush=True)


def open_help(win):
    xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
    wait(lambda: xdo("getwindowfocus") == [str(win.id)])
    xdo("key", "--delay", 65, "shift+slash")


def open_playback_menu(name, win):
    if name == "cpp":
        xdo("mousemove", "--window", win.id, 712, 103, "click", 3, "sleep", ".2")
    else:
        xdo("mousemove", "--window", win.id, 931, 615, "sleep", ".2", "click", 1)


def playback_menu_visible(name, image):
    # 取菜单内侧空白处，避开快捷键文字和子菜单箭头。
    return max(image.getpixel((745 if name == "cpp" else 945, 300))) < 60


def check_panels(name, win, props, snap):
    xdo("windowmove", win.id, 360, 40)
    open_help(win)

    def dialog_visible(image):
        return max(image.getpixel((555, 300))) < 55 and min(image.getpixel((875, 470))) > 120

    # Qt 的搜索框固定在分组列表上方，Rust 前端仍使用原来的表格。
    if name == "cpp":
        bar_x, track, start, after_wheel, length = 810, range(140, 590), 143, 175, 248
    else:
        bar_x, track, start, after_wheel, length = 755, range(160, 532), 163, 225, 224

    def check_thumb(image, top):
        rows = [y for y in track if min(image.getpixel((bar_x, y))) > 55]
        check(rows and abs(rows[0] - top) <= 1 and abs(len(rows) - length) <= 1,
              f"{name} 帮助滚动条起点或长度错误 {rows[:1]} {len(rows)}")

    help_open = wait(lambda: snap("help"), dialog_visible)
    check_thumb(help_open, start)
    xdo("mousemove", "--window", win.id, 540, 334, "sleep", ".15", "click", 5)
    table = (260, 165, 730, 515)

    def scrolled(image):
        changed = ImageChops.difference(help_open.crop(table), image.crop(table)).convert("L")
        return dialog_visible(image) and sum(changed.histogram()[30:]) > 500

    check_thumb(wait(lambda: snap("help-scroll"), scrolled), after_wheel)
    xdo("mousemove", "--window", win.id, 500, 615, "sleep", ".2", "click", 1)
    check(dialog_visible(snap("help-modal")) and props.Get(interface, "PlaybackStatus") == "Paused",
          f"{name} 帮助窗口未拦截底栏播放按钮")
    xdo("key", "Escape")
    sleep(.3)
    open_playback_menu(name, win)

    def menus_visible(image, child):
        main = playback_menu_visible(name, image)
        order = max(image.getpixel((570, 300))) < 60
        return main and order == child

    wait(lambda: snap("root"), lambda image: menus_visible(image, False))
    xdo("mousemove", "--window", win.id, 900, 205)
    wait(lambda: snap("order"), lambda image: menus_visible(image, True))
    xdo("mousemove", "--window", win.id, 600, 270, "sleep", ".2", "click", 1)
    wait(lambda: props.Get(interface, "LoopStatus"), lambda v: v == "Playlist")
    print(name, "快捷键说明滚动、底栏拦截、悬停展开子菜单、切换列表循环通过", flush=True)


def check_tree_scroll(name, win, props, status, clips, snap):
    def move(x, y):
        xdo("mousemove", "--window", win.id, x, y, "sleep", ".17")

    def active():
        return props.Get(interface, "Metadata").get("xesam:url")

    def thumb(tag, top):
        def at_position(image):
            pixels = [y for y in range(98, 542) if min(image.getpixel((982, y))) > 55]
            return bool(pixels) and abs(pixels[0] - top) <= 1 and abs(len(pixels) - 138) <= 2

        wait(lambda: snap(tag), at_position)

    move(control_x(name, "playlist"), 615)
    xdo("click", 1)
    wait(lambda: snap("tree-open"), lambda im: max(im.getpixel((950, 400))) < 60)
    move(850, 290)
    thumb("tree-top", 111)
    xdo("click", 5)
    thumb("tree-wheel", 143)
    move(982, 172)
    xdo("mousedown", 1)
    move(982, 522)
    xdo("mouseup", 1)
    thumb("tree-end", 400)
    check(active() == clips[0].as_uri() and status() == "Paused", f"{name} 滚动影响播放")
    move(820, 520)
    xdo("click", "--repeat", 2, "--delay", 130, 1)
    wait(status, lambda value: value == "Playing")
    wait(active, lambda uri: uri == clips[-1].as_uri())
    print(name, "滚轮 3 行、拖到底、播放第 40 项通过", flush=True)


def check_help_window(name, win, props, snap):
    open_help(win)
    wait(lambda: snap("help-center"), lambda im: max(im.getpixel((550, 300))) < 55)
    title_y = 67 if name == "cpp" else 139
    xdo("mousemove", "--window", win.id, 403, title_y, "sleep", ".2", "mousedown", 1, "sleep", ".25")
    for x in [433, 473, 523]:
        xdo("mousemove", "--window", win.id, x, title_y, "sleep", ".13")
    xdo("mouseup", 1)
    moved = wait(lambda: snap("help-moved"),
                 lambda im: min(im.getpixel((290, 360))) > 100 and max(im.getpixel((840, 360))) < 60)
    edges = [x for x in range(1000) if max(moved.getpixel((x, 360))) < 60]
    left, right = (300, 939) if name == "cpp" else (360, 879)
    check(edges and abs(edges[0] - left) <= 2 and abs(edges[-1] - right) <= 2,
          f"{name} 拖动帮助窗口后边界错误 {edges[:1]} {edges[-1:]}")
    xdo("key", "alt+F4")
    sleep(.5)
    check(props.Get(interface, "PlaybackStatus") == "Paused", f"{name} 关闭帮助未保持暂停")
    check(min(snap("help-closed").getpixel((600, 360))) > 100, f"{name} 未关闭快捷键说明")
    print(name, "关闭帮助后保持暂停", flush=True)


def check_volume(name, props, win):
    def expect(action, low, high=None):
        sleep(.25)
        actual = round(props.Get(interface, "Volume") * 100)
        check(low <= actual <= (high if high is not None else low),
              f"{action}后音量 {actual}%，期望 {low}–{high if high is not None else low}%")

    def pointer(x):
        xdo("mousemove", "--window", win.id, x, 615)

    pointer(control_x(name, "volume"))
    xdo("click", 1)
    expect("点击中点", 42, 58)
    xdo("mousedown", 1)
    sleep(.1)
    pointer(control_x(name, "volume") + 60)
    sleep(.1)
    xdo("mouseup", 1)
    expect("拖到最右", 100)
    pointer(control_x(name, "volume"))
    xdo("click", 4)
    expect("向上滚动", 105)
    xdo("key", "Up")
    expect("按上键", 110)
    xdo("click", "--repeat", 3, "--delay", 50, 5)
    expect("连续向下滚动三次", 95)
    pointer(control_x(name, "mute"))
    xdo("click", 1)
    expect("静音", 0)
    xdo("key", "Up")
    expect("静音后按上键", 5)
    props.Set(interface, "Volume", dbus.Double(1.5))
    wait(lambda: props.Get(interface, "Volume"), lambda v: v == 1.5)
    xdo("key", "Down")
    expect("从最大音量按下键", 145)
    print(name, "音量点击、拖动、滚轮、静音和增益通过")


def check_media_keys(screen, name, props, status, win, clips):
    for key in ("alt+Right", "shift+Right", "ctrl+Left", "Left", "Right"):
        xdo("key", "--clearmodifiers", key)
        sleep(.3)
        expected = {"Left": 0, "Right": 15}.get(key, 12)
        actual = props.Get(interface, "Position") / 1e6
        check(abs(actual - expected) < .1, f"{name} {key} 后位置为 {actual}，期望 {expected}")
    XK.load_keysym_group("xf86")

    def press(key, expected, clip=None, modifier=None):
        symbol = getattr(XK, "XK_XF86_Audio" + key)
        code = next(code for code, column in screen.keysym_to_keycodes(symbol) if column == 0)
        if modifier:
            mod = screen.keysym_to_keycode(XK.string_to_keysym(modifier))
            xtest.fake_input(screen, X.KeyPress, mod)
        xtest.fake_input(screen, X.KeyPress, code)
        xtest.fake_input(screen, X.KeyRelease, code)
        if modifier:
            xtest.fake_input(screen, X.KeyRelease, mod)
        screen.sync()
        sleep(.35)
        wait(status, lambda value: value == expected)
        if clip is not None:
            wait(lambda: props.Get(interface, "Metadata").get("xesam:url"),
                 lambda url: url == clip.as_uri())
        label = f"{modifier}+{key}" if modifier else key
        print(name, label, expected, clip.name if clip else "", flush=True)

    peer = screen.screen().root.create_window(1150, 220, 100, 80, 0, X.CopyFromParent)
    peer.set_wm_name("Media key focus")
    peer.map()
    screen.sync()
    xdo("windowactivate", "--sync", peer.id, "windowfocus", peer.id)
    wait(lambda: xdo("getwindowfocus") == [str(peer.id)])
    press("Play", "Paused")
    xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
    wait(lambda: xdo("getwindowfocus") == [str(win.id)])
    peer.destroy()
    screen.sync()
    for modifier in ("Shift_L", "Alt_L", "Control_L"):
        press("Next", "Paused", clips[0], modifier)
    press("Play", "Playing")
    press("Pause", "Paused")
    press("Pause", "Paused")
    press("Play", "Playing")
    press("Play", "Paused")
    press("Play", "Playing")
    press("Next", "Playing", clips[1])
    press("Prev", "Playing", clips[0])
    press("Stop", "Stopped")
    press("Pause", "Stopped")


def check_launch(name, exe, player, props, status, win, clips, snap):
    def metadata():
        return props.Get(interface, "Metadata")

    def playing(clip):
        return metadata().get("xesam:url") == clip.as_uri() and status() == "Playing"

    def visible():
        return win.get_attributes().map_state == X.IsViewable

    root = props.GetAll("org.mpris.MediaPlayer2")
    expected = "VideoPlayer" if name == "cpp" else f"player-{name}"
    check(root.get("DesktopEntry") == expected, f"{name} 缺少对应桌面文件标识 {expected}")
    original_id = metadata()["mpris:trackid"]
    open_help(win)
    wait(lambda: snap("launch-help"), lambda image: max(image.getpixel((555, 300))) < 55)
    player.OpenUri(clips[1].as_uri())
    sleep(.5)
    check(status() == "Paused" and metadata()["mpris:trackid"] == original_id,
          f"{name} 在帮助窗口关闭前切换了媒体")
    xdo("key", "Escape")
    wait(lambda: playing(clips[1]))
    check(metadata()["mpris:trackid"] != original_id, f"{name} 不同文件的曲目标识相同")
    xdo("windowminimize", win.id)
    wait(visible, lambda mapped: not mapped)
    player.OpenUri(clips[0].as_uri())
    wait(lambda: playing(clips[0]))
    wait(visible)
    check(metadata()["mpris:trackid"] == original_id, f"{name} 再次打开同一文件时曲目标识改变")
    open_help(win)
    wait(lambda: snap("launch-help-again"), lambda image: max(image.getpixel((555, 300))) < 55)
    sp.run([exe, clips[2].as_uri()], check=True, timeout=10)
    sleep(.5)
    check(playing(clips[0]), f"{name} 第二实例提前切换了媒体")
    xdo("key", "Escape")
    wait(lambda: playing(clips[2]))
    print(name, "桌面标识、恢复窗口、曲目标识、帮助窗口期间延迟打开及单实例转发通过", flush=True)


def check_interaction(name, win, player, props, status, snap):
    def click(x, y, button=1):
        xdo("mousemove", "--window", win.id, x, y, "sleep", ".16", "click", button)
        sleep(.25)

    def current():
        return props.Get(interface, "Metadata")["mpris:trackid"]

    def paused():
        check(status() == "Paused" and current() == track, f"{name} 意外换片或改变播放状态")

    track = current()
    volume = props.Get(interface, "Volume")
    click(500, 310, 4)
    check(props.Get(interface, "Volume") == volume, f"{name} 画面滚轮改变音量")
    xdo("key", "m")
    sleep(.2)
    check(props.Get(interface, "Volume") == volume, f"{name} M 改变音量")
    open_playback_menu(name, win)
    snap("outside-menu")
    click(500, 615)
    paused()
    click(control_x(name, "rate"), 615)
    snap("speed")
    xdo("key", "--delay", 120, "Down", "Return")
    wait(lambda: props.Get(interface, "Rate"), lambda r: r == .5)
    props.Set(interface, "Rate", dbus.Double(1.))
    wait(lambda: props.Get(interface, "Rate"), lambda r: r == 1.)
    open_help(win)
    before = wait(lambda: snap("help"), lambda image: max(image.getpixel((555, 300))) < 55)
    xdo("key", "Next")
    after = snap("help-next")
    table = (260, 170, 735, 500)
    changed = ImageChops.difference(before.crop(table), after.crop(table)).getbbox()
    if name == "cpp":
        check(changed, "搜索框聚焦时 PageDown 未滚动快捷键列表")
    else:
        check(not changed, f"{name} PageDown 改变了无焦点帮助表")
    player.Next()
    sleep(.25)
    paused()
    player.Stop()
    sleep(.25)
    paused()
    xdo("key", "Escape")
    sleep(.3)
    player.SetPosition(track, 35_000_000)
    wait(lambda: props.Get(interface, "Position"), lambda t: abs(t - 35_000_000) < 50_000)
    xdo("key", "Right")
    wait(lambda: props.Get(interface, "Position"), lambda t: abs(t - 39_000_000) < 50_000)
    paused()
    print(name, "菜单外点击、画面滚轮、倍速首项、帮助模态、片尾跳转通过", flush=True)


def check_mpris(name, player, props, status):
    from statistics import linear_regression
    from gi.repository import GLib

    root = "org.mpris.MediaPlayer2"
    events = []
    changes = props.connect_to_signal("PropertiesChanged",
                                      lambda i, fields, invalid: events.append((i, dict(fields), list(invalid))))
    seeks = player.connect_to_signal("Seeked", lambda t: events.append(("Seeked", t)))

    def next_event():
        while GLib.MainContext.default().iteration(False):
            pass
        return events.pop(0) if events else None

    def expect(iface=interface, **fields):
        event = wait(next_event)
        check(event == (iface, fields, []), f"{name} 期望 {iface} {fields}，收到 {event}")
        for key, value in fields.items():
            wait(lambda: props.Get(iface, key), lambda actual: actual == value)

    try:
        props.Set(interface, "Rate", 100.)
        expect(Rate=2.)
        props.Set(interface, "Rate", .1)
        expect(Rate=.5)
        props.Set(interface, "Rate", 1.1)
        expect(Rate=1.1)
        props.Set(interface, "Rate", 1.1)
        props.Set(interface, "Rate", -1.)
        props.Set(interface, "Volume", .32)
        expect(Volume=.32)
        props.Set(interface, "LoopStatus", "Track")
        expect(LoopStatus="Track")
        props.Set(interface, "Shuffle", False)
        props.Set(interface, "LoopStatus", "Unknown")
        props.Set(interface, "Shuffle", True)
        expect(Shuffle=True, LoopStatus="Playlist")
        props.Set(interface, "Shuffle", False)
        expect(Shuffle=False, LoopStatus="None")

        player.SetPosition(dbus.ObjectPath("/VideoPlayer/track/obsolete"), 5_000_000)
        player.Seek(-20_000_000)
        check(wait(next_event) == ("Seeked", 0), f"{name} 片头快退错误")
        check(props.Get(interface, "Position") == 0, f"{name} 片头快退后位置错误")
        props.Set(root, "Fullscreen", True)
        props.Set(root, "Fullscreen", True)
        expect(root, Fullscreen=True)
        xdo("key", "f")
        expect(root, Fullscreen=False)

        props.Set(interface, "Rate", 1.75)
        expect(Rate=1.75)
        player.Play()
        expect(PlaybackStatus="Playing")
        wait(lambda: props.Get(interface, "Position"), lambda t: t > 500_000)
        start = monotonic()
        samples = []
        while monotonic() - start < 3:
            pos = props.Get(interface, "Position")
            samples.append((monotonic() - start, pos / 1e6))
            sleep(.05)
        speed = linear_regression(*zip(*samples)).slope
        check(abs(speed - 1.75) < .15, f"{name} 实测倍速 {speed:.3f}")
        props.Set(interface, "Rate", 0.)
        expect(PlaybackStatus="Paused")
        check(props.Get(interface, "Rate") == 1.75, f"{name} 暂停丢失倍速")
    finally:
        changes.remove()
        seeks.remove()
    player.Stop()
    wait(status, lambda s: s == "Stopped")
    player.Seek(1_000_000)
    sleep(.35)
    check(status() == "Stopped" and props.Get(interface, "CanPause") and not props.Get(interface, "CanSeek"),
          f"{name} 停止后跳转或控制能力错误")
    print(f"{name} MPRIS 通过，目标 1.75×，实测 {speed:.3f}×", flush=True)


def capture(folder, name, screen, bus, clips, mode=None):
    qt = name == "cpp"
    config = folder / "XDG_CONFIG_HOME" / name
    config.mkdir(mode=0o700)
    os.environ["XDG_CONFIG_HOME"] = str(config)
    target = Path(os.getenv("CARGO_TARGET_DIR", "target"))
    exe = os.getenv("VP_CPP_PLAYER", "build/VideoPlayer") if qt else target / "debug" / f"player-{name}"
    dest = service if qt else service + "_" + name.replace("-", "_")
    if name == "gpui":
        os.environ["VK_ICD_FILENAMES"] = "/dev/null"
    else:
        os.environ.pop("VK_ICD_FILENAMES", None)
    if mode == "launch" and not qt:
        applications = folder / "XDG_DATA_HOME" / "applications"
        applications.mkdir(exist_ok=True)
        (applications / f"player-{name}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName=VideoPlayer {name}\nExec=player-{name} %U\n")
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
                ids = xdo("search", "--onlyvisible", "--name", "视频播放器|VideoPlayer")
            return max((screen.create_resource_object("window", int(v)) for v in ids),
                       key=lambda w: w.get_geometry().width, default=None)

        win = wait(window)
        wait(win.get_geometry, lambda box: (box.width, box.height) == (1080, 680))
        root = screen.screen().root
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
        xdo("windowmove", win.id, 30, 40, "windowsize", win.id, 1000, 650)
        xdo("mousemove", 1300, 850)
        wait(win.get_geometry, lambda box: (box.width, box.height) == (1000, 650))
        sleep(.55)

        def snap(tag, full=False):
            sleep(.3)
            pos = root.translate_coords(win, 0, 0) if not full else None
            rect = (pos.x, pos.y, 1000, 650) if pos else (0, 0, 1380, 920)
            pixels = root.get_image(*rect, X.ZPixmap, 0xffffff)
            image = Image.frombytes("RGB", rect[2:], pixels.data, "raw", "BGRX")
            image.save(folder / f"{name}-{tag}.png")
            if not qt and not mode:
                with Image.open(folder / f"cpp-{tag}.png") as ref:
                    diff = ImageChops.difference(ref, image)
                red, green, blue = diff.split()
                changed = ImageChops.lighter(red, ImageChops.lighter(green, blue))
                count = image.width * image.height - changed.histogram()[0]
                print(name, tag, "差异像素", count, "总像素", image.width * image.height, flush=True)
            return image

        if mode:
            if mode == "interaction":
                check_interaction(name, win, player, props, status, snap)
            elif mode == "close":
                check_close(name, bus, dest, props, status, window)
            elif mode == "audio":
                image = snap("audio")
                for label, top, bottom in [("音乐图标", 237, 294), ("文件名", 304, 333), ("提示", 337, 361)]:
                    box = image.crop((260, top, 740, bottom)).convert("L").point(lambda v: 255 if v > 90 else 0).getbbox()
                    check(box and abs(box[0] + box[2] - 480) <= 16, f"{name} {label}缺失或偏离中心 {box}")
                print(name, "纯音频图标、标题和提示位置通过", flush=True)
            elif mode == "panels":
                check_panels(name, win, props, snap)
            elif mode == "menus":
                check_menus(name, win, props, snap)
            elif mode == "tree-scroll":
                check_tree_scroll(name, win, props, status, clips, snap)
            elif mode == "help-window":
                check_help_window(name, win, props, snap)
            elif mode == "playlist":
                check_playlist(name, win, props, status, clips, snap)
            elif mode == "volume":
                check_volume(name, props, win)
            elif mode == "drop":
                from check_xdnd import check_drop
                check_drop(name, screen, props, win, clips)
            elif mode == "launch":
                check_launch(name, exe, player, props, status, win, clips, snap)
            elif mode == "mpris":
                check_mpris(name, player, props, status)
            else:
                check_media_keys(screen, name, props, status, win, clips)
            dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
            code = process.wait(timeout=6)
            check(code == 0, f"{name} 退出码为 {code}")
            if mode == "close":
                print(name, "关闭全屏后原尺寸可见，暂停位置保持，按键重入全屏并从桌面退出通过", flush=True)
            return True

        snap("paused")
        if not qt:
            check(clips[0].name in " ".join(xdo("getwindowname", win.id)), f"{name} 标题没有文件名")
        xdo("key", "ctrl+i")
        snap("info")
        xdo("key", "ctrl+i")
        open_playback_menu(name, win)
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
        xdo("mousemove", "--window", win.id, control_x(name, "playlist"), 615, "click", 1)
        snap("list")
        xdo("click", 1)
        sleep(.25)
        xdo("key", "f")
        wait(lambda: bool(props.Get("org.mpris.MediaPlayer2", "Fullscreen")))
        sleep(.7)
        if qt:
            check(not controls_visible(snap("full-entry", True)), "Qt 进入全屏时控制栏不应显示")
            xdo("mousemove", 640, 320)
            xdo("key", "Up")
            check(not controls_visible(snap("full-center", True)), "Qt 画面中央移动和快捷键不应唤出底栏")
        xdo("mousemove", 640, 877)
        snap("full", True)
        sleep(3.5)
        idle = snap("hover", True)
        visible = controls_visible(idle)
        xdo("mousemove", 640, 320)
        sleep(.25 if qt else 3.5)
        hidden = not controls_visible(snap("hidden", True))
        print(name, "停留时可见", visible, "移开后隐藏", hidden, flush=True)
        xdo("key", "Escape")
        wait(lambda: not props.Get("org.mpris.MediaPlayer2", "Fullscreen"))
        sleep(.65)
        win = wait(window)
        wait(win.get_geometry, lambda box: (box.width, box.height) == (1000, 650))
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
        code = process.wait(timeout=6)
        check(code == 0, f"{name} 退出码为 {code}")
        return visible and hidden


def run(folder, names, mode=None):
    if mode == "mpris":
        from dbus.mainloop.glib import DBusGMainLoop
        DBusGMainLoop(set_as_default=True)
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb", GDK_BACKEND="x11",
                      GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
                      WEBKIT_DISABLE_DMABUF_RENDERER="1")
    os.environ.pop("WAYLAND_DISPLAY", None)
    for key in ["XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"]:
        (folder / key).mkdir(mode=0o700)
        os.environ[key] = str(folder / key)
    count = 40 if mode == "tree-scroll" else 3
    clips = [folder / f"{i}-观测.webm" for i in range(1, count + 1)]
    if mode == "audio":
        source = ["audiotestsrc", "wave=silence", "num-buffers=2000", "!", "opusenc"]
    else:
        source = ["videotestsrc", "num-buffers=600", "pattern=gradient", "!",
                  "video/x-raw,width=640,height=360,framerate=15/1", "!", "vp8enc", "deadline=1"]
    sp.run(["gst-launch-1.0", "-q", *source, "!", "webmmux", "!", "filesink", f"location={clips[0]}"],
           timeout=30, check=True)
    for f in clips[1:]:
        shutil.copyfile(clips[0], f)
    wm = ["openbox"] if shutil.which("openbox") else ["compiz", "--sm-disable", "core", "composite", "opengl", "place"]
    if mode == "help-window" and wm[0] == "compiz":
        wm.append("move")
    with child(folder / "wm.log", *wm):
        sleep(.7)
        screen, bus = display.Display(), dbus.SessionBus()
        failed = []
        for name in ["cpp", *names]:
            try:
                if not capture(folder, name, screen, bus, clips, mode):
                    failed.append(name)
            except (RuntimeError, sp.TimeoutExpired, dbus.DBusException) as error:
                import traceback
                traceback.print_exc()
                print(name, error, flush=True)
                failed.append(name)
        check(not failed, f"检查未通过 {failed}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--media-keys", dest="mode", action="store_const", const="keys", help="仅检查媒体键和焦点切换")
    modes.add_argument("--close-fullscreen", dest="mode", action="store_const", const="close", help="全屏时关闭窗口并核对暂停位置")
    modes.add_argument("--audio", dest="mode", action="store_const", const="audio", help="检查纯音频文件的占位画面")
    modes.add_argument("--tree-scroll", dest="mode", action="store_const", const="tree-scroll", help="长列表滚动和拖动滚动条")
    modes.add_argument("--help-window", dest="mode", action="store_const", const="help-window", help="拖动及关闭快捷键说明")
    modes.add_argument("--playlist", dest="mode", action="store_const", const="playlist", help="检查列表折叠和文件激活")
    modes.add_argument("--panels", dest="mode", action="store_const", const="panels", help="检查快捷键对话框和悬停子菜单")
    modes.add_argument("--menus", dest="mode", action="store_const", const="menus", help="用鼠标选速并检查历史菜单位置")
    modes.add_argument("--volume", dest="mode", action="store_const", const="volume", help="检查音量拖动、静音和增益")
    modes.add_argument("--drop", dest="mode", action="store_const", const="drop", help="检查 X11 拖放追加和播放顺序")
    modes.add_argument("--launch", dest="mode", action="store_const", const="launch", help="检查桌面曲目标识、激活和延迟打开")
    modes.add_argument("--interaction", dest="mode", action="store_const", const="interaction", help="用 Qt 操作检查菜单、帮助、滚轮与片尾跳转")
    modes.add_argument("--mpris", dest="mode", action="store_const", const="mpris", help="检查桌面控制、通知和实际倍速")
    parser.add_argument("names", nargs="*", help="要检查的前端，默认全部")
    args = parser.parse_args()
    names = args.names or frontends
    check(set(names) <= set(frontends + ["cpp"]), "前端名无效")
    if args.isolated:
        run(args.isolated, [n for n in names if n != "cpp"], args.mode)
    else:
        folder = Path(tempfile.mkdtemp(prefix="vp-ui-check-"))
        print(f"检查结果保存在 {folder}", flush=True)
        config = folder / "bus.conf"
        config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                    if "<standard_session_servicedirs" not in line))
        sys.exit(sp.call(["xvfb-run", "-a", "-s", "-screen 0 1380x920x24",
                          "dbus-run-session", f"--config-file={config}", "--", sys.executable, __file__,
                          "--isolated", folder, *sys.argv[1:]]))
