"""在独立的 NVIDIA Xwayland 会话中验证 CUDA 到 OpenGL 的视频上传。"""
from pathlib import Path
from statistics import median
import json
import os
import subprocess
import sys

from benchmark_video import configure_desktop, isolated_session

if '--isolated' not in sys.argv:
    sys.exit(isolated_session('cuda-gl-', nvidia=True))

root = Path(sys.argv[2])
configure_desktop(root, nvidia=True)
os.environ['QT_QPA_PLATFORM'] = 'xcb'
proc = subprocess.run(sys.argv[3:], text=True, capture_output=True, timeout=100)
print(proc.stderr, file=sys.stderr, end='')
print(proc.stdout, end='')
proc.check_returncode()
results = [json.loads(s) for s in proc.stdout.splitlines()]
assert len(results) == 12
for mode in ('host', 'gpu'):
    group = [r for r in results if r['mode'] == mode and r['round'] > 0]
    assert len(group) == 5
    for key in ('upload_ms', 'decode_draw_ms', 'cpu_ms'):
        nums = [r[key] for r in group]
        print(mode, key, median(nums), min(nums), max(nums), file=sys.stderr)
