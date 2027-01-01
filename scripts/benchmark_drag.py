"""在 10 秒样片暂停于 7 秒时，实测进度条拖动后位置和画面的响应时间。"""
from time import monotonic, sleep

from Xlib import X
from Xlib.ext import xtest

from benchmark_video import WINDOW, frame_id


def measure_drag(window, position, cpu, *, matched=False, duration=1.):
    box = window.get_geometry()
    origin = box.root.translate_coords(window, 0, 0)
    before = position()
    if (box.width, box.height) != WINDOW or abs(before - 7_000_000) > 100_000:
        raise RuntimeError(f"拖动初始状态错误 {box.width}×{box.height}，位置 {before} µs")

    def move(fraction):
        inset, from_bottom = 88, 82
        x = round(inset + (box.width - 2 * inset) * fraction)
        xtest.fake_input(window, X.MotionNotify, x=origin.x + x, y=origin.y + box.height - from_bottom)
        window.display.flush()

    moves = 60
    seconds = 5 if matched else 3
    target = seconds * 1_000_000
    target_frame = seconds * 60
    frame_tolerance = 0 if matched else 1
    position_tolerance = 1_000 if matched else 100_000
    move(.7)
    sleep(.05)
    initial_cpu = cpu()
    started = monotonic()
    xtest.fake_input(window, X.ButtonPress, 1)
    window.display.flush()
    try:
        for i in range(1, moves + 1):
            sleep(max(0, started + duration * i / moves - monotonic()))
            move((7 + (seconds - 7) * i / moves) / 10)
        sleep(.05)
        during = position()
    finally:
        released = monotonic()
        xtest.fake_input(window, X.ButtonRelease, 1)
        window.display.flush()
    if abs(during - before) > 100_000:
        raise RuntimeError(f"松开前已跳转 {before} → {during} µs")
    response = visible = None
    while response is None or visible is None:
        if response is None:
            after = position()
            if abs(after - target) < position_tolerance:
                response = monotonic() - released
        if visible is None:
            frame = frame_id(window)
            if frame is not None and abs(frame - target_frame) <= frame_tolerance:
                visible = monotonic() - released
        if monotonic() - released > 3:
            raise RuntimeError(f"拖动后跳转超时，实际 {after} µs，帧号 {frame}")
        if response is None or visible is None:
            sleep(.003)
    return dict(drag_ms=round(response * 1000, 2), drag_frame_ms=round(visible * 1000, 2),
                drag_cpu_ms=round((cpu() - initial_cpu) * 1000), drag_moves=moves,
                drag_target_us=target, drag_position_us=after, drag_frame=frame)
