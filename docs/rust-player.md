# VideoPlayer 的 Rust 版（Slint）

Rust 版使用 Slint、winit、FFmpeg、SDL2 和 libass，支持 FemtoVG/OpenGL 与软件渲染。在仓库根目录运行以下命令，省略媒体路径可打开空窗口。

```sh
cargo build --locked
cargo run --locked -- "/路径/视频.mkv"
```

工作区只有一个可执行目标 `player-slint`。运行 `cargo build --release --locked` 生成发布版，默认路径为 `target/release/player-slint`。

C++ 版沿用本仓库原有的 Qt、FFmpeg 和 SDL2 依赖。两套构建互相独立。Linux 上的 Rust 前端首次启动可读取 Qt 配置。

```sh
cmake -S . -B build -DBUILD_TESTING=ON
cmake --build build --target VideoPlayer
```

两套构建的加固选项、产物检查和运行时测试见[播放器构建加固](hardening.md)。

## 播放内核

播放、预览和逐帧定位都直接调用 FFmpeg。主播放与预览分别打开本地文件，使用独立的解码上下文。播放器无需安装 FFmpeg 命令行工具。生成测试样片需要 `ffmpeg`。

- FFmpeg 使用同一容器起点对齐音视频时间戳。视频最多使用六个解码线程。显示端按相邻帧时间戳定位，跳转时替换输出队列，暂停后仍可逐帧前进和后退。
- 音频由 FFmpeg 转为 48 kHz 双声道浮点样本，变速时使用 `atempo` 保持音调。SDL2 输出音频。暂停、跳转和切换音轨时同步管理设备缓冲。开始播放或跳转后，若首块音频仍在解码，播放时钟最多等到音轨重置后 100 毫秒，界面继续响应。首块解码完成即可开始计时，即使音轨本身晚于画面开始。无音轨、设备不可用或解码失败时无需等待。
- 字幕由 FFmpeg 解码，libass 排版文本和 ASS 字幕。图形字幕按调色板合成。截图保留未叠加字幕的原始画面。
- 新配置默认使用软件解码。启用硬件解码后，下次打开文件时尝试本机支持的硬件设备。硬件解码失败时自动尝试一次软件解码。按 Ctrl+I 查看实际解码器。设置 `VP_VIDEO_TRACE=1` 可在日志查看编码和解码方式。

## 单独验证 FFmpeg 模块

`cargo test --locked -p player-ffmpeg` 只需要 Rust、C 工具链、libclang 和 FFmpeg 开发库。用 pkg-config 发现系统库，或把 `FFMPEG_DIR` 设为包含 `include` 和 `lib` 的安装目录。测试与运行时动态库需要和头文件匹配。Windows 可使用 MSYS2 UCRT64 环境和 Rust 的 `x86_64-pc-windows-gnu` 宿主工具链。FFmpeg 的构建探测程序也由宿主编译，仅给 MSVC 宿主添加 GNU 目标会混用两套 C 头文件。

在仓库根目录运行 Cargo。`.cargo/config.toml` 只对 Windows x64 GNU 目标的 bindgen 排除 Clang 23 的 AMX 内部类型，避免生成互斥的 `packed` 和 `align` 属性。FFmpeg 的布局检查保持启用。

安装带 libx264 的 FFmpeg 命令行工具后，运行 `bash scripts/test-rust-ffmpeg.sh`。脚本在临时目录生成带 B 帧和双声道 AAC 的 MP4，检查中文路径、音视频往返定位、样点裁剪、帧引用寿命、预览颜色、显示顺序和片尾排空。另一个 H.264 长 GOP 样片在第一秒从黑变白，测试逐帧核对切换边界两侧的时间戳和亮度。日志里的 `hardware` 表示实际解码路径。需要强制验收硬解时运行 `VP_REQUIRE_HARDWARE=1 bash scripts/test-rust-ffmpeg.sh --release`。跨平台工作流 `.github/workflows/rust-ffmpeg.yml` 分别在 Linux、macOS 和 Windows 上执行这项检查。检查范围限于媒体读取模块，完整播放器还需要 Slint、SDL2、libass、Cairo 和 Pango。

## Linux 开发环境

在 Ubuntu 22.04 x86_64 上验证。使用 rustup 和仓库的 `rust-toolchain.toml` 选择工具链，依赖版本见 `Cargo.lock`。以下为 Debian 系发行版的软件包示例。

```sh
sudo apt install build-essential pkg-config clang libclang-dev \
  libavformat-dev libavcodec-dev libavutil-dev libswscale-dev \
  libavfilter-dev libsdl2-dev libass-dev ffmpeg \
  libcairo2-dev libpango1.0-dev fonts-noto-cjk xdg-desktop-portal xdg-desktop-portal-gtk
```

Slint 的窗口和图形依赖如下。桌面文件选择器需要可用的 D-Bus 会话和文件门户。

```sh
# X11、Wayland、字体、图形和音频开发包
sudo apt install libx11-dev libx11-xcb-dev libxcb1-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libxkbcommon-x11-dev libwayland-dev libfontconfig1-dev \
  libxrandr-dev libxi-dev libxcursor-dev libgl1-mesa-dev
```

Rust 通过 `ffmpeg-next` 调用系统的 libavformat、libavcodec、libavutil、libavfilter 和 libswscale。构建时用 libclang 生成与本地头文件匹配的绑定。运行播放器无需调用 FFmpeg 命令行程序。

## 操作和数据

命令行接受多个本地路径、文件夹及本地 file URI，可直接播放指定文件。点击**打开媒体**或按 Ctrl+O 可选择文件或文件夹。选择多个文件时播放第一项。双击文件夹可进入目录，点击“打开当前文件夹”会递归导入并显示播放列表。导入文件夹、拖放媒体和从列表菜单添加时保持当前播放。扫描文件夹时跳过隐藏项，按路径去重。Linux 上还没有 Slint 版的配置文件时，播放器会从同一配置目录的 `gyl30/VideoPlayer.conf` 读取 Qt 列表、断点、历史和常用设置。之后两版单独保存列表、断点、历史、主题和音量，Slint 的配置在 Linux 上默认位于 `$XDG_CONFIG_HOME/videoplayer-slint/library.json`，未设置时使用 `~/.config`。第二次启动 Slint 版会将本地路径转交已运行的实例，等待对方确认接收。单次转发最多 16 MiB，等待处理的路径及其存储开销累计最多 32 MiB。Qt 和 Slint 可以同时运行。

X11 下首次打开时窗口居中，重启时恢复位置、尺寸和最大化状态。在 Linux 上，拖动标题栏可移动窗口，双击可切换最大化和还原。深色、浅色和 XP 主题的右侧依次为最小化、最大化或还原、关闭。macOS 主题的左侧依次为关闭、最小化、最大化或还原。文件名放不下时每 320 毫秒向左滚动一个字符，放得下时居中静止。全屏时隐藏标题栏。

使用自绘标题栏时，普通窗口的左右和底部会保留主题外框。浅色和 macOS 主题的外框宽 1 个逻辑像素，XP 主题宽 4 个逻辑像素，深色主题没有外框。最大化或进入全屏时，外框消失。

播放器默认跟随系统外观。系统进入深色模式时使用“夜间模式”，恢复亮色时回到上一次使用的“普通模式”、Windows XP 或 Mac OS X。没有亮色记录时使用“普通模式”。夜间关闭播放器，白天重新打开也会恢复。

在右键菜单的“界面风格”中手动选择主题后，播放器会保留该选择，直到系统下一次切换明暗。菜单或对话框打开时，系统切换会等到关闭后再应用，避免按钮位置突然变化。Linux 通过桌面门户接收外观通知。

切换到其他窗口时，XP 主题的标题栏、外框和按钮变浅，macOS 主题的红黄绿按钮变灰。返回播放器后恢复原色。深色和浅色主题保持原样。

控制栏上方显示进度和两端时间。下方左侧为静音、音量条和百分比，中间为停止、播放导航和倍速，右侧为打开媒体和播放列表。右键单击画面或底栏可切换全屏、截图或更改主题。普通窗口最小为 680×420 个逻辑像素。

点击或拖动音量条可调到 100%。在音量条上滚动或按上下键，每次增减 5 个百分点，最高 150%。超过 100% 时，警示色从左侧显示放大的部分。静音后再次点击静音按钮可恢复原音量。如果静音后直接按上键，音量会从 0% 调到 5%。重启时最高恢复到 100%。

### Linux 桌面入口

把 `player-slint` 放到桌面会话的 PATH 后，可从仓库模板生成独立的桌面入口。

```sh
app=player-slint
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
mkdir -p "$data/applications"
sed -e "s/^Name=.*/Name=VideoPlayer ($app)/" -e "s/^Exec=.*/Exec=$app %U/" \
    -e "s/^Icon=.*/Icon=$app/" packaging/VideoPlayer.desktop > "$data/applications/$app.desktop"
install -Dm644 icons/app_icon.svg "$data/icons/hicolor/scalable/apps/$app.svg"
```

启动时，播放器在 XDG 应用目录查找同名桌面文件。找到后，MPRIS 的 `DesktopEntry` 返回对应的可执行文件名，未安装时使用 Qt 的标识 `VideoPlayer`。通过 MPRIS 打开本地文件会恢复最小化的窗口。打开文件对话框、菜单或编辑列表时，来自 MPRIS 和第二实例的文件会等操作结束后再打开。

### 管理播放列表

单击底栏的播放列表按钮可显示或隐藏列表。拖动列表左侧的分隔条可将宽度调到 220 至 480 像素。窗口变窄时，列表会临时收窄，尽量给视频留出 320 像素。拉宽窗口后恢复原来的列表宽度。全屏时列表浮在视频上方，随底栏隐藏，移到屏幕底部可重新显示。按 Esc 退出全屏并恢复原先的列表显隐状态。普通窗口按 Esc 保留列表。

侧栏同时显示多个列表。长列表可用滚轮逐行浏览，也可拖动右侧滚动条。滚动保留选区和当前曲目。双击列表名、单击文件夹图标或在列表名上按 Enter 可以折叠和展开，折叠状态会保存。标题栏提供新建和管理两个按钮。重命名时默认选中旧名，可直接输入替换。按 Esc 取消标题栏操作时返回原来的文件和滚动位置。

停止后按播放，默认重播活动列表的当前项。停播后单击其他文件再按播放，会改播所选文件。播放或暂停时，单击文件只改变选区。空格控制正在播放的文件，Enter 播放选中的文件。从工具栏打开列表或单击视频后，方向键控制跳转和音量，PageUp 和 PageDown 切换章节。用 Ctrl+P 打开列表，或在列表中按 Home、End、Tab 后，方向键和翻页键用于浏览列表。

- 双击文件可直接播放。按住 Ctrl 单击可增减选项，按住 Shift 单击或按 Shift 加上下方向键可连续选择。Ctrl+A 选中所有已展开列表中的文件，Delete 只移除当前浏览列表中的选项。右键或 Shift+F10 打开可用操作。选区跨列表时，右键移除只作用于点击的文件。单击列表空白处可取消多选。拖入的媒体追加到活动列表。
- 右键单击列表名称并选择“添加媒体到该播放列表”，可追加文件或文件夹，当前播放不变。直接点击列表名称仅切换浏览的列表。新建、重排和浏览列表时，上一项、下一项、断点和自动连播仍归属正在播放的列表。移除正在播放的文件后，优先使用其他列表中的同一路径。找不到时继续播放到结束，并禁用上下项。
- 点击列表标题栏的**管理播放列表**。左侧选择来源，右侧选择或新建目标。可用 Ctrl 或 Shift 多选文件，再复制、移动或移除。按 Tab 切换按钮，按 Enter 激活，方向键选择下拉选项。点击“保存更改”后生效，取消时放弃本次编辑。多个列表可同名，编辑和播放进度分别按列表保存。
- 点击文件右侧的省略号或选中后按 →，可调整顺序、移除、复制或移动文件。批量操作从“管理播放列表 → 列表设置 → 批量管理文件”进入。复制和移动需要至少两个列表，按源列表顺序追加，自动跳过重复路径。各列表独立记忆进度。移动或移除文件会保留原列表的断点，再次添加到原列表时可继续播放。移动正在播放的文件时，播放跟随到目标列表，保留当前进度和暂停状态。所有操作只修改播放列表，源文件不变。
- Ctrl+H 显示最近播放的文件和已保存的进度。同一文件出现在多个列表时，优先使用上次播放的列表和对应断点。旧记录没有来源列表，或文件已从原列表移除时，依次查找其他列表。
- 点击“清空播放历史”会立即删除历史和其中各文件在所有列表内的续播进度，无法撤销。Ctrl+T 设置的字幕显隐状态会保留到下次启动。

### 快捷键

| 快捷键 | 操作 |
| --- | --- |
| Tab、Shift+Tab | 正向或反向切换控件 |
| 面板内的 ↑、↓、Enter、Esc | 移动焦点、执行选中项、逐级返回 |
| 面板内的 →、←、PageUp、PageDown | 进入子菜单或管理所选文件和列表、返回上级、翻页 |
| Ctrl+O | 打开文件或文件夹 |
| Shift+F10 | 打开当前区域的菜单 |
| Ctrl+H、Ctrl+I | 最近播放、媒体信息 |
| 空格、左右方向键、上下方向键 | 播放或暂停、跳转 15 秒、调音量 |
| 媒体键「播放」「播放/暂停」 | 切换播放和暂停 |
| 媒体键「暂停」「停止」「上一项」「下一项」 | 暂停、停止、切换到上一项或下一项 |
| F 或 F11、Esc、T | 全屏、关闭面板或退出全屏、置顶 |
| Ctrl+L、L | 切换播放顺序、依次设置 A 点和 B 点或取消循环 |
| 逗号、句号、PageUp、PageDown | 上一帧、下一帧、上一章、下一章 |
| Ctrl+T、左右方括号、Ctrl 加左右方括号 | 显隐字幕、调整字幕延迟、调整声音延迟 |
| Ctrl+Shift+S、? | 保存 PNG、快捷键说明 |

播放器窗口收到媒体键时直接执行对应操作。连续按「暂停」会保持暂停，停止后按「暂停」不会打开文件。Linux 桌面也可以接管媒体键，通过 MPRIS 控制播放器。

悬停进度条可查看对应时间、章节和缩略图。快速移动时只等待最新位置的预览，画面尚未就绪时保留时间提示。播放器为当前视频缓存最近生成的 8 张缩略图，每张最大为 208×117 像素。预览解码器空闲 500 毫秒后释放，已生成的缩略图仍可使用。拖动时先预览，松开后跳转。进度条标出章节位置和 A–B 循环区间。进入全屏后默认隐藏底栏。鼠标移到底部操作区时显示，移回画面中央时收起。在底栏上沿外 6 像素内停留时，最多延迟 2 秒收起。鼠标悬停在按钮上、键盘焦点在控件内或正在拖动进度条时，底栏保持可见。

按 Ctrl+Shift+S 将当前帧保存为 PNG。强制选择显示比例后，截图也按该比例输出。默认文件名包含媒体名和时间戳，优先保存到图片目录。播放器在字幕合成前保留原帧，保存时无需重新打开媒体文件。如果插件没有传递原帧，截图会使用当前画面，可能包含字幕。

全屏控制栏出现时，位于画面下半部的字幕会向上移。切换外挂字幕、调整延迟或隐藏字幕时，暂停画面也会刷新。

按 ? 打开快捷键说明，可按功能或按键搜索 19 组操作。拖动边框或四角调整大小，移动和缩放均限制在主窗口内。双击标题栏铺满主窗口，再次双击恢复。按 Ctrl++、Ctrl+- 调整窗口大小，Ctrl+0 恢复默认大小并居中。宽度足够时自动分成两栏。

用滚轮或拖动滚动条浏览，按 Esc 关闭。在 X11 上，焦点位于帮助窗口时按 Alt+F4 也会先关闭帮助，保留播放器当前的播放状态。帮助打开时底栏暂停响应。桌面仍可播放、暂停当前会话，停止、换片和全屏切换会被拦截。右键菜单有足够空间时，悬停可展开子菜单。窄窗口中可单击或按右方向键进入。

右键菜单提供音轨、章节、外挂字幕、仅音频、画面比例、去隔行和四种主题。自动发现同名和带语言后缀的 SRT、ASS、SSA 文件，兼容 UTF-8、带 BOM 的 UTF-16 和 GB18030。外挂字幕输入上限为 20 MiB。转码和短字幕补齐只写临时副本。ASS 和 SSA 通过临时 Matroska 字幕轨传递样式和时间戳，会话结束后删除临时文件。

## 模块和验证

- `rust/ui` 提供共享命令、界面快照、控件分组、布局、快捷键和主题色。按钮复用仓库 `icons/` 中的 SVG，由 Slint 创建和更新控件。
- `rust/ffmpeg` 处理本地媒体解复用、音视频解码、滤镜、字幕、章节、进度条预览和反向逐帧时间轴。设置 `VP_PREVIEW_TRACE=1` 可查看缩略图请求。
- `rust/core` 的 `Player` 管理播放会话和列表。`engine` 管理时钟、有界帧队列、SDL2 设备和字幕合成。`preview` 与反向逐帧读取独立于主播放。
- `rust/ui/src/title.rs` 定义标题栏尺寸、按钮、图标和边缘缩放范围。`rust/ui/src/title/gradient.rs` 定义渐变颜色。`rust/core/src/view/title.rs` 缓存独立于播放进度的标题栏。
- `rust/slint` 负责窗口、输入、播放控制栏和帧显示，使用 Slint 的无障碍接口。`rust/x11` 负责 X11 窗口定位和浮窗操作。
- `view` 和 `menu` 用 Cairo、Pango 合成画面、预览和菜单。
- Linux 上通过 MPRIS 提供媒体控制，服务名为 `org.mpris.MediaPlayer2.VideoPlayer_slint`。播放视频时向桌面请求阻止息屏。
- 桌面控制支持 0.5 到 2 之间的任意倍速。设置为 0 会暂停并保留原倍速。菜单仍提供六个预设，当前为 1.1 倍时，减速切到 1 倍，加速切到 1.25 倍。重启后恢复为 1 倍。

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
cargo test --locked --workspace
sudo apt install xvfb xauth openbox xdotool imagemagick dbus-x11 libglib2.0-bin
cargo build --locked --workspace
scripts/test-rust-players.sh
```

核心测试用 FFmpeg 生成媒体并跳过实体音频设备。桌面脚本在独立的 Xvfb 和 D-Bus 会话中启动程序，优先使用 Openbox，缺少时自动使用 Compiz。已有 Compiz 的系统可以省略上面安装命令中的 `openbox`。脚本检查画面颜色、暂停、跳转、恢复、单实例切换文件、停止、将窗口缩至 500×340 时是否保持最小尺寸 680×420，以及全屏切换和退出。日志和截图保存在脚本打印的临时目录。

### 重放随机界面和播放列表操作

Rust 测试覆盖菜单分页、窗口缩放、帮助页、历史记录、批量移除、跨列表复制与移动和随机播放。列表选择测试混合普通单击、Ctrl 单击、Shift 单击和全选，按独立记录的选区检查 Delete 后的剩余文件顺序和落盘结果。C++ 测试覆盖随机播放中的前进、后退、列表增删和模式切换。两版都按实际播放过的文件检查回退目标。

分隔条测试随机选择窗口宽度、列表宽度、按下位置和拖动距离，检查松开鼠标或移出窗口后保存的宽度，以及放宽窗口后恢复的布局。

每组默认运行 32 个种子。单独指定 `VP_UI_SEED` 时只跑一个种子，搭配 `VP_UI_CASES` 可从该种子连续运行多组操作。种子控制操作生成，播放器仍会独立洗牌，重放时具体文件名可能不同。

```sh
# Rust 播放内核
VP_UI_SEED=2 cargo test --locked -p player-core fuzz_shuffle_edits
VP_UI_SEED=16386 cargo test --locked -p player-core fuzz_playlist_delete_selection
VP_UI_SEED=65536 VP_UI_CASES=1024 cargo test --locked -p player-core fuzz_splitter_drag_and_resize
VP_UI_CASES=16384 cargo test --locked -p player-core fuzz_

# C++ 播放导航，使用已配置测试的 build 目录
cmake --build build --target play_order_tests
VP_UI_SEED=0 build/tests/play_order_tests fuzz_shuffle_navigation
VP_UI_CASES=16384 build/tests/play_order_tests fuzz_shuffle_navigation
```

## 与 C++ 版的对照

[功能矩阵与复测方法](player-parity.md)列出两版界面、播放内核和桌面环境的测试范围。

- 窗口模式下播放列表和视频并排显示，全屏时列表从右侧滑入。菜单浮在画面上方。
- Slint 可以直接缩放 I420 和 NV12 纹理，支持全部画幅模式。没有启用纹理显示时使用共享画布。画布宽高恰好是视频的一半且无需绘制叠层时，可直接缩小解码帧并输出 RGBA。HDR 映射到 SDR。
- 后退一帧优先使用局部时间轴上的上一帧。无法建立时间轴时先尝试跳到当前画面起点前 2 毫秒，缺少画面时间戳时才按标称帧率估算。
- 原生 Wayland 上不支持的置顶请求会回滚并显示提示。X11 下全屏时按 Alt+F4 会返回普通窗口，桌面播放器接口的退出命令会关闭应用。

## 播放刷新

打开媒体时，探测线程提交结果和解码线程交付第一张画面后都会通知 Slint。窗口把下一次刷新提前到 1 毫秒后，随后恢复常规调度。Linux 下在暂停时收到 MPRIS 命令也会提前刷新。恢复播放时，若目标画面已经显示，视频时钟随音频一起启动。若还在等待定位结果，时钟等目标画面到达后再启动。

播放时，Rust 版根据视频帧率、倍速和当前操作调整刷新间隔。全屏直接显示 CUDA 画面时，定时器按播放时钟和下一帧时间戳计算等待时间，限制在 2 至 33 毫秒。窗口播放、软件预览和其他后端沿用原有刷新策略。帧率未知时按 30 fps 估算。实际显示帧率受解码、绘制和桌面合成速度限制。

### Slint 视频纹理

Windows 未设置 `SLINT_BACKEND` 时，播放器优先向 FemtoVG 请求桌面 OpenGL 3.3。Slint 在首次显示窗口时创建上下文，实际版本由驱动决定。若渲染开始前窗口初始化返回错误，播放器保留原始启动参数，用 `winit-software` 子进程重试一次。原进程等待子进程退出。显式设置 `SLINT_BACKEND` 会跳过这套策略。Linux 和 macOS 沿用 Slint 默认选择。

Slint 在 OpenGL 3.3 或 OpenGL ES 3.0 及以上的窗口中，可以直接上传 FFmpeg 输出的 8 位 I420 或 NV12 平面。着色器按视频的色彩矩阵、范围和色度采样位置转换颜色，并在缩小时合并多个采样点。3840×2160 每帧的有效数据从 BGRA 的 33.18 MB 减至 12.44 MB，未计行填充。

Linux 构建时，若 pkg-config 能找到 `ffnvcodec` 和 FFmpeg 开发库，Cargo 会尝试编译 CUDA 与 OpenGL 的互操作模块。也可用 `FFMPEG_DIR` 指定 FFmpeg。运行时动态加载 NVIDIA 驱动，无需安装 CUDA 工具包。其他平台和未编入该模块的构建继续使用主存上传。

开启硬解后，未旋转、未裁剪的逐行 SDR 视频若输出偶数宽高的 CUDA NV12 帧，播放器会把两个平面直接复制到复用的 OpenGL 纹理中。留白也由显卡采样和模糊。此路径仍有显存内复制，解码器会为显示队列预留额外显存。CUDA 直传队列只缓冲一帧，降低跳转时前后两个解码池同时驻留的显存峰值。主存队列缓冲三帧。截图和软件画布按需读取主存副本。若纹理注册或复制失败，当前解码会话会改用主存上传。构建或运行时设置 `VP_DISABLE_CUDA_GL=1` 可关闭互操作，保留硬件解码。

媒体信息、进度预览、全屏音量和提示文字使用独立的透明浮层。暂停时，若视频帧、画幅比例和输出尺寸均未改变，Slint 只更新浮层。菜单、文件浏览和旋转仍使用共享画布。

未旋转的逐行 YUV420P10LE 视频使用有限范围、BT.2020 原色、BT.2020 非恒定亮度矩阵且标有 PQ 或 HLG 时，Slint 通过三张 R16 纹理在着色器中映射到 SDR。其他 HDR 输入、截图和软件画布沿用 CPU 色调映射。全屏 YUV 帧和暂停定位直接请求 winit 重绘，取不到原生窗口时仍由 Slint 调度。

窗口已创建但 OpenGL 版本不足、纹理初始化或绘制失败时，播放器在当前窗口内改用软件合成。设置 `VP_VIDEO_TRACE=1` 可查看实际 OpenGL 版本、渲染器、纹理格式、上传来源和回退原因。硬件解码仍由播放器设置控制。

```sh
cargo build --release --locked -p player-slint
VP_VIDEO_TRACE=1 target/release/player-slint /path/to/video.mp4
SLINT_BACKEND=winit-software target/release/player-slint /path/to/video.mp4
```

下列命令对照暂停、开关媒体信息、悬停预览、改变尺寸、进出全屏和调节音量时的实际画面。需要下节所列的隔离桌面环境、python3-pil、python3-psutil、支持 libx264 的 FFmpeg。`--gles2` 使用 Mesa 将 FemtoVG 的上下文限制在 OpenGL ES 2.0，检查当前窗口能否退回软件合成。后两条命令另需可用的 NVIDIA 解码设备。`--cuda-gl` 还会检查是否实际启用了 CUDA 纹理上传，遇到回退就报错。可加 `--reference 旧版路径` 使用单独的参照程序。

```sh
python3 scripts/check-slint-video.py target/release/player-slint
python3 scripts/check-slint-video.py target/release/player-slint --gles2
python3 scripts/check-slint-video.py target/release/player-slint --hdr smpte2084
python3 scripts/check-slint-video.py target/release/player-slint --hdr arib-std-b67
python3 scripts/check-slint-video.py target/release/player-slint --hardware
python3 scripts/check-slint-video.py target/release/player-slint --cuda-gl
```

跳转时先用相邻帧的时间戳确定显示区间，跳过目标之前的像素下载。向前逐帧或短距离跳转时，优先使用队列中已有的画面。

暂停定位时，若主解码器输出的是高度至少 1080 像素的 H.264 SDR 硬解视频，且像素格式为 NV12，Slint 会同时尝试用软件解码目标画面。辅助解码最多使用三个解码线程，只覆盖目标起两秒内的帧。主解码器追上预览时间戳时接手，已显示的帧不会重放。预览队列满 300 毫秒后，辅助解码器释放资源。暂停定位后，播放器在等待目标帧或显示辅助预览时每 6 毫秒检查一次播放状态，方便立即逐帧或继续播放。主解码器接手或本次定位超过 500 毫秒后，结束快速检查。暂停跳转前的 CUDA 画面由预览线程额外持有至交接或超时，减少界面线程同步销毁旧解码池的等待。此路径会增加定位时的 CPU 和内存用量。

## 实际窗口的播放基准

在 Linux 仓库根目录运行。需要 Xvfb、Compiz、xdotool、python3-dbus、python3-xlib 和 支持 libvpx 的 FFmpeg。基准脚本使用隔离的 X11 桌面和 D-Bus 会话。以下命令测量 Slint 发布版。

```sh
cargo build --release --locked -p player-slint
python3 scripts/benchmark-playback.py --fps 60 target/release/player-slint
python3 scripts/benchmark-playback.py --fps 24 target/release/player-slint
```

比较两版时，把旧版本的可执行文件放在单独目录中，保留文件名 `player-slint`。将两个路径按旧版、新版的顺序传给脚本。每版先预热一次，默认交替测量五轮，每轮输出一行 JSON。脚本在标准错误流打印样片和窗口日志所在的临时目录。

- 样片默认为无音轨的 1080p VP8，加 `--height 540` 可改用 960×540 样片。黑白竖条记录帧号。脚本在 1080×680 窗口中采样三秒。`visible_fps` 是每秒观察到的帧号变化次数。`advanced` 是这段时间内源视频推进的帧数。脚本检查推进速度和采样频率，采样间隔内的短暂画面仍可能漏计。
- `cpu_pct` 统计播放进程的 CPU 时间，单核满载记为 100%。`paused_pct` 测量暂停后两秒内的占用。`rss_mib` 读取播放结束前的进程常驻内存。这些数据不包括桌面合成器。
- `startup_ms` 从启动进程计到检测出样片标记，包含窗口创建和调整尺寸。`seek_ms` 从暂停时发出 MPRIS 跳转计到画面显示第七秒的目标帧。脚本也会核对播放位置。

万条列表的保存开销可单独测量。测试覆盖临时文件写入、刷新缓冲区和替换原文件，计时后回读全部路径、选中项和进度。

```sh
cargo test --locked -p player-core library::tests::save_large_playlist -- --ignored --exact --nocapture
```

### 对比两个播放器

[查看历史性能测试与优化记录](frontend-benchmark.md)。

除上面的依赖外，还需要 `python3-psutil`、支持 libx264 的 FFmpeg。在仓库根目录运行，默认使用 `build/VideoPlayer` 和 `target/release/player-slint`。可用 `--cpp`、`--bin-dir` 改路径，用 `--players cpp` 或 `--players slint` 单独测试。

```sh
cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build --target VideoPlayer
cargo build --release --workspace --locked
for height in 1080 2160; do
    python3 -B scripts/benchmark-frontends.py --height "$height" > "sw-$height.jsonl"
    python3 -B scripts/benchmark-frontends.py --height "$height" --hardware > "hw-$height.jsonl"
done
```

使用 `--slint-baseline` 对照两个 Slint 版本。以下命令需要 NVIDIA 显卡、Cage、Xwayland、`glxinfo` 和 `nvidia-smi`。每个版本先预热一次，然后逐轮交换运行顺序。硬解对照中，主播放回退到软解会导致测试失败。`cuda_texture` 记录是否成功使用过 CUDA 纹理上传，`cuda_fallback` 记录是否因注册或复制失败而改用主存上传。

```sh
python3 -B scripts/benchmark-frontends.py --players slint --slint-baseline /path/to/old/player-slint \
    --height 2160 --nvidia --hardware --matched-drag --follow-up --rounds 5
```

加上 `--reuse-cache` 可在本次隔离会话内创建并共用 `XDG_CACHE_HOME` 目录，让图形驱动有机会复用预热时写入的着色器缓存。脚本记录 `reuse_cache`，实际是否命中取决于驱动。默认沿用历史测试环境，不预建此目录。比较首帧时，两版应使用同一脚本和相同的缓存设置。

`--matched-drag` 检查暂停定位到第 420 帧、拖动到第 300 帧。`--follow-up` 随后核对第 301 帧和续播一秒内的帧号。其中 `resume_ms` 从逐帧后的播放命令计时，直到窗口帧号推进。随后再暂停 320 至 400 毫秒，各轮错开 20 毫秒，按同一标准记录 `paused_resume_ms`。两次续播均通过 MPRIS 发起。

暂停拖动时，符合条件的 H.264 硬解视频会在同一秒区间内停留 35 毫秒后预读。往回拖时从当前区间的起点解码，往后拖时取最近的整秒。松手后只复用落点之前不到一秒的预读或恰好命中的预读，按实际时间戳和帧时长选帧。反向越过预读位置或预读超时后重新定位。取消拖动会释放待交接的解码任务。

H.264 辅助预览会跳过比目标早 250 毫秒以上的非参考帧。没有显示时间戳的包照常解码。如果目标帧的起点早于完整解码区间，播放器重新从关键帧完整解码，避免变帧率视频中的长帧被误判。主解码器、普通播放和音频不使用这项优化。

`prepared_seeks` 统计松手时接收预读任务的次数。`software_previews` 和 `hardware_handoffs` 分别统计实际用到的辅助软解和主硬解接手次数。再次跳转可以中止前一次预览。`paused_rss_mib` 在首次跳转后暂停约 1.3 秒采样，`drag_rss_mib` 在拖动目标出现后采样。

Linux 上可以用 `--player-cpus` 和 `taskset` 只限制播放器及其子线程，脚本会核对实际 CPU 亲和性。先用 `lscpu -e=CPU,CORE,MAXMHZ` 确认本机可用的逻辑 CPU 编号。下面示例使用四个能效核。保存旧版可执行文件后，在仓库根目录运行。

```sh
python3 -B scripts/benchmark-frontends.py --players slint --bin-dir target/release \
    --slint-baseline /path/to/old/player-slint --player-cpus 16 17 18 19 \
    --hardware --nvidia --reuse-cache --seek-only --matched-drag --follow-up \
    --key-seconds 6 --b-frames --detail --audio --rounds 5
```

`--seek-only` 在窗口读到第 30 帧或之后的画面时开始定位流程，仍核对暂停位置、目标画面、逐帧和续播。结果中没有连续播放的 `window`、`full` 或 `full_seconds`。去掉该选项可测试完整播放流程。两种结果分开统计，窗口帧号回退仍判为失败。

单独检查 Slint 音画同步还需 PulseAudio 和 Python 的 dbus、Xlib 绑定。

```sh
for ms in 0 200 -200; do
    VP_RUST_PLAYER=target/release/player-slint VP_COMPARE_SLINT=1 VP_COMPARE_DELAY_MS="$ms" python3 -B scripts/compare-players.py
done
```

默认使用一段 10 秒、60 fps 的无声 H.264 样片。帧号条带上下是移动的灰阶色块。每个前端使用独立配置，先预热一轮，再按固定种子打乱顺序测五轮。每行记录一次启动，`trial=0` 只用于预热。遇到失败会保留已测字段、阶段和错误，继续测其他前端，最后返回非零。比较时按分辨率、前端和实际解码器分组，报告成功数、失败数、中位数和范围。停帧单独统计，保留零帧率。

- `hardware` 是偏好，`decoder` 是日志中实际出帧的解码器。Rust 在打开拖动预览前取样，避免混入预览的软解记录。C++ 在退出后读取刷盘的日志。
- `window` 和 `full` 分别在 1080×680 和 1200×800 窗口采样约 1.3 秒。`fps` 按观察到的帧号变化计数，`advanced` 是源帧推进量，`max_gap_ms` 是采样内连续未换帧的最长时间。全屏指虚拟桌面全屏，4K 是输入分辨率。用 `--full-sample` 将全屏采样时间设为 1 至 5 秒，保留交互测试。`full_seconds` 记录计划采样时长。此选项与 `--soak` 互斥。
- `cpu_pct` 和 `rss_mib` 包括播放器的子进程。RSS 求和可能重复计算共享页。单核满载按 100% 计，`paused_pct` 和 `idle_pct` 分别在暂停跳转和停止播放 300 毫秒后测一秒。桌面合成器不计入。
- `startup_ms` 和 `seek_ms` 以观察到样片和第七秒的画面为准。找到窗口后，脚本每次未读到有效帧号就等待 3 毫秒再采样。旧版脚本在首帧采样时等待 30 毫秒。进度条在一秒内连续移动 60 次，从第七秒拖到第三秒。`drag_ms` 记录松手至 MPRIS 位置进入 100 毫秒容差的时间，`drag_frame_ms` 记录松手至画面进入一帧容差的时间，`drag_cpu_ms` 统计按下到两者都满足的进程树 CPU 毫秒数。

### 长播、快速拖动与显示环境检查

在 Linux 上设置 `PLAYER=target/release/player-slint`。下列命令沿用窗口基准的依赖，显存采样还需要 NVIDIA 驱动的 NVML。把 `A` 和 `B` 指向两段持续运动的视频，`LONG` 至少能播放 610 秒。

```bash
python3 -B scripts/stress-media.py --slint "$PLAYER" --hardware --nvidia --switches 100 "$A" "$B"
python3 -B scripts/stress-media.py --slint "$PLAYER" --hardware --nvidia --seconds 600 "$LONG"
python3 -B scripts/stress-hardware-seek.py "$PLAYER" --slint --clips bframes --audio \
    --drags 20 --seeks 100 --settle-ms 1600
```

- `stress-media.py` 在切片后核对文件地址、播放状态、位置和画面变化。长播时约每十秒检查进度和画面，可用 `--rate 1.5` 指定倍速。每次输出进程 RSS、线程数和文件描述符数。`--nvidia` 同时记录该进程显存。比较同一文件在预热后的读数，分开看不同编码和分辨率。
- `stress-hardware-seek.py` 生成 4K60 帧号样片。在 200 ms 内移动鼠标 60 次，从第七秒拖到第五秒。随机定位每十次连发五个目标，每两次单步一次，每二十次续播一次。Slint 续播检查覆盖至少一秒的媒体时间。`--slint` 要求主播放使用 CUDA 直传，辅助预览允许软解。`--free-mib 1030` 会临时占用多余显存，适合在独占测试机上复现显存压力。
- `--max-drag-regression-pct 20` 可加到前面的 `benchmark-frontends.py` 同目标对照命令。需要基线、`--matched-drag` 和至少五对正式样本。任一轮失败，脚本返回非零。全部通过后，松手到出画或拖动 CPU 时间的中位数超过基线 20% 也返回非零。预热不计入中位数。20% 是命令示例，可按测试机的重复测量结果调整。

如果窗口读到帧号倒退，先用独立计数器复查显示环境。脚本用系统 C 编译器、pkg-config、SDL2 和 OpenGL 开发包临时构建计数器，不加载播放器或 FFmpeg。

```sh
python3 -B scripts/check-frame-order.py
python3 -B scripts/check-frame-order.py --nvidia
```

第一条使用 Xvfb，第二条使用隔离的 Xwayland。脚本依次读取窗口和根窗口，记录各自的回退序列。两个读数不要求同步。任一处倒退、标记无效或采样不足均返回非零。单次通过不能排除间歇性回退。

### 复测不同编码、输出尺寸和连续播放

下列命令在隔离桌面上各运行一次，用于核对播放和定位。去掉 `--rounds 0` 可多测五轮。需要安装对应的 FFmpeg 编码器。HEVC 使用 libx265，AV1 使用 libaom。测试 HEVC PQ 时还要用 ffprobe 核对 10 位、BT.2020 和 SMPTE 2084 标记。

```sh
benchmark_slint_scenario() {
    python3 -B scripts/benchmark-frontends.py --players slint --nvidia --reuse-cache --rounds 0 "$@"
}
benchmark_slint_scenario --output-4k --height 2160 --hardware --b-frames --audio --matched-drag --follow-up --full-sample 5
benchmark_slint_scenario --detail --key-seconds 6 --hardware --b-frames --audio --matched-drag --follow-up
benchmark_slint_scenario --codec hevc --matched-drag --follow-up --audio
benchmark_slint_scenario --codec av1 --matched-drag --follow-up --audio
benchmark_slint_scenario --codec hevc-pq --matched-drag --follow-up
benchmark_slint_scenario --height 2160 --hardware --soak 120
```

- `--height` 选择输入高度。`--output-4k` 要求虚拟桌面和全屏窗口均为 3840×2160。NVIDIA 模式使用 Sway 和 swaymsg，其他模式使用 Xvfb。该测试无法测量物理面板刷新或 HDR 输出。
- `--detail` 在画面上部加入动态噪声，保留中间的帧号。脚本用封装音轨前的文件大小和时长估算 `video_mbps`。`--key-seconds` 覆盖默认的关键帧间隔。
- `--audio` 加入 PCM 音轨。Slint 的 `audio_starts_ms` 记录各次定位后首个成功送入 SDL 的音频块时间戳。脚本使用 SDL 虚拟设备。要核对实际音画偏差，请运行上面的 PulseAudio 对照。
- `--soak` 连续采样全屏画面，不执行交互。`soak_rss_mib` 从第一秒起每五秒记录一次播放器主进程的常驻内存，每项为经过秒数与 MiB 数。

### 显示媒体信息时的播放性能

加 `--media-info` 可在窗口和全屏采样时打开媒体信息，退出全屏后关闭，再测跳转与拖动。脚本通过 Ctrl+I 切换面板。样片上方的灰阶只沿水平方向变化，脚本检测该区域内文字产生的垂直明暗变化，确认面板确实出现并消失。

```sh
python3 scripts/benchmark-frontends.py --players cpp slint --height 2160 --hardware --nvidia --media-info --matched-drag
```

### 对照拖动到同一帧

`--matched-drag` 把样片的关键帧间隔改为两秒，将进度条从第七秒拖到第五秒。第五秒恰好位于进度条正中，两个播放器都能选中。脚本要求 MPRIS 位置误差小于 1 毫秒，画面必须是从零起算的第 300 帧。第七秒和第五秒距各自上一个关键帧都是 60 帧。

```sh
python3 scripts/benchmark-frontends.py --players cpp slint --height 2160 --matched-drag
```

原测试仍拖到第三秒。在 904 像素宽的进度条上，Slint 实际选中 2.997787 秒，C++ 选中 3 秒，两者落在关键帧的两侧。比较前端拖动延迟时请使用同一模式，检查 `drag_position_us` 和 `drag_frame`。

### NVIDIA 图形渲染

加 `--nvidia` 可在隔离的 Cage 和 Xwayland 会话中使用显卡。另需 Cage、Xwayland、xauth、mcookie、glxinfo 和 nvidia-smi。脚本先检查 GLX 的渲染设备，再检查播放器进程是否持有 NVIDIA 图形上下文。仅有视频解码上下文时，脚本会在 `graphics` 阶段报告失败。

```sh
python3 scripts/benchmark-frontends.py --nvidia --height 2160 --players cpp slint
python3 scripts/benchmark-frontends.py --nvidia --hardware --height 2160 --players cpp slint
```

`--hardware` 单独控制解码偏好。`nvidia.memory` 是窗口阶段结束时驱动报告的进程显存，可能包含解码缓冲。`full_size` 是实际虚拟全屏尺寸。无显示器的 Cage 在本机提供 1280×720 输出，无法由此判断物理 4K 屏幕的呈现性能。

两种脚本模式都报告 `p95_ms` 和 `p99_ms`，按相邻两次观测到换帧的时间差计算。采样开始和结束处不完整的间隔仅用于 `max_gap_ms`。`skipped` 统计源帧号推进时未在窗口采样中看到的中间帧，包含采样遗漏。约 1.3 秒的单轮采样通常不足 100 个间隔，P99 经常等于该轮最长的完整间隔。

## 离线解码与渲染基准

下列命令生成 180 帧无音轨的 1080p VP8 测试视频。需要支持 libvpx 的 FFmpeg。

```sh
export VP_BENCH_VIDEO="$(mktemp -d)/movie.webm"
export VP_BENCH_FRAMES=180
ffmpeg -v error -f lavfi -i testsrc2=s=1920x1080:r=30:d=6 \
    -c:v libvpx -threads 4 -deadline realtime "$VP_BENCH_VIDEO"
for size in 960x540 1280x800 1920x1080; do
    VP_BENCH_SIZE="$size" cargo test --locked -p player-core engine::decode_and_render -- --ignored --nocapture
done
```

计时从打开会话开始，包含解复用、解码、像素转换、按需缩放与环境光、输出 RGBA。测试关闭视频时钟同步并禁止丢帧，帧数不符会失败。只用无音轨视频，避免时钟同步限制吞吐量。测试不含窗口合成和显示，不能据此推算真实播放帧率。

测试输出包含实际解码器和视频输出格式。设置 `VP_BENCH_HARDWARE=1` 可测硬解，回退到软解时测试失败。请使用本机硬件支持的样片。设置 `VP_BENCH_AUDIO_ONLY=1` 可单测仅音频模式下视频分支的开销。此模式保留全部视频样本用于计数，跳过画面绘制，不能同时校验 RGBA。

另行设置 `VP_BENCH_VERIFY=1` 可对所有输出帧的 RGBA 字节按顺序累计校验。使用同一个视频文件、同一 Rust 工具链和 FFmpeg 版本比较。校验会额外耗时，应和计时分开。测试结果和验证范围见[播放性能与不变量](invariants.md)。
