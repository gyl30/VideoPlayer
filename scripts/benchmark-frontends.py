#!/usr/bin/env python3
"""在隔离 X11 会话中比较播放器的出帧、CPU、内存与交互延迟，逐次输出 JSON。"""
import argparse
import json
import os
from pathlib import Path
import random
import runpy
from statistics import median
import subprocess as sp
import sys
import xml.etree.ElementTree as ET
from time import monotonic, sleep

import dbus
import psutil
from Xlib import X, display
from Xlib.error import BadDrawable

from benchmark_decoder import detect, prepare
from benchmark_drag import measure_drag
from benchmark_video import (WINDOW, configure_desktop, fixture,
                             frame_id, isolated_session, sample_frames)

PLAYERS = ["cpp", "slint"]
ROOT = "org.mpris.MediaPlayer2"
common = runpy.run_path(str(Path(__file__).with_name("compare-players.py")))
child, wait, check, PLAYER = (common[k] for k in ("child", "await_value", "check", "PLAYER"))


def cpu_seconds(process):
    total = 0.
    for p in [process, *process.children(recursive=True)]:
        times = p.cpu_times()
        total += times.user + times.system
    return total


def voluntary_switches(process):
    # Linux 进程的统计只反映主线程，音频线程号在退出刷盘后从日志读取。
    counts = {}
    for thread in process.threads():
        try:
            counts[thread.id] = psutil.Process(thread.id).num_ctx_switches().voluntary
        except psutil.NoSuchProcess:
            pass
    return counts


def stationary(cpu, process=None):
    sleep(.3)
    if process is not None:
        before = voluntary_switches(process)
    initial, start = cpu(), monotonic()
    sleep(1)
    used = round(100 * (cpu() - initial) / (monotonic() - start), 1)
    if process is not None:
        after = voluntary_switches(process)
        return used, {t: after[t] - before[t] for t in before.keys() & after.keys()}
    return used, {}


def playback(window, size, cpu, seconds=1.3, duration=10, sample_memory=None):
    sleep(.3)
    last = wait(lambda: frame_id(window, size), lambda n: n is not None)
    initial = cpu()
    data = sample_frames(window, size, last, seconds, 60, duration=duration, sample_memory=sample_memory)
    used = cpu() - initial
    elapsed = data.pop("elapsed")
    return dict(**data, fps=round(data["changes"] / elapsed, 2),
                cpu_pct=round(100 * used / elapsed, 1))


def info_visible(window):
    width = 300
    pixels = window.get_image(80, 75, width, 90, X.ZPixmap, 0xffffff).data[::4]
    vertical_edges = sum(abs(a - b) > 80 for a, b in zip(pixels, pixels[width:]))
    return vertical_edges > 100


def find_window(screen, pid, size):
    def locate():
        ids = sp.run(["xdotool", "search", "--onlyvisible", "--pid", str(pid)], capture_output=True).stdout
        for xid in ids.split():
            window = screen.create_resource_object("window", int(xid))
            try:
                box = window.get_geometry()
            except BadDrawable:
                # 在枚举与查询之间窗口可能已销毁。
                continue
            if (box.width, box.height) == size:
                return window

    return wait(locate)


def graphics_memory(pid):
    devices = ET.fromstring(sp.check_output(["nvidia-smi", "-q", "-x"], timeout=5))
    for gpu in devices.findall("gpu"):
        for proc in gpu.findall("processes/process_info"):
            if proc.findtext("pid") == str(pid) and "G" in proc.findtext("type", ""):
                return dict(model=gpu.findtext("product_name"), memory=proc.findtext("used_memory"))
    raise RuntimeError(f"未检测到播放器进程 {pid} 的 NVIDIA 图形上下文")


def measure(row, folder, exe, clip, bus, screen, *, nvidia=False, soak=0, follow_up=False):
    name = row["name"]
    env = prepare(folder, name, row["hardware"])
    command = [exe, clip]
    if cpus := row.get("player_cpus"):
        command = ["taskset", "-c", ",".join(map(str, cpus)), *command]
    full = (screen.screen().width_in_pixels, screen.screen().height_in_pixels)
    service = common["SERVICE"] + ("" if name == "cpp" else "_" + name)
    check(not bus.name_has_owner(service), f"{service} 已被占用")
    row["stage"] = "startup"
    sp.run(["xdotool", "mousemove", "1150", "40"], check=True, timeout=3)
    begin = monotonic()
    with child(folder / "player.log", *command, env=os.environ | env) as app:
        win = find_window(screen, app.pid, WINDOW)
        wait(lambda: frame_id(win), lambda n: n is not None, interval=.003)
        row["startup_ms"] = round((monotonic() - begin) * 1000)
        wait(lambda: bus.name_has_owner(service))
        obj = bus.get_object(service, "/org/mpris/MediaPlayer2")
        player = dbus.Interface(obj, PLAYER)
        props = dbus.Interface(obj, dbus.PROPERTIES_IFACE)
        process = psutil.Process(app.pid)
        if cpus:
            check(set(process.cpu_affinity()) == set(cpus), "播放器实际 CPU 范围与请求不符")

        def cpu():
            return cpu_seconds(process)

        def position():
            return int(props.Get(PLAYER, "Position"))

        def state(expected):
            wait(lambda: props.Get(PLAYER, "PlaybackStatus"), lambda s: s == expected)

        def fullscreen(enabled):
            props.Set(ROOT, "Fullscreen", dbus.Boolean(enabled))
            wait(lambda: bool(props.Get(ROOT, "Fullscreen")) == enabled)
            return find_window(screen, app.pid, full if enabled else WINDOW)

        state("Playing")
        sp.run(["xdotool", "windowactivate", "--sync", str(win.id)], check=True, timeout=3)
        if row.get("media_info"):
            row["stage"] = "open_info"
            check(not info_visible(win), "打开媒体信息前画面已有文字")
            sp.run(["xdotool", "key", "ctrl+i"], check=True, timeout=3)
            wait(lambda: info_visible(win))
        row["stage"] = "window"
        seek_only = row.get("seek_only", False)
        if seek_only:
            wait(lambda: frame_id(win), lambda n: n is not None and n >= 30)
        else:
            row["window"] = playback(win, WINDOW, cpu)
        if row.get("media_info"):
            check(info_visible(win), "窗口播放期间媒体信息消失")
        tree = [process, *process.children(recursive=True)]
        row["processes"] = len(tree)
        row["rss_mib"] = round(sum(p.memory_info().rss for p in tree) / 2**20, 1)
        if nvidia:
            row["stage"] = "graphics"
            row["nvidia"] = graphics_memory(app.pid)
        if not seek_only:
            row["full_size"] = full
            row["stage"] = "fullscreen"
            full_win = fullscreen(True)

            def sample_memory(seconds):
                row.setdefault("soak_rss_mib", []).append([seconds, round(process.memory_info().rss / 2**20, 1)])

            row["full"] = playback(full_win, full, cpu, row["full_seconds"], soak + 10,
                                   sample_memory if soak else None)
            if row.get("media_info"):
                check(info_visible(full_win), "全屏播放期间媒体信息消失")
        player.Pause()
        state("Paused")
        if not seek_only:
            win = fullscreen(False)
        if row.get("media_info"):
            row["stage"] = "close_info"
            wait(lambda: info_visible(win))
            sp.run(["xdotool", "key", "ctrl+i"], check=True, timeout=3)
            wait(lambda: not info_visible(win))
        if name != "cpp":
            row["decoder"] = detect(folder, name)
        if not soak:
            switches = measure_seek(row, player, props, position, win, cpu, follow_up, process)
        row["stage"] = "idle"
        player.Stop()
        state("Stopped")
        row["idle_pct"], _ = stationary(cpu)
        row["stage"] = "quit"
        dbus.Interface(obj, ROOT).Quit()
        check(app.wait(timeout=5) == 0, "退出失败")
    if name == "cpp":
        row["decoder"] = detect(folder, name)
    if row["hardware"] or row.get("audio"):
        log = (folder / "player.log").read_text(errors="replace")
    if row["hardware"]:
        row["cuda_texture"] = "CUDA OpenGL texture upload enabled" in log
        row["cuda_fallback"] = "CUDA 纹理注册或拷贝失败" in log or "CUDA OpenGL texture upload failed" in log
    if name == "slint" and row["hardware"]:
        row["prepared_seeks"] = log.count("FFmpeg scrub prepared ")
        row["software_previews"] = log.count("FFmpeg seek preview software ")
        row["hardware_handoffs"] = log.count("FFmpeg seek handoff hardware ")
        check("解码器回退" not in log and "hwaccel initialisation returned error" not in log,
              "硬件解码失败或播放中途发生回退")
    if row.get("audio") and name == "slint":
        starts = [int(line.split()[-1]) // 1_000_000 for line in log.splitlines() if line.startswith("SDL audio queued ")]
        row["audio_starts_ms"] = starts
        check(len(starts) >= 2 and starts[0] < 100 and abs(starts[-1] - row["drag_target_us"] / 1000) < 100,
              f"首播或拖动续播时音频入队位置异常 {starts} ms")
    if row.get("audio") and name == "cpp":
        check("audio filter graph configured" in log, "没有解码音轨")
        row["seek_requests"] = log.count("demuxer seek requested")
        worker = next(line for line in log.splitlines() if "sdl audio backend process loop started" in line)
        row["paused_audio_switches"] = switches[int(worker.split()[2])]
    if not seek_only:
        for stage in ("window", "full"):
            row["stage"] = stage
            check(row[stage]["advanced"] > 0, f"{stage} 帧号未推进")
    if soak:
        check(abs(row["full"]["advanced"] - soak * 60) < 60, "长时间全屏播放进度异常")
    del row["stage"]


def measure_seek(row, player, props, position, win, cpu, follow_up, process):
    row["stage"] = "seek"
    sleep(.2)
    track = props.Get(PLAYER, "Metadata")["mpris:trackid"]
    start = monotonic()
    player.SetPosition(track, 7_000_000)
    wait_frame(win, 420, start)
    row["seek_ms"] = round((monotonic() - start) * 1000)
    row["paused_pct"], switches = stationary(cpu, process if row.get("audio") and row["name"] == "cpp" else None)
    row["paused_rss_mib"] = round(process.memory_info().rss / 2**20, 1)
    check(frame_id(win) == 420 and abs(position() - 7_000_000) < 100_000, "暂停位置不符")
    row["stage"] = "drag"
    matched = row.get("matched_drag", False)
    row.update(measure_drag(win, position, cpu, matched=matched))
    row["drag_rss_mib"] = round(process.memory_info().rss / 2**20, 1)
    if follow_up:
        check(abs(position() - row["drag_target_us"]) < 1_000, "拖动后位置不符")
        row["stage"] = "step"
        start = monotonic()
        before = cpu()
        sp.run(["xdotool", "key", "period"], check=True, timeout=3)
        wait_frame(win, row["drag_frame"] + 1, start)
        row["step_ms"] = round((monotonic() - start) * 1000, 2)
        row["step_cpu_ms"] = round((cpu() - before) * 1000)
        check(props.Get(PLAYER, "PlaybackStatus") == "Paused", "逐帧后未保持暂停")
        row["stage"] = "resume"
        first, row["resume_ms"] = resume(player, win, row["drag_frame"] + 1)
        row["handoff"] = sample_frames(win, WINDOW, first, 1, 60)
        check(row["handoff"]["advanced"] >= 54, "恢复播放后一秒内画面推进不足")
        check(props.Get(PLAYER, "PlaybackStatus") == "Playing", "恢复播放后状态不符")
        row["stage"] = "paused_resume"
        player.Pause()
        wait(lambda: props.Get(PLAYER, "PlaybackStatus"), lambda s: s == "Paused", interval=.003)
        sleep(.32 + .02 * (row["trial"] % 5))
        paused = frame_id(win)
        check(paused is not None, "暂停后无法辨认帧号")
        _, row["paused_resume_ms"] = resume(player, win, paused)
        check(props.Get(PLAYER, "PlaybackStatus") == "Playing", "暂停后续播状态不符")
    elif matched:
        sleep(.1)
        check(props.Get(PLAYER, "PlaybackStatus") == "Paused", "拖动后未保持暂停")
        check(frame_id(win) == row["drag_frame"] and abs(position() - row["drag_target_us"]) < 1_000,
              "拖动后画面或位置未稳定在目标帧")
    return switches


def resume(player, win, paused):
    start = monotonic()
    player.Play()
    while (first := frame_id(win) or 0) <= paused:
        check(monotonic() - start < 3, "恢复播放后画面未推进")
        sleep(.003)
    return first, round((monotonic() - start) * 1000, 2)


def wait_frame(win, target, start):
    while frame_id(win) != target:
        if monotonic() - start > 3:
            raise RuntimeError(f"未显示目标帧 {target}，实际 {frame_id(win)}")
        sleep(.003)


def window_manager(root, *, nvidia):
    plugins = [] if nvidia else ["composite", "opengl"]
    return child(root / "wm.log", "compiz", "--sm-disable", "core", *plugins, "place")


def check_drag_budget(trials, percent):
    """只比较同一批次完整正式轮的中位数。调用方负责在采样失败时跳过比较。"""
    passed = True
    for metric in ("drag_frame_ms", "drag_cpu_ms"):
        baseline = median(row[metric] for row in trials["baseline"])
        candidate = median(row[metric] for row in trials["candidate"])
        limit = baseline * (100 + percent) / 100
        ok = candidate <= limit
        print(f"{metric} 中位数 {baseline:.2f} → {candidate:.2f} ms，上限 {limit:.2f} ms，"
              f"{'通过' if ok else '超限'}", file=sys.stderr)
        passed &= ok
    return passed


def run(args):
    root = args.isolated
    configure_desktop(root, nvidia=args.nvidia)
    if args.reuse_cache:
        (root / "cache").mkdir(exist_ok=True)
    os.environ.update(SDL_AUDIODRIVER="dummy", QT_QPA_PLATFORM="xcb")
    clip = root / "frames.mkv"
    key_seconds = args.key_seconds or (2 if args.matched_drag else 1)
    fixture(clip, 60, args.height, codec=args.codec, key_seconds=key_seconds,
            duration=args.soak + 10, b_frames=args.b_frames, detail=args.detail)
    video_mbps = round(clip.stat().st_size * 8 / (args.soak + 10) / 1e6, 2)
    if args.audio:
        muxed = root / "audio.mkv"
        sp.run(["ffmpeg", "-v", "error", "-i", clip, "-f", "lavfi", "-i", "sine=duration=10:sample_rate=44100",
                "-c:v", "copy", "-c:a", "pcm_s16le", muxed], check=True, timeout=30)
        clip = muxed
    bus, screen = dbus.SessionBus(), display.Display()
    if args.output_4k:
        check((screen.screen().width_in_pixels, screen.screen().height_in_pixels) == (3840, 2160),
              "未能创建 3840×2160 输出")
    order = random.Random(487)
    failed = False
    trials = {"baseline": [], "candidate": []}
    with window_manager(root, nvidia=args.nvidia):
        sleep(.8)
        for i in range(0, args.rounds + 1):
            runs = [(name, args.cpp if name == "cpp" else args.bin_dir / f"player-{name}", "candidate")
                    for name in order.sample(args.players, len(args.players))]
            baseline = args.cpp_baseline or args.slint_baseline
            if baseline:
                runs.insert(0, (args.players[0], baseline, "baseline"))
                if i % 2 == 0:
                    runs.reverse()
            for name, exe, variant in runs:
                suffix = "-baseline" if variant == "baseline" else ""
                folder = root / f"{i}-{name}{suffix}"
                folder.mkdir(mode=0o700)
                row = dict(name=name, height=args.height, hardware=args.hardware, trial=i,
                           codec=args.codec, key_seconds=key_seconds, video_mbps=video_mbps, detail=args.detail,
                           matched_drag=args.matched_drag, media_info=args.media_info, b_frames=args.b_frames,
                           reuse_cache=args.reuse_cache)
                if args.seek_only:
                    row["seek_only"] = True
                else:
                    row["full_seconds"] = args.soak or args.full_sample
                if args.player_cpus:
                    row["player_cpus"] = args.player_cpus
                if args.audio:
                    row["audio"] = True
                if args.cpp_baseline or args.slint_baseline:
                    row["variant"] = variant
                if args.soak:
                    row["soak_seconds"] = args.soak
                try:
                    measure(row, folder, exe, clip, bus, screen, nvidia=args.nvidia,
                            soak=args.soak, follow_up=args.follow_up)
                    if "variant" in row and args.hardware and row["decoder"].endswith(":software"):
                        row["stage"] = "decoder"
                        raise RuntimeError("硬解对照中出现软件解码，本轮不可用于硬解比较")
                    if args.max_drag_regression_pct is not None and i > 0:
                        trials[variant].append(row)
                except Exception as error:
                    row["error"] = str(error)
                    failed = True
                print(json.dumps(row, ensure_ascii=False), flush=True)
    if args.max_drag_regression_pct is not None and not failed:
        failed = not check_drag_budget(trials, args.max_drag_regression_pct)
    return int(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--players", choices=PLAYERS, nargs="+", default=PLAYERS)
    parser.add_argument("--bin-dir", type=Path, default=Path("target/release"))
    parser.add_argument("--cpp", type=Path, default=Path("build/VideoPlayer"))
    parser.add_argument("--cpp-baseline", type=Path, help="与 --cpp 逐轮交换运行顺序，比较同一段视频")
    parser.add_argument("--slint-baseline", type=Path, help="与当前 Slint 逐轮交换运行顺序，比较同一段视频")
    sampling = parser.add_mutually_exclusive_group()
    sampling.add_argument("--full-sample", type=float, default=1.3, help="全屏采样秒数，保留跳转和拖动测试（1 至 5）")
    sampling.add_argument("--soak", type=int, default=0, help="延长全屏采样至指定秒数，跳过拖动测试")
    sampling.add_argument("--seek-only", action="store_true", help="窗口播放到第 30 帧后直接测定位，跳过连续播放和全屏采样")
    parser.add_argument("--follow-up", action="store_true", help="目标帧出现后立即逐帧并恢复播放")
    parser.add_argument("--audio", action="store_true", help="给逐帧样片加入 PCM 音轨，验证恢复播放")
    parser.add_argument("--height", type=int, choices=(1080, 2160), default=1080)
    parser.add_argument("--output-4k", action="store_true", help="使用 3840×2160 虚拟桌面，NVIDIA 模式需要 Sway")
    parser.add_argument("--codec", choices=("h264", "hevc", "hevc-pq", "av1"), default="h264")
    parser.add_argument("--key-seconds", type=int, choices=range(1, 11), help="关键帧最大间隔秒数")
    parser.add_argument("--detail", action="store_true", help="给画面上方四分之一加入动态噪声，提高实际码率")
    parser.add_argument("--matched-drag", action="store_true", help="用两秒关键帧间隔，严格核对拖动到第五秒的第 300 帧")
    parser.add_argument("--b-frames", action="store_true", help="在 H.264 样片中加入连续三张 B 帧，包含参考和非参考帧")
    parser.add_argument("--media-info", action="store_true", help="在窗口和全屏播放时显示媒体信息，跳转前关闭")
    parser.add_argument("--hardware", action="store_true")
    parser.add_argument("--player-cpus", type=int, nargs="+", help="仅限制播放器可用的逻辑 CPU 编号，需要 taskset")
    parser.add_argument("--nvidia", action="store_true", help="在隔离 Xwayland 窗口验证 NVIDIA 图形上下文")
    parser.add_argument("--reuse-cache", action="store_true", help="为驱动创建本次隔离会话共用的 XDG 缓存目录")
    parser.add_argument("--max-drag-regression-pct", type=int, metavar="PCT",
                        help="相对基线允许的松手出画和拖动 CPU 时间中位数增幅，至少测五对")
    parser.add_argument("--rounds", type=int, default=5, help="预热一轮后正式运行次数")
    parser.add_argument("--isolated", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.max_drag_regression_pct is not None:
        if not (args.slint_baseline or args.cpp_baseline) or not args.matched_drag or args.soak:
            parser.error("拖动回归检查需要基线和 --matched-drag，不能与 --soak 同用")
        if args.rounds < 5 or args.max_drag_regression_pct < 0:
            parser.error("拖动回归检查至少需要五对，允许增幅不能为负数")
    if args.player_cpus and not set(args.player_cpus) <= os.sched_getaffinity(0):
        parser.error("--player-cpus 必须是当前进程可用的 CPU 编号")
    if args.seek_only and (args.output_4k or args.media_info):
        parser.error("--seek-only 不执行全屏或媒体信息采样")
    if args.detail and args.media_info:
        parser.error("动态噪声会干扰媒体信息面板的文字检测")
    if args.b_frames and args.codec != "h264":
        parser.error("--b-frames 仅用于 H.264")
    if args.cpp_baseline and args.players != ["cpp"]:
        parser.error("C++ 版本对照要求 --players cpp")
    if args.slint_baseline and args.players != ["slint"]:
        parser.error("Slint 版本对照要求 --players slint")
    if args.audio and not args.follow_up:
        parser.error("音轨对照需要 --follow-up")
    if args.follow_up and (not args.matched_drag or args.soak):
        parser.error("逐帧测试需要 --matched-drag，不能与 --soak 同用")
    if not 1 <= args.full_sample <= 5:
        parser.error("全屏采样应在 1 到 5 秒内，长时间播放请使用 --soak")
    if not 0 <= args.soak <= 240:
        parser.error("全屏采样时长应在 0 到 240 秒内")
    if len(set(args.players)) != len(args.players):
        parser.error("前端名称不能重复")
    if args.rounds < 0:
        parser.error("轮数不能为负数")
    if not args.isolated:
        sys.exit(isolated_session("vp-frontends-", nvidia=args.nvidia, output_4k=args.output_4k))
    sys.exit(run(args))
