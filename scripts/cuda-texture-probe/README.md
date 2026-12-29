# CUDA 到 OpenGL 的画面传输实验

在同一 FFmpeg CUDA 解码器和 Qt 离屏 OpenGL 上下文中比较两条路径。

- `host` 用 `av_hwframe_transfer_data` 下载到复用的主存缓冲区，再用 `glTexSubImage2D` 上传亮度和色度。
- `gpu` 把 OpenGL 的 R8 和 RG8 纹理注册给 CUDA，每帧映射纹理并在显存内复制两个平面。绘制过程无需经由主存。

两个方案使用相同的 1280×720 帧缓冲和着色器。播放器已独立接入显存内传输，[正式播放复测](../../docs/frontend-benchmark.md)记录了适用范围和回退行为。实验不涉及向用户窗口提交画面、音视频同步、截图、环境光、HDR 或跨线程回退。

## 复测

在仓库根目录执行。需要 CMake、Qt 6 Gui 和 OpenGL、FFmpeg 开发库、ffnvcodec 头文件、提供 libcuda.so.1 的 NVIDIA 驱动，以及仓库 NVIDIA 横评使用的 Cage、Xwayland 和 Python 依赖。无需 CUDA toolkit。以下命令使用本机的逻辑核 16 到 23，在核心较少的机器上调整 taskset。

```bash
export PYTHONPATH="$PWD/scripts" PYTHONDONTWRITEBYTECODE=1
export TMPDIR="$(mktemp -d)"
probe=scripts/cuda-texture-probe
cmake -S "$probe" -B "$TMPDIR/build" -DCMAKE_BUILD_TYPE=Release
cmake --build "$TMPDIR/build" -j2
python3 -c 'import os; from pathlib import Path; from benchmark_video import fixture; fixture(Path(os.environ["TMPDIR"])/"frames.mkv", 60, 2160, h264=True, key_seconds=2)'
ffmpeg -hide_banner -loglevel error -f lavfi -i 'testsrc2=size=3840x2160:rate=60' -frames:v 60 -c:v libx264 -pix_fmt yuv420p -threads 4 -preset ultrafast -crf 20 -g 120 -bf 2 "$TMPDIR/color.mkv"
for name in frames color; do
    taskset -c 16-23 python3 "$probe/run.py" "$TMPDIR/build/cuda_texture_probe" "$TMPDIR/$name.mkv" >"$TMPDIR/$name.jsonl"
done
```

每个方案重新定位到片头，先解码绘制 8 帧，再取 30 帧。第 0 轮预热并校验全部 30 帧，随后交替测五对。每对逐帧核对时间戳，并在末帧核对两张纹理的完整 NV12 字节与渲染结果的完整 RGBA 字节。读回校验在计时区间外。

标准输出每行记录一轮的每帧平均值，标准错误输出五轮中位数、最小值、最大值，单位均为毫秒。

- `upload_ms` 从解码器返回 CUDA 画面到绘制完成，包含纹理传输和同步。
- `decode_draw_ms` 从获取下一帧到绘制完成，包含解复用、解码及上述时间。
- `cpu_ms` 为获取下一帧到绘制完成消耗的进程 CPU 时间。

实验在每帧绘制后调用 `glFinish`，用于确认 GPU 完成工作。播放器可以并行执行不同帧的解码与绘制，因此这些结果只能用于评估传输路线，不能换算成播放器帧率或精确跳转耗时。
