#!/usr/bin/env python3
"""在 Linux 隔离会话中比较 C++、Rust Slint 的播放位置、实际画面与音频。

从仓库根目录运行 python3 scripts/compare-players.py。需要 Xvfb、xdotool、
python3-dbus、python3-xlib、pulseaudio、pulseaudio-utils 和 GStreamer 的
VP8/Vorbis 插件。可用 VP_CPP_PLAYER 和 VP_RUST_PLAYER 指定其他构建产物。
设置 VP_COMPARE_DELAY_MS=200 或 -200 可检查声音推后或提前。
设置 VP_COMPARE_FFMPEG=1 只验证 Slint 的 FFmpeg 音视频同步，若改用系统解码则报错。
设置 VP_COMPARE_GAIN=1 可单独检查音量档位和放大后的峰值。
设置 VP_COMPARE_HDR=1 可单独验证 PQ 和 HLG 输出，需要 ffmpeg 生成测试片。
每次运行在一个临时目录保留媒体、日志和逐次采样。CPU 秒和末次 RSS 仅供
排查异常，受构建模式、软件渲染和系统负载影响。
"""

from contextlib import contextmanager
import os
from pathlib import Path
import struct
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

import dbus
from Xlib import X, display


PLAYER = "org.mpris.MediaPlayer2.Player"
SERVICE = "org.mpris.MediaPlayer2.VideoPlayer"
TRACK = "check.webm"


def fixture(path):
    # 偶数秒红屏静音，奇数秒蓝屏与 1 kHz 测试音同时开始。
    command = [
        "gst-launch-1.0", "-q", "webmmux", "name=m", "!", "filesink", f"location={path}",
        "concat", "name=v", "!", "vp8enc", "deadline=1", "keyframe-max-dist=25", "!", "queue", "!", "m.",
        "concat", "name=a", "!", "vorbisenc", "!", "queue", "!", "m.",
    ]
    for second in range(12):
        color, wave = ("blue", "sine") if second % 2 else ("red", "silence")
        command += [
            "videotestsrc", f"pattern={color}", "num-buffers=25", "!",
            "video/x-raw,width=320,height=180,framerate=25/1", "!", "v.",
            "audiotestsrc", f"wave={wave}", "freq=1000", "num-buffers=10",
            "samplesperbuffer=4800", "!", "audio/x-raw,rate=48000,channels=1", "!", "a.",
        ]
    sp.run(command, check=True, timeout=20)


@contextmanager
def child(log, *args, capture=False, env=None):
    with log.open("wb") as out, sp.Popen(
        args, stdout=sp.PIPE if capture else out, stderr=out, env=env
    ) as process:
        try:
            yield process
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=3)
                except sp.TimeoutExpired:
                    process.kill()


def await_value(query, accept=bool):
    deadline = monotonic() + 8
    while True:
        value = query()
        if accept(value):
            return value
        if monotonic() > deadline:
            raise RuntimeError(f"等待超时，最后读数为 {value!r}")
        sleep(0.03)


def check(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def window_for(pid, screen, size=(1000, 650)):
    def windows():
        result = sp.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(pid)],
            capture_output=True, text=True, check=False,
        )
        return result.stdout.split()
    window = screen.create_resource_object("window", int(await_value(windows)[-1]))
    window.configure(width=size[0], height=size[1])
    screen.sync()
    return window


def color(window):
    # Xvfb 使用 24 位 RGB，小端存储顺序为 BGRX。
    b, g, r = window.get_image(500, 325, 1, 1, X.ZPixmap, 0xffffff).data[:3]
    if r > 190 and b < 70 and g < 70:
        return "red"
    if b > 190 and r < 70 and g < 70:
        return "blue"
    return f"rgb({r},{g},{b})"


def observe_av(window, audio, log):
    os.set_blocking(audio.fileno(), False)
    start = monotonic()
    audio_edges, video_edges = [], []
    loud = False
    last = "red"
    with log.open("w") as out:
        print("elapsed_ms\tcolor\tpeak", file=out)
        while monotonic() - start < 4.25:
            current = color(window)
            samples = audio.read()
            ms = round(1000 * (monotonic() - start))
            peak = max(samples) - min(samples) if samples else None
            print(ms, current, peak, sep="\t", file=out)
            if current in ("red", "blue") and current != last:
                video_edges.append(ms)
                last = current
            if peak is not None and (peak > 6) != loud:
                loud = not loud
                audio_edges.append(ms)
            sleep(0.01)
    return video_edges, audio_edges


def cpu_seconds(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def compare_one(base, name, exe, service, bus, screen):
    check(not bus.name_has_owner(service), f"{service} 已被其他实例占用")
    with child(base / f"{name}.log", exe, base / TRACK) as app:
        await_value(lambda: bus.name_has_owner(service))
        obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
        player = dbus.Interface(obj, PLAYER)
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)

        def position():
            return round(int(props.Get(PLAYER, "Position")) / 1000)

        def state(expected):
            await_value(lambda: str(props.Get(PLAYER, "PlaybackStatus")), lambda v: v == expected)

        def row(action, target, expected):
            await_value(lambda: color(window), lambda v: v == expected)
            await_value(position, lambda v: abs(v - target) <= 80)
            sleep(0.15)
            actual = position()
            shown = color(window)
            state("Paused")
            print(name, action, target, actual, shown, sep="\t", flush=True)
            check(abs(actual - target) <= 80 and shown == expected, f"{action} 暂停位置或颜色不符")

        state("Playing")
        window = window_for(app.pid, screen)
        await_value(lambda: color(window), lambda v: v in ("blue", "red"))
        player.Pause()
        state("Paused")
        metadata = props.Get(PLAYER, "Metadata")
        track = metadata["mpris:trackid"]
        check(abs(metadata["mpris:length"] - 12_000_000) <= 80_000, "媒体时长不符")
        player.SetPosition(track, 3_250_000)
        row("SetPosition", 3250, "blue")
        player.Seek(1_000_000)
        row("Seek", 4250, "red")
        player.SetPosition(track, 250_000)
        row("Rewind", 250, "red")

        delay = int(os.getenv("VP_COMPARE_DELAY_MS", "0"))
        check(delay in (-200, 0, 200), "VP_COMPARE_DELAY_MS 只接受 -200、0 或 200")
        if delay:
            key = "bracketright" if delay > 0 else "bracketleft"
            sp.run(["xdotool", "windowfocus", str(window.id), "key", "--repeat", "2",
                    "--delay", "120", f"ctrl+{key}"], check=True, timeout=5)
            sleep(.25)
        with child(base / f"{name}.monitor", "parec", "--device=compare.monitor",
                   "--raw", "--format=u8", "--channels=1", "--rate=8000",
                   "--latency-msec=10", "--process-time-msec=10", capture=True) as recorder:
            sleep(0.2)
            cpu = cpu_seconds(app.pid)
            player.Play()
            state("Playing")
            video, audio = observe_av(window, recorder.stdout, base / f"{name}.tsv")
            elapsed = position()
            cpu = cpu_seconds(app.pid) - cpu
            pages = int(Path(f"/proc/{app.pid}/statm").read_text().split()[1])
            rss = pages * os.sysconf("SC_PAGE_SIZE") / 1048576
            print(f"{name} play_ms={elapsed} cpu_s={cpu:.2f} rss_MiB={rss:.1f}"
                  f" video_ms={video} audio_ms={audio}", flush=True)
            check(4200 <= elapsed <= 4800, "播放没有按正常速率推进")
            check(len(video) == len(audio) == 4, "预期观察到四次画面、音频切换")
            for i, t in enumerate(video):
                check(abs(t - (750 + 1000 * i)) <= 300, "画面切换时间与测试片不符")
            delta = [a - v for a, v in zip(audio, video)]
            print(f"{name} audio_minus_video_ms={delta}", flush=True)
            check(max(abs(d - delay) for d in delta) <= 150, f"音画时差偏离目标 {delay} 毫秒超过 150 毫秒")
        player.Stop()
        state("Stopped")
        dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
        check(app.wait(timeout=5) == 0, f"{name} 异常退出")


def compare_gain(base, players, bus):
    tone = base / "tone.wav"
    sp.run(["gst-launch-1.0", "-q", "audiotestsrc", "freq=1000", "volume=0.5", "num-buffers=750",
            "!", "audio/x-raw,format=S16LE,rate=48000,channels=2", "!", "wavenc", "!", "filesink",
            f"location={tone}"], timeout=15, check=True)
    for name, exe, service in players:
        with child(base / f"{name}.log", exe, tone) as app:
            await_value(lambda: bus.name_has_owner(service))
            obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
            props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
            await_value(lambda: props.Get(PLAYER, "PlaybackStatus"), lambda v: v == "Playing")
            for volume, expected in [(100, .5), (5, .5 / 128), (80, .256), (125, .9416), (150, 1.), (0, 0.)]:
                props.Set(PLAYER, "Volume", dbus.Double(volume / 100))
                await_value(lambda: props.Get(PLAYER, "Volume"), lambda v: round(v * 100) == volume)
                sleep(.48)
                with child(base / f"{name}.monitor", "parec", "--device=compare.monitor", "--raw",
                           "--format=s16le", "--rate=48000", "--channels=2", "--latency-msec=10",
                           capture=True) as recorder:
                    os.set_blocking(recorder.stdout.fileno(), False)
                    samples = bytearray()
                    target_bytes = 4800 * 2 * 2

                    def recorded():
                        samples.extend(recorder.stdout.read() or b"")
                        return len(samples) >= target_bytes

                    await_value(recorded)
                peak = max(abs(x) for x, in struct.iter_unpack("<h", samples[:target_bytes])) / 32767
                print(f"{name} 音量 {volume}% 峰值 {peak:.6f}", flush=True)
                check(abs(peak - expected) <= .001, f"{name} 音量 {volume}% 实际峰值异常")
            dbus.Interface(obj, "org.mpris.MediaPlayer2").Quit()
            check(app.wait(timeout=5) == 0, f"{name} 异常退出")


def compare_hdr(base, players, screen):
    # 与 C++ render_tests::color 共用测试电平，在同一画面中检查三条灰阶。
    for transfer, levels, reference in [
        ("smpte2084", (377, 466, 723), (89, 148, 255)),
        ("arib-std-b67", (64, 721, 940), (0, 214, 255)),
    ]:
        a, b, c = levels
        path = base / f"{transfer}.mkv"
        source = (
            "color=black:s=384x216:r=10:d=6,format=yuv420p10le,"
            f"geq=lum='if(lt(X,W/3),{a},if(lt(X,2*W/3),{b},{c}))':cb=512:cr=512,"
            f"setparams=range=tv:colorspace=bt2020nc:color_primaries=bt2020:color_trc={transfer}"
        )
        sp.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", source, "-c:v", "ffv1",
                "-color_range", "tv", "-colorspace", "bt2020nc", "-color_primaries", "bt2020",
                "-color_trc", transfer, path], check=True, timeout=20)
        for name, exe, _ in players:
            with child(base / f"{name}-{transfer}.log", exe, path) as app:
                window = window_for(app.pid, screen)

                def patches():
                    return [tuple(window.get_image(x, 325, 1, 1, X.ZPixmap, 0xffffff).data[2::-1])
                            for x in (220, 500, 780)]

                # Slint 调整窗口后会短暂显示旧尺寸的画面，此时两个采样点可能落在同一条上。
                values = await_value(patches, lambda rgb: len(set(rgb)) == 3 and min(rgb[2]) > 200)
                print(name, transfer, values, flush=True)
                check(all(abs(channel - target) <= 3 for triplet, target in zip(values, reference)
                          for channel in triplet), f"{name} {transfer} 灰阶不符，预期 {reference}")


def compare(base):
    socket = base / "pulse"
    os.environ.update(
        SDL_AUDIODRIVER="pulseaudio", PULSE_SERVER=f"unix:{socket}",
        QT_QPA_PLATFORM="xcb", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3",
    )
    os.environ.pop("WAYLAND_DISPLAY", None)
    for key in ["XDG_CONFIG_HOME", "XDG_RUNTIME_DIR", "XDG_DATA_HOME", "XDG_CACHE_HOME"]:
        path = base / key
        path.mkdir(mode=0o700)
        os.environ[key] = str(path)
    target = Path(os.getenv("CARGO_TARGET_DIR", "target"))
    players = [
        ("cpp", os.getenv("VP_CPP_PLAYER", "build/VideoPlayer"), SERVICE),
        ("slint", os.getenv("VP_RUST_PLAYER", target / "debug/player-slint"), SERVICE + "_slint"),
    ]
    if os.getenv("VP_COMPARE_FFMPEG") == "1":
        check(not any(os.getenv(k) == "1" for k in ("VP_COMPARE_GAIN", "VP_COMPARE_HDR")),
              "FFmpeg 音画同步验证需要单独运行")
        os.environ.update(VP_PLAYBACK="ffmpeg", VP_VIDEO_TRACE="1")
        players = [player for player in players if player[0] == "slint"]
    if os.getenv("VP_COMPARE_HDR") == "1":
        return compare_hdr(base, players, display.Display())
    gain = os.getenv("VP_COMPARE_GAIN") == "1"
    if not gain:
        fixture(base / TRACK)
    with child(base / "pulse.log", "pulseaudio", "-n", "--daemonize=no", "--use-pid-file=no",
               "--exit-idle-time=-1", f"--load=module-native-protocol-unix socket={socket}",
               "--load=module-null-sink sink_name=compare rate=48000"):
        await_value(lambda: sp.run(["pactl", "list", "short", "sinks"], capture_output=True).stdout,
                    lambda value: b"compare" in value)
        # 让空接收器在播放前进入低延迟模式，排除首次唤醒时的空白缓冲。
        with child(base / "silent.log", "pacat", "--playback", "--latency-msec=10", "--raw", "/dev/zero"):
            sleep(2.1)
            bus = dbus.SessionBus()
            if gain:
                return compare_gain(base, players, bus)
            screen = display.Display()
            print("player\taction\ttarget_ms\tobserved_ms\tcolor", flush=True)
            for name, exe, service in players:
                compare_one(base, name, exe, service, bus, screen)
                if os.getenv("VP_COMPARE_FFMPEG") == "1":
                    log = (base / f"{name}.log").read_text(errors="replace")
                    check("FFmpeg playback VP8" in log and "解码器回退" not in log,
                          "未全程使用 FFmpeg 解码样片")


if __name__ == "__main__":
    if sys.argv[1:] == ["--isolated"]:
        base = Path(tempfile.mkdtemp(prefix="vp-compare-"))
        print(f"运行记录保存在 {base}", flush=True)
        compare(base)
    elif len(sys.argv) > 1:
        sys.exit(__doc__)
    else:
        lines = Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
        with tempfile.NamedTemporaryFile(mode="w") as config:
            config.write("\n".join(line for line in lines if "<standard_session_servicedirs" not in line))
            config.flush()
            sys.exit(sp.call([
                "xvfb-run", "-a", "-s", "-screen 0 1400x960x24",
                "dbus-run-session", f"--config-file={config.name}", "--",
                sys.executable, __file__, "--isolated",
            ]))
