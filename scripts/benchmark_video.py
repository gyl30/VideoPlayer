import json
import os
import shlex
from pathlib import Path
import subprocess as sp
import sys
import tempfile
from time import monotonic, sleep

from Xlib import X

FRAME_BITS = 14
BANDS = FRAME_BITS + 2
WINDOW = (1080, 680)
FULL = (1200, 800)


def isolated_session(prefix, *, nvidia=False, output_4k=False):
    root = Path(tempfile.mkdtemp(prefix=prefix))
    print(f"测试记录位于 {root}", file=sys.stderr)
    config = root / "bus.conf"
    lines = Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
    config.write_text("\n".join(line for line in lines if "<standard_session_servicedirs" not in line))
    command = [sys.executable, "-B", sys.argv[0], "--isolated", root, *sys.argv[1:]]
    bus = ["dbus-run-session", f"--config-file={config}", "--"]
    if nvidia:
        env = os.environ | dict(XDG_RUNTIME_DIR=str(root), XDG_CONFIG_HOME=str(root / "config"),
                                XDG_CACHE_HOME=str(root / "cache"), XDG_DATA_HOME=str(root / "data"),
                                WLR_BACKENDS="headless", WLR_HEADLESS_OUTPUTS="1", WLR_RENDERER="gles2")
        for key in ("DISPLAY", "WAYLAND_SOCKET", "WAYLAND_DISPLAY", "XAUTHORITY", "LIBGL_ALWAYS_SOFTWARE"):
            env.pop(key, None)
        launch = Path(__file__).with_name("benchmark-xwayland.sh")
        run = ["bash", str(launch), str(root), *map(str, command)]
        if output_4k:
            script = root / "run.sh"
            script.write_text(shlex.join(run) + "\nswaymsg exit\n")
            config = root / "sway.conf"
            config.write_text("output HEADLESS-1 mode --custom 3840x2160@60Hz\n"
                              'xwayland disable\ndefault_border none\nexec bash "$XDG_RUNTIME_DIR/run.sh"\n')
            compositor = ["sway", "--unsupported-gpu", "-c", config]
        else:
            compositor = ["cage", "-d", "--", *run]
        code = sp.call([*bus, *compositor], env=env)
        status = root / "exit-status"
        return code or (int(status.read_text()) if status.exists() else 1)
    width, height = (3840, 2160) if output_4k else FULL
    return sp.call(["xvfb-run", "-a", "-s", f"-screen 0 {width}x{height}x24", *bus, *command])


def configure_desktop(root, *, nvidia=False):
    os.environ.update(XDG_RUNTIME_DIR=str(root), XDG_CACHE_HOME=str(root / "cache"),
                      XDG_DATA_HOME=str(root / "data"))
    if not nvidia:
        os.environ.update(LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3")
    os.environ.pop("WAYLAND_DISPLAY", None)


def fixture(path, fps, height, *, codec="vp8", key_seconds=1, duration=10, b_frames=False, detail=False):
    frames = bytearray()
    for i in range(duration * fps):
        row = [16] + [235 if i & (1 << bit) else 16 for bit in range(FRAME_BITS)] + [235]
        marker = b"".join(bytes([v]) * (160 // BANDS) for v in row)
        if codec != "vp8":
            gradient = bytes(16 + (x + i * 3) % 220 for x in range(160))
            frames.extend(gradient * 32 + marker * 26 + gradient[::-1] * 32)
        else:
            frames.extend(marker * 90)
        frames.extend(bytes([128]) * (160 * 90 // 2))
    if codec == "h264":
        params = "scenecut=0" + (":bframes=3:b-adapt=0:b-pyramid=normal" if b_frames else "")
        encoder = ["-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-x264-params", params]
    elif codec in ("hevc", "hevc-pq"):
        params = "pools=4:scenecut=0:open-gop=0:log-level=error"
        if codec == "hevc-pq":
            params += ":colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc"
        encoder = ["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", params]
    elif codec == "av1":
        encoder = ["-c:v", "libaom-av1", "-cpu-used", "8", "-usage", "realtime", "-row-mt", "1"]
    else:
        encoder = ["-c:v", "libvpx", "-deadline", "realtime", "-cpu-used", "16"]
    scale = f"scale={height * 16 // 9}:{height}:flags=neighbor"
    if detail:
        scale += ",split[base][src];[src]crop=iw:ih/4,noise=alls=12:allf=t[band];[base][band]overlay"
    if codec == "hevc-pq":
        scale += ",format=yuv420p10le,setparams=range=tv:colorspace=bt2020nc:color_primaries=bt2020:color_trc=smpte2084"
    sp.run(["ffmpeg", "-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p",
            "-s", "160x90", "-r", str(fps), "-i", "-", "-vf", scale,
            *encoder, "-threads", "4", "-g", str(fps * key_seconds), path],
           input=frames, check=True, timeout=max(180, 8 * duration))
    if codec == "hevc-pq":
        probe = sp.check_output(["ffprobe", "-v", "error", "-select_streams", "v:0", "-of", "json",
                                 "-show_entries", "stream=pix_fmt,color_transfer,color_primaries", path], timeout=10)
        stream = json.loads(probe)["streams"][0]
        expected = dict(pix_fmt="yuv420p10le", color_transfer="smpte2084", color_primaries="bt2020")
        if not expected.items() <= stream.items():
            raise RuntimeError(f"样片缺少 10 位 PQ 或 BT.2020 标记 {stream}")


def frame_id(window, size=WINDOW):
    width, height = size
    band = (960 if size == WINDOW else width) // BANDS
    span = (BANDS - 1) * band
    x = (width - span) // 2
    data = window.get_image(x, height // 2, span + 1, 1, X.ZPixmap, 0xffffff).data
    row = data[::4 * band]
    if row[0] > 35 or row[-1] < 220:
        return None
    return sum((value > 128) << bit for bit, value in enumerate(row[1:-1]))


def sample_frames(window, size, first, seconds, fps, *, screenshot=None, duration=10, sample_memory=None):
    start = previous = monotonic()
    last = first
    changes = samples = 0
    intervals = []
    longest = 0.
    next_sample = start + 1
    while monotonic() - start < seconds:
        value = frame_id(window, size)
        if value is None or not last <= value < duration * fps:
            if screenshot:
                sp.run(["import", "-window", str(window.id), str(screenshot)])
            raise RuntimeError(f"帧号标记异常 {last} → {value}")
        samples += 1
        if value != last:
            now = monotonic()
            if sample_memory and now >= next_sample:
                sample_memory(round(now - start, 2))
                next_sample += 5
            longest = max(longest, now - previous)
            if changes:
                intervals.append(now - previous)
            previous = now
            changes += 1
            last = value
        sleep(.003)
    end = monotonic()
    elapsed = end - start
    if samples <= 2 * fps * elapsed:
        raise RuntimeError(f"采样速度不足，{elapsed:.2f} 秒内仅 {samples} 次")
    intervals.sort()

    def percentile(p):
        if intervals:
            return round(intervals[(len(intervals) * p - 1) // 1000] * 1000, 2)

    return dict(changes=changes, advanced=last - first, samples=samples, elapsed=elapsed,
                skipped=last - first - changes, p95_ms=percentile(950), p99_ms=percentile(990),
                p999_ms=percentile(999) if len(intervals) >= 1000 else None,
                gaps_over_2_frames=sum(gap > 2 / fps for gap in intervals),
                max_gap_ms=round(1000 * max(longest, end - previous)))
