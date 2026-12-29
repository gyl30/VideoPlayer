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


def isolated_session(prefix):
    root = Path(tempfile.mkdtemp(prefix=prefix))
    print(f"测试记录位于 {root}", file=sys.stderr)
    config = root / "bus.conf"
    lines = Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
    config.write_text("\n".join(line for line in lines if "<standard_session_servicedirs" not in line))
    return sp.call(["xvfb-run", "-a", "-s", f"-screen 0 {FULL[0]}x{FULL[1]}x24", "dbus-run-session",
                    f"--config-file={config}", "--", sys.executable, "-B", sys.argv[0],
                    "--isolated", root, *sys.argv[1:]])


def configure_desktop(root):
    os.environ.update(XDG_RUNTIME_DIR=str(root), XDG_CACHE_HOME=str(root / "cache"),
                      XDG_DATA_HOME=str(root / "data"), GDK_BACKEND="x11", GSK_RENDERER="cairo",
                      LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="3")
    os.environ.pop("WAYLAND_DISPLAY", None)


def fixture(path, fps, height, *, h264=False):
    frames = bytearray()
    for i in range(10 * fps):
        row = [16] + [235 if i & (1 << bit) else 16 for bit in range(FRAME_BITS)] + [235]
        marker = b"".join(bytes([v]) * (160 // BANDS) for v in row)
        if h264:
            gradient = bytes(16 + (x + i * 3) % 220 for x in range(160))
            frames.extend(gradient * 32 + marker * 26 + gradient[::-1] * 32)
        else:
            frames.extend(marker * 90)
        frames.extend(bytes([128]) * (160 * 90 // 2))
    encoder = (["x264enc", "speed-preset=ultrafast", "tune=zerolatency", "threads=4",
                f"key-int-max={fps}", "!", "matroskamux"] if h264 else
               ["vp8enc", "deadline=1", "cpu-used=16", "threads=4",
                f"keyframe-max-dist={fps}", "!", "webmmux"])
    sp.run(["gst-launch-1.0", "-q", "fdsrc", "!", "rawvideoparse", "format=i420",
            "width=160", "height=90", f"framerate={fps}/1", "!", "videoscale", "method=0",
            "!", f"video/x-raw,width={height * 16 // 9},height={height}", "!", *encoder,
            "!", "filesink",
            f"location={path}"], input=frames, check=True, timeout=90)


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


def sample_frames(window, size, first, seconds, fps, *, screenshot=None):
    start = previous = monotonic()
    last = first
    changes = samples = 0
    longest = 0.
    while monotonic() - start < seconds:
        value = frame_id(window, size)
        if value is None or not last <= value < 10 * fps:
            if screenshot:
                sp.run(["import", "-window", str(window.id), str(screenshot)])
            raise RuntimeError(f"帧号标记异常 {last} → {value}")
        samples += 1
        if value != last:
            now = monotonic()
            longest = max(longest, now - previous)
            previous = now
            changes += 1
            last = value
        sleep(.003)
    end = monotonic()
    elapsed = end - start
    if samples <= 2 * fps * elapsed:
        raise RuntimeError(f"采样速度不足，{elapsed:.2f} 秒内仅 {samples} 次")
    return dict(changes=changes, advanced=last - first, samples=samples, elapsed=elapsed,
                max_gap_ms=round(1000 * max(longest, end - previous)))
