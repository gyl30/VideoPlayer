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
        env["VP_VIDEO_TRACE"] = "1"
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
        matches = re.findall(r"^FFmpeg playback (\S+) (hardware|software)", log, re.MULTILINE)
        if matches:
            codec, mode = matches[-1]
            return f"ffmpeg:{codec.lower()}:{mode}"
    raise RuntimeError(f"未找到 {frontend} 视频解码器的运行记录，详见 {path}")
