# C++ 与 Rust 播放器功能对照

C++ 使用 Qt、FFmpeg 和 SDL2。11 个 Rust 前端共用同一套 GStreamer 播放内核和列表逻辑。两版的配置、历史与构建产物相互独立。构建命令及依赖见 [Rust 播放器](rust-player.md)。

## 已验证的行为

| 场景 | 验证范围 | 如何复测 |
| --- | --- | --- |
| 播放、暂停、跳转、停止、切换文件、全屏、单实例 | Linux X11 的 11 个前端，检查窗口像素和 MPRIS 状态 | `scripts/test-rust-players.sh` |
| 原生 Wayland | 除 Makepad 外的 10 个前端，检查建立窗口、播放、暂停、前后跳转、全屏往返、置顶失败提示和新列表落盘 | `scripts/test-wayland.sh` |
| 播放位置和音画切换 | C++ 与 Rust GTK4，使用同一段 VP8/Vorbis 视频、虚拟声卡和真实窗口 | `python3 scripts/compare-players.py` |
| HDR 转 SDR | C++ 与 Rust GTK4，分别检查 PQ 和 HLG 的三个灰阶，每个 RGB 通道与参考值相差至多 3 级 | `VP_COMPARE_HDR=1 python3 scripts/compare-players.py` |
| 字幕 | 共享内核检查 SRT、ASS、SSA 的显示和跳转、旧编码与失败恢复。GTK4 窗口检查内嵌 PGS、VobSub 图形的出现和清除 | `cargo test --locked -p player-core subtitle` 和 `scripts/test-subtitles.sh` |
| 解码器故障 | H.264 硬解出帧后，向总线注入来自该解码器的错误，要求软解出帧，保留暂停、位置及第二音轨 | 见下方双音轨样片 |
| 连播与逐帧 | 共享内核检查章节、A–B 循环、变帧率逐帧、暂停续播、缩略图预览和切轨 | `cargo test --locked -p player-core player::tests` |
| 列表与历史 | 浏览另一列表时保持上下项和断点归属，移动、复制、删除、撤销和随机回退 | [随机操作重放](rust-player.md#重放随机界面和播放列表操作) |

先构建 `build/VideoPlayer` 和 Cargo 工作区。桌面脚本自行创建隔离的 Xvfb 和 D-Bus 会话。Wayland 另需 Cage，Xilem 和 Dioxus 的辅助组件仍需虚拟 X11 显示，脚本从客户端协议中确认主窗口建立了 Wayland 表面。两个桌面脚本均可传入前端名缩小范围。

音画对照另需 Python 的 dbus 和 Xlib、PulseAudio、`pacat`、`parec`、`pactl`。脚本在暂停时跳到 3250、4250 和 250 毫秒，检查颜色和位置，容差 80 毫秒。继续播放后采样四次画面与测试音切换，单次时差绝对值上限 150 毫秒。该指标包含虚拟设备和采样延迟，无法代表物理显示器与扬声器。HDR 和图形字幕脚本用 FFmpeg 命令行生成样片。Rust 播放器没有直接引入 FFmpeg。系统插件可用性决定实际格式覆盖。

## 双音轨硬解回退

需要 GStreamer 的 x264、Opus、Matroska、H.264 硬件与软件解码插件。测试使用独立配置开启硬件解码，机器无法硬解该样片时测试会失败。可用 Ctrl+I 检查日常播放使用的解码器。

```sh
export VP_HW_VIDEO="$(mktemp -d)/dual.mkv"
gst-launch-1.0 -q matroskamux name=m ! filesink location="$VP_HW_VIDEO" \
    videotestsrc num-buffers=120 pattern=smpte ! \
    video/x-raw,width=640,height=360,framerate=30/1,format=I420 ! \
    x264enc speed-preset=ultrafast key-int-max=30 ! h264parse ! queue ! m. \
    audiotestsrc wave=silence samplesperbuffer=480 num-buffers=400 ! \
    audio/x-raw,rate=48000 ! opusenc ! queue ! m. \
    audiotestsrc wave=silence samplesperbuffer=480 num-buffers=400 ! \
    audio/x-raw,rate=48000 ! opusenc ! queue ! m.
cargo test --locked -p player-core hardware_then_software -- --ignored --nocapture
```

## 渲染与可访问性边界

- 常规等比或拉伸播放时，GTK4 的 GDK 纹理持有紧密排列的 BGRA 映射，egui 转为 RGB 颜色后交给 OpenGL 缩放。环境光使用 32×32 背景。叠层、特殊画幅和其余九个前端仍由 Cairo 合成。硬解帧可能回读到系统内存，HDR 色调映射仍使用 CPU。
- 在 Xvfb、llvmpipe 三线程、GTK4 调试构建、900×800 窗口中，用 1080p 25 fps 的 VP8 灰阶片对比 `c6456a9` 与引入纹理路径的工作区构建。每轮预热约 650 毫秒，采样 3 秒，交替各跑 5 轮。进程 CPU 时间中位数从 1.65 秒降至 1.22 秒，范围分别为 1.59–1.69 秒和 1.21–1.25 秒。4K 样片各轮波动较大，无法确认 CPU 改善。没有据此估计发布版或物理 GPU 性能。
- Wayland 回归脚本使用拉丁字母输入列表名。Slint、Xilem 的输入事件测试覆盖组合文本与提交，尚未逐个验证真实中文输入法、读屏软件与候选框定位。控件语义也取决于工具包是否启用无障碍后端。
- 尚未覆盖所有编码、字幕样式、色域、硬件驱动故障、桌面合成器以及 Windows 和 macOS。
