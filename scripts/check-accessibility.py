#!/usr/bin/env python3
import os
import runpy
import shutil
import subprocess as sp
import sys
import tempfile
from pathlib import Path
from time import sleep

ui = runpy.run_path(str(Path(__file__).with_name("check-player-ui.py")))
check, child, wait = (ui[k] for k in ("check", "child", "wait"))


def exercise(folder, name):
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi, GLib

    def walk(node):
        yield node
        for index in range(node.get_child_count()):
            item = node.get_child_at_index(index)
            if item:
                yield from walk(item)

    def controls():
        check(process.poll() is None, f"{name} 提前退出")
        try:
            desktop = Atspi.get_desktop(0)
            desktop.clear_cache()
            items = {(n.get_role(), n.get_name()): n for n in walk(desktop)}
            if all((Atspi.Role.PUSH_BUTTON, text) in items for text in ("最小化", "最大化", "关闭", "播放/暂停")):
                return items
        except GLib.Error:
            return None

    launcher = shutil.which("at-spi-bus-launcher") or "/usr/libexec/at-spi-bus-launcher"
    exe = Path(os.getenv("CARGO_TARGET_DIR", "target")) / "debug" / f"player-{name}"
    with child(folder / "bus.log", launcher, "--launch-immediately", "--a11y=1", "--screen-reader=1"):
        sleep(.5)
        Atspi.init()
        with child(folder / "player.log", exe) as process:
            sleep(1)
            items = wait(controls)
            if name in {"iced", "floem", "makepad"}:
                volume = items[(Atspi.Role.SLIDER, "音量")]
                check(volume.set_current_value(137), "无法设置音量")
                wait(volume.get_current_value, lambda value: value == 137)
                check(items[(Atspi.Role.PUSH_BUTTON, "播放菜单")].do_action(0), "无法打开菜单")
                key = (Atspi.Role.MENU_ITEM, "快捷键说明   ?")
                menu = wait(controls, lambda nodes: nodes and key in nodes)
                check(menu[key].do_action(0), "无法激活帮助菜单项")
                dismiss = (Atspi.Role.PUSH_BUTTON, "关闭快捷键说明")
                help_nodes = wait(controls, lambda nodes: nodes and dismiss in nodes
                                  and any("Ctrl+O" in label for _, label in nodes if label))
                check(help_nodes[dismiss].do_action(0), "无法关闭帮助框")
                items = wait(controls, lambda nodes: nodes and dismiss not in nodes
                             and (Atspi.Role.PUSH_BUTTON, "播放菜单") in nodes)
            close = items[(Atspi.Role.PUSH_BUTTON, "关闭")]
            check(close.do_action(0), "无法触发关闭")
            check(process.wait(timeout=5) == 0, "关闭后退出异常")
            print(name, "AT-SPI 通过", flush=True)


def run(names):
    check(set(names) <= set(ui["frontends"]), "前端名无效")
    folder = Path(tempfile.mkdtemp(prefix="vp-access-"))
    print(f"读屏检查记录保存在 {folder}", flush=True)
    config = folder / "bus.conf"
    config.write_text("\n".join(line for line in Path("/usr/share/dbus-1/session.conf").read_text().splitlines()
                                if "<standard_session_servicedirs" not in line))
    env = dict(os.environ, GTK_A11Y="atspi", GDK_BACKEND="x11", GSK_RENDERER="cairo",
               QT_LINUX_ACCESSIBILITY_ALWAYS_ON="1", QT_QPA_PLATFORM="xcb",
               GSETTINGS_BACKEND="memory", LIBGL_ALWAYS_SOFTWARE="1", LP_NUM_THREADS="2",
               WEBKIT_DISABLE_DMABUF_RENDERER="1")
    for key in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "AT_SPI_BUS_ADDRESS", "NO_AT_BRIDGE"):
        env.pop(key, None)
    for name in names:
        base = folder / name
        base.mkdir()
        for key in ("XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"):
            (base / key).mkdir(mode=0o700)
            env[key] = str(base / key)
        sp.run(["xvfb-run", "-a", "dbus-run-session", f"--config-file={config}", "--", sys.executable,
                __file__, "--isolated", base, name], check=True, timeout=30,
               env=dict(env, VK_ICD_FILENAMES="/dev/null") if name == "gpui" else env)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--isolated"]:
        exercise(Path(sys.argv[2]), sys.argv[3])
    else:
        run(sys.argv[1:] or ui["frontends"])
