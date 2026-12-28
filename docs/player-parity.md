# C++ 与 Rust 播放器功能对照

C++ 使用 Qt、FFmpeg 和 SDL2。11 个 Rust 前端共用同一套 GStreamer 播放内核和列表逻辑。两版的配置、历史与构建产物相互独立。构建命令及依赖见 [Rust 播放器](rust-player.md)。

## 已验证的行为

| 场景 | 验证范围 | 如何复测 |
| --- | --- | --- |
| 播放、暂停、跳转、停止、切换文件、全屏、单实例 | Linux X11 的 11 个前端，检查窗口像素和 MPRIS 状态 | `scripts/test-rust-players.sh` |
| 窗口恢复 | X11 下对照 Qt 和 11 个前端，检查首次居中、移动缩放后重启、最大化重启并还原 | `python3 scripts/check-window-chrome.py --restore` |
| 窗口与控制栏 | Qt 和 11 个 Rust 前端，检查文件名、指针预览、A–B 标记、全屏控制栏悬停和移开、拖动中及释放后的播放位置 | `python3 scripts/check-player-ui.py` |
| 倍速和历史菜单 | Qt 和 11 个 Rust 前端，单击第 5 档后回读 1.5 倍速，悬停历史路径时核对清空操作仍可见 | `python3 scripts/check-player-ui.py --menus` |
| 快捷键说明和子菜单 | 在 1000×650 主窗口上向右拖动 500 像素。Qt 和 Rust 的帮助框都应停在主窗口右侧，拖动右下角也不能越界。检查关闭后保持暂停、滚动、底栏拦截、列表循环和菜单末行 | `python3 scripts/check-qt-panels.py` |
| Floem 原生 Wayland 光标 | 在 Cage 下检查静止隐藏、移动恢复、再次隐藏和退出全屏恢复的协议请求 | `bash scripts/check-floem-wayland-cursor.sh` |
| 移动和关闭帮助窗口 | 将帮助窗口向右拖动 120 像素，检查左右边界，按 Alt+F4 后确认播放器仍保持暂停 | `python3 scripts/check-player-ui.py --help-window` |
| 长列表滚动 | 在 40 个文件的列表内滚动三行、拖到末尾，检查滚动前后的曲目和暂停状态，再双击末项并回读播放路径 | `python3 scripts/check-player-ui.py --tree-scroll` |
| 列表操作 | Qt 和 11 个 Rust 前端在同一坐标双击列表名折叠、展开，单击第二项保持暂停，停止重播仍为第一项，再双击第二项并核对播放路径 | `python3 scripts/check-player-ui.py --playlist` |
| 纯音频 | Qt 和 11 个 Rust 前端播放静音 Opus 样片，检查音乐图标、标题和提示的垂直位置及水平居中 | `python3 scripts/check-player-ui.py --audio` |
| Qt 全屏切换 | 原窗口切换全屏，检查视频控件所属窗口和 OpenGL 上下文不变，退出后恢复普通或最大化状态 | `xvfb-run -a env QT_QPA_PLATFORM=xcb SDL_AUDIODRIVER=dummy build/tests/player_tests window_interaction`、`fullscreen_keeps_window_and_layout` |
| 全屏关闭 | X11 下检查 Qt 和 11 个 Rust 前端通过 Alt+F4 返回 1000×650 可见窗口，保持暂停在第 12 秒，用 F 再次进入全屏后通过 MPRIS 退出 | `python3 scripts/check-player-ui.py --close-fullscreen` |
| 桌面打开文件 | 检查桌面文件标识、打开本地文件时从最小化恢复、同一文件的曲目标识，以及帮助窗口关闭后处理 MPRIS 和第二实例的打开请求 | `python3 scripts/check-player-ui.py --launch` |
| MPRIS 桌面控制 | Qt 和 11 个 Rust 前端，核对倍速、音量、循环与随机、跳转、全屏和暂停的回读值与变更通知 | `python3 scripts/check-player-ui.py --mpris` |
| 音量 | 在同一窗口位置点击和拖动音量条，检查单次及连续滚动、静音后递增和增益上限 | `python3 scripts/check-player-ui.py --volume` |
| 文件拖放 | 通过 Xdnd 追加两个含中文和空格的文件，检查暂停状态和后续播放顺序 | `python3 scripts/check-player-ui.py --drop` |
| 键盘和媒体键 | X11 下先检查组合键不会意外跳转，再向前台窗口发送媒体键，通过 MPRIS 核对 Qt 和 11 个 Rust 前端的播放状态、切换前后的文件路径和失焦行为 | `python3 scripts/check-player-ui.py --media-keys` |
| 窗口标题栏 | X11 下检查 Qt 和 11 个 Rust 前端的应用图标、拖窗、边缘缩放、双击、最大化、还原、最小化和关闭 | `python3 scripts/check-window-chrome.py` |
| 窗口焦点 | X11 下在播放器和另一个窗口之间切换，比较四种主题激活、失焦、恢复时的背景、边框和三个按钮 | `python3 scripts/check-title-focus.py` |
| 跟随系统外观 | 在独立会话总线模拟深色、亮色、重复通知及恢复默认，检查 Qt 和 11 个 Rust 前端的窗口颜色与重启恢复 | `python3 scripts/check-system-theme.py` |
| 四种主题 | X11 下对照 Qt 和 11 个 Rust 前端，检查长标题滚动、切换短标题后停止滚动、空标题外观、最大化、还原和关闭 | `python3 scripts/check-title-themes.py` |
| Linux 读屏接口 | 通过 AT-SPI 读取 11 个前端的标题按钮和播放按钮并关闭窗口。另对 iced、Floem、Makepad 设置音量并读回，激活菜单行并读取、关闭帮助表 | `python3 scripts/check-accessibility.py` |
| 交互 | 在 Qt 与 Rust 上按相同坐标点击底栏按钮，使用相同按键和桌面命令检查菜单外点击、滚轮、帮助框、倍速首项和片尾跳转 | `python3 scripts/check-player-ui.py --interaction` |
| 原生 Wayland | 除 Makepad 外的 10 个前端均移除 `DISPLAY`，检查建立窗口、播放、暂停、前后跳转、全屏往返、置顶失败提示和新列表落盘 | `scripts/test-wayland.sh` |
| 实际音量 | C++ 和 GTK4 播放半幅测试音，分别采集静音、5%、80%、100%、125% 和 150% 的输出峰值 | `VP_COMPARE_GAIN=1 python3 scripts/compare-players.py` |
| 声音延迟 | 连按两次 Ctrl+]，对照虚拟声卡和窗口的四次切换。改为 `-200` 时用 Ctrl+[ 检查提前 | `VP_COMPARE_DELAY_MS=200 python3 scripts/compare-players.py` |
| 播放位置和音画切换 | C++ 与 Rust GTK4，使用同一段 VP8/Vorbis 视频、虚拟声卡和真实窗口 | `python3 scripts/compare-players.py` |
| HDR 转 SDR | C++ 与 Rust GTK4，分别检查 PQ 和 HLG 的三个灰阶，每个 RGB 通道与参考值相差至多 3 级 | `VP_COMPARE_HDR=1 python3 scripts/compare-players.py` |
| 字幕 | 共享内核检查 SRT、ASS、SSA 的显示和跳转、旧编码与失败恢复。GTK4 窗口检查内嵌 PGS、VobSub 图形暂停时避开全屏控制栏、退出全屏复位和恢复播放后清除 | `cargo test --locked -p player-core subtitle` 和 `scripts/test-subtitles.sh` |
| 解码器故障 | H.264 硬解出帧后，向总线注入来自该解码器的错误，要求软解出帧，保留暂停、位置及第二音轨 | 见下方双音轨样片 |
| 连播与逐帧 | 共享内核检查章节、A–B 循环、变帧率逐帧、暂停续播、缩略图预览和切轨 | `cargo test --locked -p player-core player::tests` |
| 列表与历史 | 浏览另一列表时保持上下项和断点归属，移动、复制、删除、清空历史和随机回退 | [随机操作重放](rust-player.md#重放随机界面和播放列表操作) |
| 播放列表侧栏 | 检查分隔条两侧的点击、拖动、悬停、缩窗后恢复宽度，以及选中其他文件后暂停和续播当前文件 | `cargo test --locked -p player-core splitter` 和 `cargo test --locked -p player-core playlist_shortcuts` |

先构建 `build/VideoPlayer` 和 Cargo 工作区。桌面脚本自行创建隔离的 Xvfb 和 D-Bus 会话。Wayland 另需 Cage。测试将合成器运行在虚拟 X11 显示上，移除播放器进程的 `DISPLAY`，检查主窗口的 Wayland 协议记录。GTK4 还会打开独立帮助窗口并检查父子关系和拖动请求。桌面脚本均可传入前端名缩小范围。

窗口对照另需 `python3-dbus`、`python3-xlib` 和 `python3-pil`。运行 `python3 scripts/check-player-ui.py gtk4 gpui` 可只对照两个 Rust 前端。脚本在临时目录中保存暂停、媒体信息、菜单、预览、循环、列表、全屏和空窗口的截图。标题栏检查在 1000×650 的空窗口中单独比较顶部 44 行像素。差异像素数只供排查，测试按标题、预览区域、循环标记、控制栏显隐和播放位置判定。

MPRIS 检查另需 Python 3.10 或更新版本和 `python3-gi`。脚本在暂停时设置 1.1 倍速，确认重复设置不会产生额外的属性通知或跳转。播放时设为 1.75 倍速，每隔约 50 毫秒查询一次媒体位置，连续采样 3 秒。用位置随单调时钟变化的拟合斜率估算倍速，允许误差小于 0.15 倍。

运行 `python3 scripts/check-title-themes.py --theme macos gpui` 可单测一个主题和前端。脚本在 1000×650 窗口中截取顶部 44 行（深色、浅色）或 28 行（XP、macOS），要求长标题的四次采样至少有三帧不同，短标题两次采样一致且区别于空标题。空标题与 Qt 的差异像素须少于一半，这项检查用于发现主题错配。脚本会按 Qt 按钮的位置点击最大化、还原和关闭。

运行 `python3 scripts/check-title-focus.py --theme xp makepad` 可单测焦点切换。脚本先确认 X11 的活动窗口，再截取标题栏。XP、macOS 须随焦点变色，深色、浅色须保持不变。每个前端重新激活后须与自己的初始截图逐像素相同。与 Qt 对比时，背景和边框采样列的各通道平均绝对误差上限为 3，按钮区域为 14，通道取值范围为 0 到 255。若首次截图为空白，检查临时目录中的 `active.png` 和启动日志。窗口出现后 650 毫秒内尚未画完时，脚本可能误报。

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

读屏检查另需 `python3-gi`、`gir1.2-atspi-2.0` 和 `at-spi2-core`。脚本为每个前端启动独立的总线与 AT-SPI 服务，不修改桌面读屏设置。可用 `python3 scripts/check-accessibility.py iced floem makepad` 单测共享适配层。

## 渲染与可访问性边界

- 两版的空白引导页和纯音频页随主题切换背景、插图和文字颜色，视频画面仍保留黑边。Rust 从仓库读取四套主题的 SVG 插图。
- 播放视频时按 Ctrl+I 或在右键菜单选择“媒体信息”。四套主题共用半透明深色浮层。视口按物理像素显示，原始分辨率和帧率来自视频流，平均码率按文件大小和时长估算。Qt 的丢帧数只计同步时因迟到而跳过的帧，分母是本次播放已输出和迟到丢弃的帧数之和，跳转清理的帧不计入。两条蓝色指示条显示音视频解码队列的当前占用和容量。Rust 统计 GStreamer 返回的画面和输出端报告的丢帧，预滚和跳转时的计数可能与 Qt 不同。队列数据取决于实际插件。
- 两版的空白页、控制栏的“打开媒体”和 Ctrl+O 共用一个选择窗口。双击文件直接播放，多选后播放第一项。双击文件夹进入目录，“打开当前文件夹”递归导入媒体并显示播放列表，不打断播放。播放列表右键菜单中的“添加媒体到该播放列表”只添加媒体。
- 进入全屏后默认隐藏控制栏，指针移入底栏时显示，拖动时保留至松开。底栏上沿有 6 像素的缓冲区，允许指针短暂移出 2 秒。移动到画面中央时底栏收起。CXX-Qt 的光标显隐仍与底栏绑定。
- 两版底栏左侧显示静音、音量条和百分比，中间为停止、播放导航和倍速，右侧保留打开媒体和播放列表。右键单击画面或控制栏，或按 Shift+F10，可直接选择全屏、截图、播放顺序、音轨、字幕等功能。CXX-Qt 在悬停提示中显示百分比，macOS 主题底栏用两段纯色近似渐变。两版共用基础 SVG，修改图标后运行 `scripts/export-icons.sh` 同步缓存。
- 播放列表按来源展示文件。列表标题栏提供新建和管理入口。长列表按行滚动，支持拖动滚动条。菜单层级、管理面板、文件对话框和文字渲染仍与 Qt 有差异。
- 在 1 倍缩放的 24 位 X11 桌面上，11 个 Rust 前端通过共享的 X11 代码将帮助框关联到主窗口。原生 Wayland 或无法创建独立窗口时在播放器内绘制。两种模式都将移动和缩放限制在主窗口内。
- Rust 版在 X11 下的右键菜单和倍速菜单可覆盖进度条。普通窗口过矮时，菜单可延伸至主窗口以外。原生 Wayland 和外部菜单创建失败时使用画面内菜单。`--panels` 和 `check-qt-panels.py` 在相同位置点击右键，再验证子菜单和末行操作。
- 标题栏和常用图标的栅格缓存由 `scripts/export-icons.sh` 从仓库 SVG 生成。用 `bash scripts/export-icons.sh --check` 校验，需要 Qt 6 的 qmake、Gui 和 Svg 开发文件。Cargo 构建直接读取缓存，源文件变化或尺寸未命中时由 resvg 绘制。直接渲染 SVG 的前端仍使用各自的渲染器。字体回退、字重、菜单圆角及工具栏间距仍有像素差异。
- Floem 另开全屏窗口，退出后复用原窗口。原生 Wayland 下普通窗口可能仍在全屏窗口后方，暂停接收操作。测试会检查全屏窗口销毁后键盘焦点回到原来的 Wayland 表面。Makepad 在没有 XWayland 的环境下只验证启动报错。
- 普通文本、可识别的底部 ASS、SSA 对白和带完整定位信息的 PGS、VobSub 字幕会避让全屏控制栏。PGS 显示组可跨多个数据包，按合成段的时间戳显示。显式定位或移动的对白、缺少定位信息的图形字幕仍可能与控制栏重叠。截图使用随显示帧保留的字幕合成前画面。插件未传递原帧时保存显示帧，可能带字幕。原帧转换失败时显示保存错误。

- 四种主题的按钮位置、长标题滚动和失焦样式已在 X11 下按 Qt 对照。空窗口的标题栏背景渐变一致，文字、图标和按钮边缘仍有像素差异。Wayland 脚本未覆盖焦点切换的像素对照。
- X11 下，Qt 和 11 个 Rust 前端的普通窗口在左右和底部保留主题外框。深色无外框，浅色和 macOS 宽 1 个逻辑像素，XP 宽 4 个逻辑像素。最大化或全屏时取消外框。播放列表分隔条宽 7 个逻辑像素，包含 1 像素左边框。
- 在 1 倍缩放的 X11 下，用纯绿色视频和默认宽度的播放列表复测。窗口为 1000×650 时，视频右边界的横坐标应为 733 减去单侧外框宽度。把分隔条向左拖 135 像素，再缩窄到 680×650，右边界应为 320 加上单侧外框宽度。恢复原窗口后应为 598 减去单侧外框宽度。切换全屏后需重新查找 Floem 窗口，iced 调试版最大化后需等视频重绘再截图。
- X11 下已检查 Floem、Makepad 全屏静止时隐藏光标、移入其他窗口后恢复。Floem 原生 Wayland 通过窗口接口设置光标显隐。测试验证合成器收到的光标请求，未覆盖物理显示器的光标图像。

- 常规等比或拉伸播放时，GTK4 的 GDK 纹理持有紧密排列的 BGRA 映射，egui 转为 RGB 颜色后交给 OpenGL 缩放。环境光使用 32×32 背景。叠层、特殊画幅和其余九个前端仍由 Cairo 合成。硬解帧可能回读到系统内存，HDR 色调映射仍使用 CPU。
- 在 Xvfb、llvmpipe 三线程、GTK4 调试构建、900×800 窗口中，用 1080p 25 fps 的 VP8 灰阶片对比 `c6456a9` 与引入纹理路径的工作区构建。每轮预热约 650 毫秒，采样 3 秒，交替各跑 5 轮。进程 CPU 时间中位数从 1.65 秒降至 1.22 秒，范围分别为 1.59–1.69 秒和 1.21–1.25 秒。4K 样片各轮波动较大，无法确认 CPU 改善。没有据此估计发布版或物理 GPU 性能。
- Wayland 回归脚本使用拉丁字母输入列表名。Slint、Xilem 的输入事件测试覆盖组合文本与提交，尚未逐个验证真实中文输入法、候选框定位与读屏软件的语音输出。AT-SPI 测试只覆盖表中列出的控件。
- 尚未覆盖所有编码、字幕样式、色域、硬件驱动故障、桌面合成器以及 Windows 和 macOS。
