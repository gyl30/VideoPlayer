import os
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


def isolated_session(prefix, *, nvidia=False):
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
        code = sp.call([*bus, "cage", "-d", "--", "bash", launch, root, *command], env=env)
        status = root / "exit-status"
        return code or (int(status.read_text()) if status.exists() else 1)
    return sp.call(["xvfb-run", "-a", "-s", f"-screen 0 {FULL[0]}x{FULL[1]}x24", *bus, *command])


def configure_desktop(root, *, nvidia=False):
    os.environ.update(XDG_RUNTIME_DIR=str(root), XDG_CACHE_HOME=str(root / "cache"),
                      XDG_DATA_HOME=str(root / "data"), GDK_BACKEND="x11")
    if not nvidia:
        os.environ.update(GSK_RENDERER="cairo", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3")
    os.environ.pop("WAYLAND_DISPLAY", None)


def fixture(path, fps, height, *, h264=False, key_seconds=1, duration=10, b_frames=False):
    frames = bytearray()
    for i in range(duration * fps):
        row = [16] + [235 if i & (1 << bit) else 16 for bit in range(FRAME_BITS)] + [235]
        marker = b"".join(bytes([v]) * (160 // BANDS) for v in row)
        if h264:
            gradient = bytes(16 + (x + i * 3) % 220 for x in range(160))
            frames.extend(gradient * 32 + marker * 26 + gradient[::-1] * 32)
        else:
            frames.extend(marker * 90)
        frames.extend(bytes([128]) * (160 * 90 // 2))
    reorder = ["bframes=3", "b-adapt=false", "b-pyramid=true"] if b_frames else []
    encoder = (["x264enc", "speed-preset=ultrafast", "tune=zerolatency", "threads=4", *reorder,
                f"key-int-max={fps * key_seconds}", "!", "matroskamux"] if h264 else
               ["vp8enc", "deadline=1", "cpu-used=16", "threads=4",
                f"keyframe-max-dist={fps * key_seconds}", "!", "webmmux"])
    sp.run(["gst-launch-1.0", "-q", "fdsrc", "!", "rawvideoparse", "format=i420",
            "width=160", "height=90", f"framerate={fps}/1", "!", "videoscale", "method=0",
            "!", f"video/x-raw,width={height * 16 // 9},height={height}", "!", *encoder,
            "!", "filesink",
            f"location={path}"], input=frames, check=True, timeout=max(90, 4 * duration))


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


def sample_frames(window, size, first, seconds, fps, *, screenshot=None, duration=10):
    start = previous = monotonic()
    last = first
    changes = samples = 0
    intervals = []
    longest = 0.
    while monotonic() - start < seconds:
        value = frame_id(window, size)
        if value is None or not last <= value < duration * fps:
            if screenshot:
                sp.run(["import", "-window", str(window.id), str(screenshot)])
            raise RuntimeError(f"帧号标记异常 {last} → {value}")
        samples += 1
        if value != last:
            now = monotonic()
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
