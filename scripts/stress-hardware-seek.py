#!/usr/bin/env python3
"""在隔离的 NVIDIA 桌面反复定位 4K60 样片，核对屏幕帧号、CUDA 解码和直传，并记录进程显存。"""
import argparse
from contextlib import contextmanager
import ctypes
import json
import os
from pathlib import Path
import random
import re
import runpy
import statistics
import subprocess as sp
import sys
from threading import Event, Thread
from time import monotonic, sleep

import dbus
import psutil
from Xlib import X, XK, display
from Xlib.ext import xtest

from benchmark_decoder import prepare
from benchmark_drag import measure_drag
from benchmark_video import WINDOW, configure_desktop, fixture, frame_id, isolated_session

bench = runpy.run_path(str(Path(__file__).with_name("benchmark-frontends.py")))
child, wait, check, PLAYER = (bench[k] for k in ("child", "wait", "check", "PLAYER"))
FPS = 60
FRAMES = 10 * FPS
FAULTS = {
    "oom": r"CUDA_ERROR_OUT_OF_MEMORY",
    "no_surface": r"No decoder surfaces left",
    "software": r"decoder software decode enabled name Video|FFmpeg playback \S+ software|解码器回退",
    "upload_failed": r"using host transfer|CUDA 纹理注册或拷贝失败|CUDA OpenGL texture upload failed|视频纹理不可用",
}


class ProcessInfo(ctypes.Structure):
    _fields_ = [("pid", ctypes.c_uint), ("memory", ctypes.c_ulonglong),
                ("gpu", ctypes.c_uint), ("compute", ctypes.c_uint)]


class GraphicsMemory:
    """经 NVML 读取第一块显卡上单个进程的显存，不受其他程序占用变化的影响。"""

    def __init__(self):
        self.nvml = ctypes.CDLL("libnvidia-ml.so.1")
        self.device = ctypes.c_void_p()
        check(self.nvml.nvmlInit_v2() == 0 and
              self.nvml.nvmlDeviceGetHandleByIndex_v2(0, ctypes.byref(self.device)) == 0, "无法读取 NVML")

    def used_mib(self, pid):
        count, items = ctypes.c_uint(64), (ProcessInfo * 64)()
        code = self.nvml.nvmlDeviceGetGraphicsRunningProcesses_v3(self.device, ctypes.byref(count), items)
        check(code == 0, f"NVML 查询失败 {code}")
        return next((item.memory >> 20 for item in items[:count.value] if item.pid == pid), 0)

    @contextmanager
    def peak(self, pid):
        """采样间隔约 5 毫秒，更短的尖峰可能漏记。读数失败或始终为零时报错。"""
        result, done, errors = {"mib": 0}, Event(), []

        def poll():
            try:
                while not done.wait(.005):
                    result["mib"] = max(result["mib"], self.used_mib(pid))
            except Exception as error:
                errors.append(error)

        thread = Thread(target=poll, daemon=True)
        thread.start()
        try:
            yield result
        finally:
            done.set()
            thread.join()
        if errors:
            raise RuntimeError(f"显存采样中断 {errors[0]}")
        check(result["mib"] > 0, "没有取得播放器的显存读数")


@contextmanager
def limited_memory(free_mib):
    """占住多余显存，使每次启动时的空闲量一致。桌面占用更高时无法补足，由实际读数反映。"""
    cuda, device, context = ctypes.CDLL("libcuda.so.1"), ctypes.c_int(), ctypes.c_void_p()
    free, total, block = ctypes.c_size_t(), ctypes.c_size_t(), ctypes.c_uint64()

    def call(name, *arguments):
        code = getattr(cuda, name)(*arguments)
        check(code == 0, f"{name} 失败 {code}")

    call("cuInit", 0)
    call("cuDeviceGet", ctypes.byref(device), 0)
    call("cuCtxCreate_v2", ctypes.byref(context), 0, device)
    try:
        call("cuMemGetInfo_v2", ctypes.byref(free), ctypes.byref(total))
        extra = free.value - (free_mib << 20)
        if free_mib and extra > 0:
            call("cuMemAlloc_v2", ctypes.byref(block), ctypes.c_size_t(extra))
            call("cuMemGetInfo_v2", ctypes.byref(free), ctypes.byref(total))
        yield free.value >> 20
    finally:
        cuda.cuCtxDestroy_v2(context)


def await_frame(window, target, start, timeout=3):
    while (shown := frame_id(window)) != target:
        check(monotonic() - start < timeout, f"未显示目标帧 {target}，实际 {shown}")
        sleep(.003)
    return round((monotonic() - start) * 1000, 2)


def faults(log):
    text = log.read_text(errors="replace")
    return {name: len(re.findall(pattern, text)) for name, pattern in FAULTS.items()}


def summarize(values):
    ordered = sorted(values)
    return dict(median=round(statistics.median(ordered), 2), p95=ordered[(len(ordered) * 95 - 1) // 100],
                min=ordered[0], max=ordered[-1])


def measure_keys(screen, window, seek):
    """从真实按键计时到目标帧稳定出现，另测反向逐帧与返回原位。"""
    def press(name, target):
        key = screen.keysym_to_keycode(XK.string_to_keysym(name))
        start = monotonic()
        xtest.fake_input(screen, X.KeyPress, key)
        xtest.fake_input(screen, X.KeyRelease, key)
        screen.flush()
        elapsed = await_frame(window, target, start)
        sleep(.08)
        check(frame_id(window) == target, f"{name} 后画面未停在第 {target} 帧")
        return elapsed

    origin = 3 * FPS
    seek(origin)
    await_frame(window, origin, monotonic())
    sleep(.25)
    jumps = []
    for _ in range(2):
        jumps.append(press("Right", origin + 15 * FPS))
        jumps.append(press("Left", origin))
    for offset in range(1, 6):
        press("period", origin + offset)
    back = [press("comma", origin + i) for i in (4, 3, 2)]
    forward = [press("period", origin + i) for i in (3, 4, 5)]
    return dict(jump_ms=jumps, back_ms=back, forward_ms=forward)


def measure(row, folder, exe, clip, bus, screen, memory, args):
    service = bench["common"]["SERVICE"] + ("_slint" if args.slint else "")
    env = prepare(folder, "slint" if args.slint else "cpp", True)
    if args.profile:
        env["VIDEOPLAYER_PROFILE"] = "1"
    log = folder / "player.log"
    order = random.Random(args.seed)
    with child(log, exe, clip, env=os.environ | env) as app:
        window = bench["find_window"](screen, app.pid, WINDOW)
        wait(lambda: frame_id(window), lambda n: n is not None)
        wait(lambda: bus.name_has_owner(service))
        obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
        player, props = dbus.Interface(obj, PLAYER), dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        process = psutil.Process(app.pid)

        def state(expected):
            wait(lambda: props.Get(PLAYER, "PlaybackStatus"), lambda s: s == expected)

        state("Playing")
        sp.run(["xdotool", "windowactivate", "--sync", str(window.id)], check=True, timeout=3)
        with memory.peak(app.pid) as peak:
            row["play"] = bench["playback"](window, WINDOW, lambda: bench["cpu_seconds"](process), args.play)
        row["play_mib"] = peak["mib"]
        player.Pause()
        state("Paused")
        track = props.Get(PLAYER, "Metadata")["mpris:trackid"]
        row.update(seeks=0, targets=[], latencies_ms=[], wrong=[], steps=0, resumes=0, first_fault=None)
        step_ms, resume_ms, first_ms, peaks = [], [], [], []
        single, bursts, submit = [], [], []

        def seek(target):
            # Matroska 样片按毫秒存储时间戳。向下截到微秒可能仍落在前一帧。
            player.SetPosition(track, round(target * 1000 / FPS) * 1000)

        if args.keys:
            row["keys"] = measure_keys(screen, window, seek)
        if args.drags:
            row["drags"] = []
            for _ in range(args.drags):
                seek(7 * FPS)
                await_frame(window, 7 * FPS, monotonic())
                result = measure_drag(window, lambda: int(props.Get(PLAYER, "Position")),
                                      lambda: bench["cpu_seconds"](process), matched=True, duration=.2)
                row["drags"].append(result)
                check(frame_id(window) == 5 * FPS, "拖动后未停在第五秒")

        # 包含单步和恢复播放，避免把出画后主解码器的追赶漏掉。
        cpu_start = bench["cpu_seconds"](process)
        # 末尾两秒留给恢复播放。固定步长从随机起点循环，随机模式每十次连发五个目标。
        limit = FRAMES - 2 * FPS
        if args.stride_frames:
            origin = order.randrange(limit)
        for index in range(1, args.seeks + 1):
            if args.stride_frames:
                targets = [(origin + (index - 1) * args.stride_frames) % limit]
            else:
                targets = [order.randrange(limit) for _ in range(5 if index % 10 == 0 else 1)]
            target = targets[-1]
            row["targets"].append(target)
            # 超时也保留该目标的位置，防止后续耗时和帧号错位。
            row["latencies_ms"].append(None)
            with memory.peak(app.pid) as peak:
                start = monotonic()
                for each in targets:
                    seek(each)
                sent = monotonic()
                try:
                    elapsed = await_frame(window, target, start)
                    row["latencies_ms"][-1] = elapsed
                    if len(targets) > 1:
                        bursts.append(elapsed)
                        submit.append(round((sent - start) * 1000, 2))
                    else:
                        single.append(elapsed)
                    sleep(.05)
                    check(frame_id(window) == target, "目标画面出现后又变化")
                    # 步长为一时，额外单步会提前显示下一次要计时的目标。
                    if index % 2 == 0 and args.stride_frames != 1:
                        # 精确预览和主解码器交接时，单步也必须恰好前进一帧。
                        start = monotonic()
                        sp.run(["xdotool", "key", "period"], check=True, timeout=3)
                        step_ms.append(await_frame(window, target + 1, start))
                        row["steps"] += 1
                    if index % 20 == 0:
                        start = monotonic()
                        player.Play()
                        previous = target + (args.stride_frames != 1)
                        initial = previous
                        through = target + (FPS if args.slint else 6)
                        while previous <= through:
                            value = frame_id(window)
                            check(value is not None and value >= previous, f"续播时帧号回退或消失 {previous} → {value}")
                            if previous == initial and value > initial:
                                first_ms.append(round((monotonic() - start) * 1000, 2))
                            previous = value
                            check(monotonic() - start < 3, "恢复播放后画面未推进")
                            if previous <= through:
                                sleep(.003)
                        resume_ms.append(round((monotonic() - start) * 1000, 2))
                        row["resumes"] += 1
                        player.Pause()
                        state("Paused")
                except RuntimeError as error:
                    row["wrong"].append(dict(index=index, target=target, error=str(error)))
            peaks.append(peak["mib"])
            row["seeks"] = index
            if row["first_fault"] is None and any(faults(log).values()):
                row["first_fault"] = index
        latency = [ms for ms in row["latencies_ms"] if ms is not None]
        row["latency_ms"] = summarize(latency) if latency else None
        row["single_ms"] = summarize(single) if single else None
        row["burst_ms"] = summarize(bursts) if bursts else None
        row["burst_submit_ms"] = summarize(submit) if submit else None
        row["step_ms"] = summarize(step_ms) if step_ms else None
        row["first_advance_ms"] = summarize(first_ms) if first_ms else None
        row["resume_ms"] = summarize(resume_ms) if resume_ms else None
        row["seek_peak_mib"] = max(peaks)
        row["seek_peak_trend_mib"] = [max(peaks[i:i + 10]) for i in range(0, len(peaks), 10)]
        row["rss_mib"] = round(process.memory_info().rss / 2**20, 1)
        if args.profile:
            status = Path(f"/proc/{app.pid}/status").read_text()
            peak = re.search(r"^VmHWM:\s+(\d+) kB", status, re.MULTILINE)
            if peak:
                row["peak_rss_mib"] = round(int(peak[1]) / 1024, 1)
        if args.settle_ms:
            row["threads"] = process.num_threads()
            sleep(args.settle_ms / 1000)
            state("Paused")
            row["settled"] = dict(ms=args.settle_ms, threads=process.num_threads(), fds=process.num_fds(),
                                  rss_mib=round(process.memory_info().rss / 2**20, 1),
                                  vram_mib=memory.used_mib(app.pid))
        row["sequence_cpu_ms"] = round((bench["cpu_seconds"](process) - cpu_start) * 1000)
        dbus.Interface(obj, bench["ROOT"]).Quit()
        check(app.wait(timeout=5) == 0, "退出失败")
    row["faults"] = faults(log)
    events = log.read_text(errors="replace")
    if args.profile:
        stages = {}
        for stage, micros in re.findall(r"playback profile (\w+) (\d+) us", events):
            stages.setdefault(stage, []).append(int(micros))
        row["profile_us"] = {stage: dict(count=len(times), **summarize(times)) for stage, times in stages.items()}
        row["preview_hits"] = events.count("presenting seek preview")
        row["preroll"] = [
            dict(packets=int(packets), frames=int(frames), continued=continued == "true")
            for packets, frames, continued in re.findall(
                r"preview preroll packets=(\d+) frames=(\d+) continued=(true|false)", events)
        ]
    if args.slint:
        row["software_previews"] = events.count("FFmpeg seek preview software ")
        row["hardware_handoffs"] = events.count("FFmpeg seek handoff hardware ")
    else:
        row["demux_seeks"] = events.count("demuxer performing seek")
    row["direct"] = "CUDA OpenGL texture upload enabled" in events
    row["passed"] = not row["wrong"] and not any(row["faults"].values()) and row["direct"]


def run(args):
    root = args.isolated
    configure_desktop(root, nvidia=not args.xvfb)
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb")
    clips = {}
    for kind in args.clips:
        clips[kind] = root / f"{kind}.mkv"
        duration = 21 if args.keys else 10
        fixture(clips[kind], FPS, 2160, codec="h264", key_seconds=args.key_seconds,
                duration=duration, b_frames=kind == "bframes")
        if args.audio:
            muxed = root / f"{kind}-audio.mkv"
            sp.run(["ffmpeg", "-v", "error", "-i", clips[kind], "-f", "lavfi", "-i",
                    f"sine=duration={duration}:sample_rate=44100", "-c:v", "copy", "-c:a", "pcm_s16le", muxed],
                   check=True, timeout=30)
            clips[kind] = muxed
    bus, screen, memory = dbus.SessionBus(), display.Display(), GraphicsMemory()
    passed = True
    with bench["window_manager"](root, nvidia=not args.xvfb):
        sleep(.8)
        for trial in range(1, args.rounds + 1):
            players = args.players if trial % 2 else args.players[::-1]
            for kind in args.clips:
                for number, exe in enumerate(players):
                    folder = root / f"{trial}-{kind}-{number}"
                    folder.mkdir(mode=0o700)
                    row = dict(player=str(exe), clip=kind, trial=trial, seed=args.seed,
                               key_seconds=args.key_seconds, stride_frames=args.stride_frames, audio=args.audio, passed=False)
                    try:
                        with limited_memory(args.free_mib) as row["free_mib"]:
                            measure(row, folder, exe, clips[kind], bus, screen, memory, args)
                    except Exception as error:
                        row["error"] = str(error)
                    passed &= row["passed"]
                    print(json.dumps(row, ensure_ascii=False), flush=True)
    return int(not passed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("players", type=Path, nargs="+", help="要对照的 VideoPlayer，每轮依次运行")
    parser.add_argument("--slint", action="store_true", help="传入的可执行文件均为 Rust Slint 播放器")
    parser.add_argument("--clips", choices=("plain", "bframes"), nargs="+", default=["plain", "bframes"])
    parser.add_argument("--key-seconds", type=int, choices=(1, 2), default=2, help="样片的关键帧间隔，单位为秒")
    parser.add_argument("--stride-frames", type=int, default=0, help="连续向前定位的帧间隔，0 表示随机定位")
    parser.add_argument("--keys", action="store_true", help="先测快进快退和双向逐帧，样片延长至 21 秒")
    parser.add_argument("--audio", action="store_true", help="给帧号样片封装 PCM 音轨，覆盖有声续播")
    parser.add_argument("--profile", action="store_true", help="记录解码追赶、精确预览、显存等待和纹理上传耗时")
    parser.add_argument("--drags", type=int, default=0, help="定位前反复用 200 毫秒从第七秒拖回第五秒")
    parser.add_argument("--seeks", type=int, default=100)
    parser.add_argument("--rounds", type=int, default=1, help="对照轮数，偶数轮反转播放器顺序")
    parser.add_argument("--play", type=float, default=1.3, help="定位前连续播放并采样的秒数")
    parser.add_argument("--settle-ms", type=int, default=0, help="定位结束后保持暂停，等待指定毫秒数再测驻留内存、显存和线程")
    parser.add_argument("--free-mib", type=int, default=0, help="每次启动前占用显存，只留下指定的空闲量，0 表示不限制")
    parser.add_argument("--seed", type=int, default=487)
    parser.add_argument("--xvfb", action="store_true",
                        help="当前用户不能打开 DRM 设备时改用 Xvfb，播放器启动命令须自行接入 NVIDIA OpenGL")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.drags < 0 or (args.drags and args.keys):
        parser.error("拖动次数不能为负数，拖动与按键使用不同长度的样片，需分开运行")
    if args.slint and args.profile:
        parser.error("--profile 需要 C++ 播放器")
    if not 0 <= args.stride_frames < FRAMES - 2 * FPS:
        parser.error("步长必须非负且小于可定位的帧数")
    if args.settle_ms < 0:
        parser.error("暂停等待毫秒数不能为负数")
    if args.seeks < 1 or args.rounds < 1 or args.free_mib < 0 or not 0 < args.play <= 7:
        parser.error("定位次数和轮数须为正数，空闲显存不能为负数，播放采样不超过 7 秒")
    if not args.isolated:
        sys.exit(isolated_session("vp-seek-", nvidia=not args.xvfb))
    sys.exit(run(args))
