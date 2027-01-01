# 播放器构建加固

[OpenSSF 编译器选项指南](https://best.openssf.org/Compiler-Hardening-Guides/Compiler-Options-Hardening-Guide-for-C-and-C%2B%2B.html)是选项依据。构建系统只控制本仓库编译的代码。系统提供的 FFmpeg、SDL2、Qt、libass 等库沿用各自发行包的保护。

## C++ 和原生 C

[Hardening.cmake](../cmake/Hardening.cmake) 将编译和链接选项集中在 `player_hardening` 目标。播放器与测试共享该目标，配置时分别探测编译器和链接器。更换工具链或标准库时使用新的构建目录，避免沿用旧探测结果。

- 使用 reduce-relocations 构建的 Qt 要求 ELF 对象使用 PIC。编译用 `-fPIC`，链接用 `-pie`，最后检查可执行文件。
- Release、RelWithDebInfo、MinSizeRel 启用生产选项。在本机 glibc 环境中，GCC 16 支持三级 FORTIFY，GCC 11 使用二级。无优化的 Debug 不强制开启 FORTIFY。
- libstdc++ 启用断言。Clang 配合提供 [Fast 模式](https://libcxx.llvm.org/Hardening.html)的 libc++ 时启用相应检查。x86-64 与 AArch64 分别探测控制流保护和分支保护。寄存器清零跳过受代码生成问题影响的 Clang 15。
- [Cargo 构建脚本](../rust/ffmpeg/build.rs) 在 Linux 为可选的 CUDA 互操作 C 文件探测编译选项，寄存器清零只在 GCC 上探测。缺少开发包时仍支持主存上传。编译失败会输出警告，装有开发包的 Linux CI 还会检查上传函数是否进入 Slint 可执行文件。

## 验证发布产物

在目标系统运行 [check-hardening.sh](../scripts/ci/check-hardening.sh)。Linux 使用 readelf 检查 PIE、不可执行栈、RELRO 和立即绑定。macOS 使用 otool 检查 PIE 和栈执行标记。Windows 使用 MSYS2 的 objdump 检查 ASLR、DEP 和 x86-64 高熵地址随机化。Rust 在本机使用默认链接策略即通过 ELF 检查。

```sh
cmake -S . -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build --target VideoPlayer
bash scripts/ci/check-hardening.sh build/VideoPlayer
cargo build --release --locked -p player-slint
bash scripts/ci/check-hardening.sh target/release/player-slint
```

这些文件头检查不验证每个函数是否插入了保护指令。可通过 CMake 的 `compile_commands.json` 和 Cargo 的 `CC_ENABLE_DEBUG_OUTPUT=1 cargo build -vv` 查看实际编译参数。检查 CUDA 模块时用未剥离符号的二进制。

## 运行时检查

[构建工作流](../.github/workflows/build-package.yml) 在 Linux 用独立 Debug 目录运行 ASan 和 UBSan 的播放测试，以及 TSan 的队列测试。队列测试人为阻塞条件变量等待，在 TSan 下需要把真实等待转交给运行时的拦截器，才能记录等待期间互斥锁的释放和重新获取。

Ubuntu 24.04 上的 Qt 离屏插件无法为窗口布局用例创建 OpenGL 上下文。[运行脚本](../scripts/ci/check-playback-sanitizers.sh) 将窗口布局和交互用例放在 Xvfb 下运行，保留 ASan 与 UBSan。仅这两个用例关闭退出时的泄漏检查，其他播放用例继续在离屏模式下运行并检查泄漏。Linux 下可单独检查 Release 的窗口交互。

```sh
cmake --build build --target player_tests
QT_QPA_PLATFORM=xcb SDL_AUDIODRIVER=dummy DBUS_SESSION_BUS_ADDRESS=disabled: \
  xvfb-run -a build/tests/player_tests window_interaction
```

2027-01-01 在 Ubuntu 22.04、Qt 6.2.4 上，Release 的窗口检查通过。ASan 构建的窗口断言通过，但 LeakSanitizer 在退出时报告两笔各 56 字节的间接泄漏。只显示一个 QOpenGLWidget 并读取其帧缓冲的独立程序也有相同报告，llvmpipe 和 softpipe 均可复现。独立程序退出时，两个分配点都显示为未知模块。对照该程序运行期间的模块映射，两处地址均落在 Mesa 的 `swrast_dri.so` 中。未添加全局泄漏抑制规则。

[4K60 对照和快速启动复测](frontend-benchmark.md#openssf-编译加固前后--2027-01-01)记录了加固前后的画面、CPU 和等待时间。
