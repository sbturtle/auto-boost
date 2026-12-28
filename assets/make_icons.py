"""on.ico / off.ico 를 다시 만들 때만 쓴다: python make_icons.py (Windows 와 Rust, Pillow 필요)

그림은 앱이 캐릭터를 그리는 코드로 그린다(src/pet.rs 의 시험 `아이콘을_그린다`). 여기서는 줄이고 모서리를 둥글린다.
"""
import os
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
HERE = Path(__file__).parent
BIG = 1024


def shrink(big, size):
    n = size * (16 if size < 100 else 4)
    im = big.resize((n, n), Image.LANCZOS)
    shape = Image.new("L", (n, n), 0)
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, n - 1, n - 1), radius=n * 0.227, fill=255)
    im.putalpha(shape)
    return im.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        test = ["cargo", "test", "--lib", "아이콘을_그린다", "--", "--ignored"]
        subprocess.run(test, cwd=HERE.parent, env={**os.environ, "ICONS": folder}, check=True)
        for name in ("on", "off"):
            pixels = (Path(folder) / f"{name}.bgra").read_bytes()
            big = Image.frombuffer("RGB", (BIG, BIG), pixels, "raw", "BGRX", 0, 1)
            images = [shrink(big, s) for s in SIZES]
            images[-1].save(HERE / f"{name}.ico", sizes=[(s, s) for s in SIZES], append_images=images[:-1])
