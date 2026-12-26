# VideoPlayer 的 Rust 版本

在仓库根目录用 Cargo 选择一个窗口框架。以下命令以 GPUI 为例，省略媒体路径可打开空窗口。

```sh
cargo build --locked -p player-gpui
cargo run --locked -p player-gpui -- "/路径/视频.mkv"
```

| 窗口框架 | Cargo 包名和可执行文件名 | 窗口与渲染 |
| --- | --- | --- |
| GPUI | `player-gpui` | GPUI 与 gpui_platform |
| iced | `player-iced` | Tiny Skia |
| egui | `player-egui` | eframe 与 OpenGL |
| Slint | `player-slint` | winit 与软件渲染 |
| GTK4 | `player-gtk4` | GTK 控件与 GDK 纹理 |
| CXX-Qt | `player-cxx-qt` | Rust QObject 与 Qt 6 Widgets 的 C++ 桥接 |
| Dioxus | `player-dioxus` | Dioxus Desktop 与 WebKitGTK |
| Tauri | `player-tauri` | Tauri 2 与内嵌 HTML、JS、CSS |
| Makepad | `player-makepad` | Makepad Widgets |
| Floem | `player-floem` | Tiny Skia，避免连续视频帧耗尽 Vger 图集 |
| Xilem | `player-xilem` | Masonry 与 winit |

同一包名可用于 `cargo build -p`、`cargo run -p` 和 `cargo check -p`。单独构建只编译选中目标的依赖。全部构建用 `cargo build --locked --workspace`，产物位于 `target/debug/`。加 `--release` 后产物位于 `target/release/`。首次全量构建涉及多个图形栈，内存有限时可加 `-j 2`。

C++ 版沿用本仓库原有的 Qt、FFmpeg 和 SDL2 依赖。两个构建目录及配置互相独立。

```sh
cmake -S . -B build -DBUILD_TESTING=ON
cmake --build build --target VideoPlayer
```

## Linux 开发环境

在 Ubuntu 22.04 x86_64 上验证。使用 rustup 和仓库的 `rust-toolchain.toml` 选择工具链，依赖版本见 `Cargo.lock`。共享内核需要 GStreamer 1.20 或更高版本。以下为 Debian 系发行版的软件包示例。

```sh
sudo apt install build-essential pkg-config cmake clang libssl-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-tools gstreamer1.0-plugins-base gstreamer1.0-plugins-good \
  gstreamer1.0-plugins-bad gstreamer1.0-pulseaudio gstreamer1.0-x \
  libcairo2-dev libpango1.0-dev fonts-noto-cjk xdg-desktop-portal xdg-desktop-portal-gtk
```

原生图形栈和各框架的额外依赖按目标选择。桌面文件选择器需要可用的 D-Bus 会话和文件门户。

```sh
# X11、Wayland、字体、图形和音频开发包
sudo apt install libx11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev \
  libxrandr-dev libxi-dev libxcursor-dev libgl1-mesa-dev libvulkan1 libasound2-dev
# GTK4
sudo apt install libgtk-4-dev
# CXX-Qt
sudo apt install qt6-base-dev qt6-base-dev-tools
# Dioxus 和 Tauri，包含系统 WebKit 子进程
sudo apt install libgtk-3-dev libwebkit2gtk-4.1-dev libxdo-dev librsvg2-dev
```

Rust 包不直接依赖 FFmpeg。解码器由系统 GStreamer 插件提供，按需安装 `gstreamer1.0-libav` 可增加格式覆盖。用 `gst-inspect-1.0 playbin`、`gst-inspect-1.0 appsink` 检查播放组件。开启硬件解码允许 GStreamer 在下次打开文件时选用可用硬解插件，实际使用的解码器由系统和媒体格式决定。

## 操作和数据

支持传入多个本地路径、文件夹及本地 file URI，也可拖入媒体。文件夹递归扫描，播放列表按路径去重。点击列表条目末尾的省略号可移动或移除条目。批量移除只修改列表，管理菜单可以调整列表宽度。每个前端单独保存列表、断点、历史、主题和音量，Linux 默认位于 `$XDG_CONFIG_HOME/videoplayer-<框架名>/library.json`，未设置时使用 `~/.config`。第二次启动同一前端会将本地路径转交已运行的实例。不同前端可以同时运行。

控制栏上方显示播放进度和两端时间，下方按音量与速度、播放控制、窗口操作分组。点击“打开媒体”可选择文件或文件夹。窗口宽度不足 680 个逻辑像素时隐藏音量滑杆，仍可用静音键、上下方向键和滚轮调节音量。鼠标悬停静音按钮可查看百分比。

清空播放历史需要确认，默认选中“取消”。确认后只清除最近播放记录，保留各列表的续播进度。可在结果面板选择“撤销清空”，关闭面板后临时记录会释放。

| 快捷键 | 操作 |
| --- | --- |
| F10、Ctrl+P | 更多菜单、播放列表 |
| Tab、Shift+Tab | 正向或反向切换控件 |
| 面板内的 ↑、↓、Enter、Esc | 移动焦点、执行选中项、逐级返回 |
| 面板内的 →、←、PageUp、PageDown | 进入子菜单或文件管理、返回上级、翻页 |
| Ctrl+O、Ctrl+H、Ctrl+I | 打开文件、最近播放、媒体信息 |
| 空格、左右方向键、上下方向键、M | 播放或暂停、跳转 15 秒、调音量、静音 |
| F 或 F11、Esc、T | 全屏、关闭面板或退出全屏、置顶 |
| Ctrl+L、L | 切换播放顺序、依次设置 A 点和 B 点或取消循环 |
| 逗号、句号、PageUp、PageDown | 上一帧、下一帧、上一章、下一章 |
| Ctrl+T、左右方括号、Ctrl 加左右方括号 | 显隐字幕、调整字幕延迟、调整声音延迟 |
| Ctrl+Shift+S、? | 保存 PNG、快捷键说明 |

悬停进度条可预览，点击或拖动可跳转。更多菜单提供音轨、章节、外挂字幕、仅音频、画面比例、去隔行和四种主题。自动发现同名和带语言后缀的 SRT、ASS、SSA、VTT 文件，兼容 UTF-8、带 BOM 的 UTF-16 和 GB18030。外挂字幕输入上限为 20 MiB。转码和短字幕补齐只写临时副本。

## 模块和验证

- `rust/ui` 提供共享命令、界面快照、控件分组、布局、快捷键和主题色。按钮复用仓库 `icons/` 中的 SVG，各前端负责创建和更新自己的控件。
- `rust/core` 的 `Player` 接收窗口命令，管理媒体会话和列表。`engine` 使用 GStreamer playbin、appsink 和系统音频输出，`preview` 与反向逐帧读取独立于主播放管道。
- `view` 和 `menu` 用 Cairo、Pango 合成画面、预览和菜单。各前端处理窗口、输入、播放控制栏和帧显示。`rust/web` 供两个 WebKit 前端共享。`rust/x11` 为部分窗口补充 X11 操作。
- Linux 上通过 MPRIS 提供媒体控制，服务名示例为 `org.mpris.MediaPlayer2.VideoPlayer_gpui`。播放视频时向桌面请求阻止息屏。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace
sudo apt install xvfb xauth openbox xdotool imagemagick dbus-x11 libglib2.0-bin
cargo build --locked --workspace
scripts/test-rust-players.sh
# 也可只验证已编译的部分目标
scripts/test-rust-players.sh iced egui
```

核心测试用 GStreamer 生成媒体并使用模拟音频输出。桌面脚本在独立的 Xvfb 和 D-Bus 会话中启动程序，优先使用 Openbox，缺少时自动使用 Compiz。已有 Compiz 的系统可以省略上面安装命令中的 `openbox`。脚本检查画面颜色、暂停、跳转、恢复、单实例切换文件、停止、500×340 窗口下的全屏切换和退出。Dioxus 与 Tauri 另测停止按钮获取焦点后按 Enter 和空格的行为。日志和截图保存在脚本打印的临时目录。

### 重放随机界面和播放列表操作

Rust 测试覆盖菜单分页、窗口缩放、帮助页、历史记录、批量移除和随机播放。C++ 测试覆盖随机播放中的前进、后退、列表增删和模式切换。两版都按实际播放过的文件检查回退目标。

每组默认运行 32 个种子。单独指定 `VP_UI_SEED` 时只跑一个种子，搭配 `VP_UI_CASES` 可从该种子连续运行多组操作。种子控制操作生成，播放器仍会独立洗牌，重放时具体文件名可能不同。

```sh
# Rust 共享内核
VP_UI_SEED=2 cargo test --locked -p player-core fuzz_shuffle_edits
VP_UI_CASES=16384 cargo test --locked -p player-core fuzz_

# C++ 播放导航，使用已配置测试的 build 目录
cmake --build build --target play_order_tests
VP_UI_SEED=0 build/tests/play_order_tests fuzz_shuffle_navigation
VP_UI_CASES=16384 build/tests/play_order_tests fuzz_shuffle_navigation
```

## 与 C++ 版的差异

- C++ 可以向指定播放列表追加文件或文件夹，同时继续播放当前媒体。Rust 的“打开媒体”会加入当前列表并播放首个文件，切换列表会停止当前播放。
- 共享菜单和列表采用画面浮层。列表通过菜单调宽和批量选择，标题栏、控件外观、输入法和无障碍支持随框架而异。Floem 切换全屏和置顶时会重建窗口并保留播放会话。
- 视频帧经过 CPU 转换和合成。HDR 映射到 SDR。高分辨率播放的性能与 C++ OpenGL 路径尚未做对比。时间戳不可用或无法建立局部时间轴时，后退一帧按标称帧率估算。ASS 排版、图形字幕和硬件解码取决于系统插件。
- 主要验证环境是 Linux X11。原生 Wayland 下部分窗口操作受合成器和工具包限制。其他操作系统、真实音频设备、硬件解码及所有输入法组合尚未验证。

## 离线解码与渲染基准

下列命令生成 180 帧无音轨的 1080p VP8 测试视频。需要安装 GStreamer 工具和 VP8 编码插件。

```sh
export VP_BENCH_VIDEO="$(mktemp -d)/movie.webm"
export VP_BENCH_FRAMES=180
gst-launch-1.0 -q videotestsrc num-buffers=180 pattern=ball ! \
    video/x-raw,width=1920,height=1080,framerate=30/1 ! \
    vp8enc threads=4 deadline=1 ! webmmux ! filesink location="$VP_BENCH_VIDEO"
for size in 960x540 1280x800 1920x1080; do
    VP_BENCH_SIZE="$size" cargo test --locked -p player-core engine::decode_and_render -- --ignored --nocapture
done
```

计时从打开会话开始，包含解复用、解码、像素转换、按需缩放与环境光、输出 RGBA。测试关闭视频时钟同步并禁止丢帧，帧数不符会失败。只用无音轨视频，避免时钟同步限制吞吐量。测试不含窗口合成和显示，不能据此推算真实播放帧率。

另行设置 `VP_BENCH_VERIFY=1` 可对所有输出帧的 RGBA 字节按顺序累计校验。使用同一个视频文件、同一 Rust 工具链和插件版本比较。校验会额外耗时，应和计时分开。测试结果和验证范围见[播放性能与不变量](invariants.md)。
