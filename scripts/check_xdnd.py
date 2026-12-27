"""在 check-player-ui.py 的隔离显示中模拟外部文件管理器拖放。"""
from shutil import copyfile
from time import monotonic, sleep

import dbus
from Xlib import X, Xatom
from Xlib.protocol import event


def send_drop(screen, win, data, interrupt=False):
    atom = screen.intern_atom
    proxy = win.get_full_property(atom("XdndProxy"), Xatom.WINDOW)
    target = screen.create_resource_object("window", proxy.value[0]) if proxy else win
    version = min(5, target.get_full_property(atom("XdndAware"), X.AnyPropertyType).value[0])
    source = screen.screen().root.create_window(0, 0, 10, 10, 0, X.CopyFromParent)
    selection = atom("XdndSelection")
    uri = atom("text/uri-list")
    source.set_selection_owner(selection, X.CurrentTime)
    source.change_property(atom("XdndActionList"), Xatom.ATOM, 32, [atom("XdndActionCopy")])

    def send(kind, words):
        target.send_event(event.ClientMessage(window=win, client_type=atom(kind),
                                              data=(32, [source.id, *words])))
        screen.flush()

    try:
        win.warp_pointer(300, 200)
        screen.sync()
        send("XdndEnter", [version << 24, uri, 0, 0])
        send("XdndPosition", [0, (330 << 16) | 240, X.CurrentTime, atom("XdndActionCopy")])
        deadline = monotonic() + 5
        while monotonic() < deadline:
            if not screen.pending_events():
                sleep(.02)
                continue
            msg = screen.next_event()
            if msg.type == X.SelectionRequest and msg.selection == selection:
                if interrupt:
                    send("XdndEnter", [version << 24, uri, 0, 0])
                    send("XdndLeave", [0, 0, 0, 0])
                    continue
                accepted = msg.target == uri
                if accepted:
                    msg.requestor.change_property(msg.property, uri, 8, data)
                msg.requestor.send_event(event.SelectionNotify(
                    requestor=msg.requestor, selection=selection, target=msg.target,
                    property=msg.property if accepted else X.NONE, time=msg.time))
                screen.flush()
            elif msg.type == X.ClientMessage and msg.window == source:
                if msg.client_type == atom("XdndStatus"):
                    if not msg.data[1][1] & 1:
                        raise RuntimeError("播放器未接受 URI 列表")
                    send("XdndDrop", [0, X.CurrentTime, 0, 0])
                elif msg.client_type == atom("XdndFinished"):
                    return version < 5 or bool(msg.data[1][1] & 1)
        raise RuntimeError("等待 XdndFinished 超时")
    finally:
        source.destroy()
        screen.sync()


def check_drop(name, screen, props, win, clips):
    interface = "org.mpris.MediaPlayer2.Player"
    dest = "org.mpris.MediaPlayer2.VideoPlayer" + ("" if name == "cpp" else "_" + name.replace("-", "_"))
    player = dbus.Interface(dbus.SessionBus().get_object(dest, "/org/mpris/MediaPlayer2"), interface)

    def current():
        return props.Get(interface, "Metadata").get("xesam:url")

    added = [clips[0].with_name(f"拖入 {i}.webm") for i in (4, 5)]
    for path in added:
        copyfile(clips[0], path)
    data = "".join(path.as_uri() + "\r\n" for path in added).encode()
    if name in ("floem", "makepad", "dioxus"):
        invalid = b"file://host/video.webm\r\nhttps://host/video.webm\r\n"
        unsupported = added[0].with_suffix(".txt")
        unsupported.write_text("test")
        if send_drop(screen, win, invalid) or send_drop(screen, win, unsupported.as_uri().encode()):
            raise RuntimeError(f"{name} 错误接受了非本地或不支持的文件")
        if send_drop(screen, win, data, interrupt=True):
            raise RuntimeError(f"{name} 错误接受被中断的拖放")
    if not send_drop(screen, win, data):
        raise RuntimeError(f"{name} 报告拖放失败")
    sleep(.4)
    if current() != clips[0].as_uri() or props.Get(interface, "PlaybackStatus") != "Paused":
        raise RuntimeError(f"{name} 拖放打断了播放")
    for path in [*clips[1:], *added]:
        player.Next()
        deadline = monotonic() + 4
        while current() != path.as_uri() or not props.Get(interface, "Metadata").get("mpris:length"):
            if monotonic() > deadline:
                raise RuntimeError(f"{name} 未按顺序追加拖放文件，期望 {path.name}，实际 {current()}")
            sleep(.05)
        sleep(.35)
    print(name, "拖放追加通过", flush=True)
