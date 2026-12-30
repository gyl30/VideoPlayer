import json
from pathlib import Path
import re


def prepare(root: Path, frontend: str, hardware: bool) -> dict[str, str]:
    """root 是本次运行独享的 XDG_CONFIG_HOME。"""
    env = {"XDG_CONFIG_HOME": str(root)}
    if frontend == "cpp":
        config = root / "gyl30" / "VideoPlayer.conf"
        contents = f"[playback]\nhardware_decode_enabled={str(hardware).lower()}\n"
    else:
        config = root / f"videoplayer-{frontend}" / "library.json"
        contents = json.dumps({"hardware": hardware})
        # INFO 级别会记录每次 flush 之后首次出帧的元素，无需逐帧跟踪。
        env.update(GST_DEBUG="videodecoder:4", GST_DEBUG_NO_COLOR="1", VP_VIDEO_TRACE="1")
    config.parent.mkdir(parents=True, exist_ok=True)
    config.write_text(contents, encoding="utf-8")
    return env


def detect(root: Path, frontend: str) -> str:
    """Rust 在拖动预览前读取，C++ 在退出刷盘后读取。"""
    path = root / "player.log"
    log = path.read_text(encoding="utf-8", errors="replace")
    if frontend == "cpp":
        codec = re.search(r"decoder opening name Video codec id (\S+)", log)
        modes = re.findall(r"decoder (software|hardware) decode enabled name Video(?: device (\S+))?", log)
        if codec and modes:
            mode, device = modes[-1]
            return f"ffmpeg:{codec[1]}:{device or mode}"
    else:
        native = re.search(r"^FFmpeg playback (\S+)", log, re.MULTILINE)
        if native and "解码器回退" not in log:
            return f"ffmpeg:{native[1].lower()}:software"
        # 只认实际送出画面的元素，忽略协商失败的候选项。实例编号如
        # avdec_h264-0、nvh264dec0，前者用连字符分隔以保留编解码器名末尾的数字。
        elements = re.findall(r"<([^>\s]+)> First buffer since flush", log)
        if elements:
            return re.sub(r"-?\d+$", "", elements[-1])
    raise RuntimeError(f"未找到 {frontend} 视频解码器的运行记录，详见 {path}")
