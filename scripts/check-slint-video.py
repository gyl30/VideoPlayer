#!/usr/bin/env python3
"""在隔离桌面中对照 Slint 软件画布和原生 YUV 纹理的实际显示结果。"""

import argparse
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys
from time import sleep

import dbus
from PIL import Image, ImageChops, ImageStat
from Xlib import X, display

from benchmark_decoder import detect, prepare
from benchmark_video import WINDOW, configure_desktop, isolated_session

bench = runpy.run_path(str(Path(__file__).with_name("benchmark-frontends.py")))
child, wait, check, PLAYER = (bench[k] for k in ("child", "wait", "check", "PLAYER"))
SERVICE = bench["common"]["SERVICE"] + "_slint"
RESIZED = (1091, 635)
OVERLAYS = {
    "info": (12, 56, 440, 215),
    "volume": (16, 16, 175, 54),
    "preview": (435, 430, 645, 548),
}
BARS = (
    ("e02020", "e0e020", "20e020", "eeeeee", "111111", "20e0e0", "e020e0", "2020e0"),
    ("78a4b8", "a19987", "d49a68", "8299a5", "dbc3ce", "a68cae", "88af91", "dfc5a3"),
)


def fixture(path, hdr):
    pixels = b"".join(bytes.fromhex(color) * 40 for line in BARS for _ in range(90) for color in line)
    if hdr:
        filters = "scale=960:540:flags=neighbor:out_color_matrix=bt2020,format=yuv420p10le,loop=249:1:0"
        filters += f",setparams=range=tv:colorspace=bt2020nc:color_primaries=bt2020:color_trc={hdr}"
        encoder = ["-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", hdr,
                   "-color_range", "tv", "-c:v", "ffv1"]
    else:
        filters = "scale=1920:1080:flags=neighbor:out_color_matrix=bt709,format=yuv420p,loop=249:1:0"
        encoder = ["-colorspace", "bt709", "-c:v", "libx264", "-preset", "ultrafast"]
    sp.run(["ffmpeg", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "320x180", "-i", "-",
            "-vf", filters, *encoder, "-threads", "4", path],
           input=pixels, check=True, timeout=30)


def shot(win, size=WINDOW):
    pixels = win.get_image(0, 0, *size, X.ZPixmap, 0xffffff)
    return Image.frombytes("RGB", size, pixels.data, "raw", "BGRX")


def regions(image, fullscreen):
    w, h = image.size
    if fullscreen:
        return (0, 0, w, h - 100), (0, 0, w, 55)
    return (2, 48, w - 2, h - 100), (2, 48, 50, h - 100)


def difference(a, b, rect):
    return max(ImageStat.Stat(ImageChops.difference(a.crop(rect), b.crop(rect))).mean)


def capture(args, bus, screen, backend, exe):
    full = (screen.screen().width_in_pixels, screen.screen().height_in_pixels)
    folder = args.isolated / backend
    folder.mkdir()
    env = os.environ | prepare(folder, "slint", args.hardware)
    env.update(SLINT_BACKEND="winit-" + backend, VP_VIDEO_TRACE="1")
    if args.gles2 and backend == "femtovg":
        env["MESA_GLES_VERSION_OVERRIDE"] = "2.0"
    images = {}

    def xdo(*cmd):
        sp.run(["xdotool", *map(str, cmd)], check=True, timeout=4)

    with child(folder / "player.log", exe, args.isolated / "bars.mkv", env=env) as app:
        xdo("mousemove", 1150, 40)
        wait(lambda: bus.name_has_owner(SERVICE))
        obj = bus.get_object(SERVICE, "/org/mpris/MediaPlayer2")
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        win = bench["find_window"](screen, app.pid, WINDOW)
        xdo("windowactivate", "--sync", win.id, "windowfocus", win.id)
        wait(lambda: shot(win).getpixel((120, 180)), lambda rgb: rgb[0] > 170 and rgb[2] < 75)
        if args.hardware and backend == "femtovg":
            print(bench["graphics_memory"](app.pid))
        dbus.Interface(obj, PLAYER).Pause()
        wait(lambda: props.Get(PLAYER, "PlaybackStatus"), lambda state: state == "Paused")
        images["paused"] = shot(win)

        def changed(image):
            return difference(image, images["paused"], (20, 60, 420, 260))

        xdo("key", "ctrl+i")
        images["info"] = wait(lambda: shot(win), lambda image: changed(image) > 10)
        check(difference(images["info"], images["paused"], (550, 60, 1020, 580)) <= 5, "浮层外画面异常")
        xdo("key", "ctrl+i")
        images["restored"] = wait(lambda: shot(win), lambda image: changed(image) < 1)

        def capture_hint(name, background):
            rect = OVERLAYS[name]

            def delta(image):
                return difference(image, background, rect)

            images[name] = wait(lambda: shot(win, background.size), lambda image: delta(image) > 15)
            xdo("mousemove", 1150, 40)
            wait(lambda: shot(win, background.size), lambda image: delta(image) < 1)

        decoder = detect(folder, "slint")
        xdo("mousemove", "--window", win.id, 540, 598)
        capture_hint("preview", images["paused"])
        xdo("windowsize", win.id, *RESIZED)
        for name, size in [("resized", RESIZED), ("fullscreen", full), ("windowed", RESIZED)]:
            if name != "resized":
                props.Set(bench["ROOT"], "Fullscreen", dbus.Boolean(size == full))
            win = bench["find_window"](screen, app.pid, size)
            sleep(.3)
            images[name] = shot(win, size)
            if name == "fullscreen":
                xdo("key", "Down")
                capture_hint("volume", images[name])
        dbus.Interface(obj, bench["ROOT"]).Quit()
        check(app.wait(timeout=5) == 0, f"{backend} 退出失败")
    for name, image in images.items():
        image.save(folder / f"{name}.png")
    print(backend, decoder)
    if args.hardware:
        check(decoder.endswith(":hardware"), "未使用 NVDEC")
    if backend == "femtovg":
        log = (folder / "player.log").read_text(errors="replace")
        check("视频上下文 OpenGL" in log and "渲染器 " in log, "未记录 OpenGL 上下文与渲染器")
        if args.gles2:
            check("视频上下文 OpenGL ES 2.0" in log, "未获得 OpenGL ES 2.0 上下文")
            check("视频纹理不可用，改用软件合成" in log and "YUV texture" not in log,
                  "低版本上下文没有退回软件合成")
        elif args.hdr:
            check("YUV texture YUV420P10 (HDR)" in log, "未使用 10 位 HDR 纹理")
        else:
            marker = "YUV texture NV12" if args.hardware else "YUV texture I420"
            check(marker in log, f"未使用 {marker}")
        if args.cuda_gl:
            check("YUV texture NV12 (CUDA)" in log, "未使用 CUDA 纹理上传")
            check("CUDA 纹理注册或拷贝失败" not in log and "解码器回退" not in log, "CUDA 播放发生回退")
    return images


def run(args):
    configure_desktop(args.isolated, nvidia=args.hardware)
    fixture(args.isolated / "bars.mkv", args.hdr)
    bus, screen = dbus.SessionBus(), display.Display()
    with bench["window_manager"](args.isolated, nvidia=args.hardware):
        sleep(.8)
        before = capture(args, bus, screen, "software", args.reference or args.exe)
        after = capture(args, bus, screen, "femtovg", args.exe)
    for name, image in after.items():
        if name in OVERLAYS:
            delta = difference(image, before[name], OVERLAYS[name])
            print(f"{name} 浮层通道平均误差最大值 {delta:.2f}")
            check(delta <= 5, f"{name} 浮层不符")
            continue
        fullscreen = name == "fullscreen"
        area, edge = regions(image, fullscreen)
        delta = difference(image, before[name], area)
        bars = difference(image, before[name], edge)
        print(f"{name} 通道平均误差最大值 {delta:.2f}，氛围留白 {bars:.2f}")
        check(delta <= 5 and bars <= 5, f"{name} 画面或留白不符")
        width, height = image.size
        span = min(width, (height - (0 if fullscreen else 140)) * 16 / 9)
        for y, row in zip((height // 4, height * 2 // 3), BARS):
            for i, color in enumerate(row):
                pos = (round(width / 2 + span * (i - 3.5) / 8), y)
                rgb = image.getpixel(pos)
                target = before[name].getpixel(pos) if args.hdr else bytes.fromhex(color)
                check(max(abs(x - v) for x, v in zip(rgb, target)) <= 10,
                      f"{name} 色块 {color} 实际为 {rgb}，预期 {tuple(target)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("--reference", type=Path, help="软件渲染参照程序，默认与被测程序相同")
    parser.add_argument("--hardware", action="store_true", help="验证硬件解码，默认检查 I420")
    parser.add_argument("--hdr", choices=("smpte2084", "arib-std-b67"), help="对照 10 位 HDR 色块和软件色调映射")
    parser.add_argument("--gles2", action="store_true", help="用 Mesa 限制 OpenGL ES 版本，验证软件合成回退")
    parser.add_argument("--cuda-gl", action="store_true", help="验证 NVDEC 同时使用 CUDA 纹理上传")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    options = parser.parse_args()
    options.hardware |= options.cuda_gl
    if options.hdr and options.hardware:
        parser.error("HDR 色块使用 FFV1 软解，不能与 --hardware 或 --cuda-gl 同用")
    if options.gles2 and options.hardware:
        parser.error("--gles2 需要 Mesa 软件渲染，不能与 --hardware 或 --cuda-gl 同用")
    if not options.isolated:
        sys.exit(isolated_session("vp-slint-video-", nvidia=options.hardware))
    run(options)
