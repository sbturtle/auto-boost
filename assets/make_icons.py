"""on.ico / off.ico 를 다시 만들 때만 쓴다: python make_icons.py (Pillow 필요)"""
from math import sin
from pathlib import Path
from PIL import Image, ImageDraw

SIZES = [16, 20, 24, 32, 40, 48, 64, 256]
BOLT = [(0.08, -0.5), (-0.34, 0.07), (-0.04, 0.07), (-0.1, 0.5), (0.34, -0.1), (0.04, -0.1)]
# (물 밖 위·아래, 물속 위·아래)
COLORS = {
    "on": ("#8CC4FF", "#66AEFF", "#3B8DFA", "#1C5FE0"),
    "off": ("#B9C1CB", "#A6AFBA", "#8C96A3", "#6B7582"),
}


def fade(n, top, bottom, start=0):
    """start 높이부터 아래로 색이 바뀌는 정사각형"""
    rgb = [tuple(int(c[i:i + 2], 16) for i in (1, 3, 5)) for c in (top, bottom)]
    strip = Image.new("RGB", (1, n))
    for y in range(n):
        t = min(max((y - start) / (n - start), 0), 1)
        strip.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(*rgb)))
    return strip.resize((n, n))


def draw(size, colors):
    n = size * (16 if size < 100 else 4)
    im = fade(n, *colors[:2])
    level = 0.42 if size > 24 else -0.1  # 작은 크기에서는 물결이 뭉개지므로 물로 꽉 채운다
    wave = [(x, n * (level + 0.035 * sin(x / n * 6.6 + 0.6))) for x in range(0, n + 1, max(n // 128, 1))]
    water = Image.new("L", (n, n), 0)
    ImageDraw.Draw(water).polygon([*wave, (n, n), (0, n)], fill=255)
    im.paste(fade(n, *colors[2:], start=max(int(n * level), 0)), mask=water)

    d = ImageDraw.Draw(im)
    tall = n * (0.72 if size > 24 else 0.8)
    points = [(n / 2 + x * tall, n / 2 + y * tall) for x, y in BOLT]
    d.polygon(points, fill="white")
    r = tall * 0.045  # 모서리를 둥글린다
    for a, b in zip(points, points[1:] + points[:1]):
        d.line((a, b), fill="white", width=int(r * 2))
        d.ellipse((a[0] - r, a[1] - r, a[0] + r, a[1] + r), fill="white")

    shape = Image.new("L", (n, n), 0)
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, n - 1, n - 1), radius=n * 0.27, fill=255)
    im.putalpha(shape)
    return im.resize((size, size), Image.LANCZOS)


if __name__ == "__main__":
    for name, colors in COLORS.items():
        images = [draw(s, colors) for s in SIZES]
        out = Path(__file__).with_name(f"{name}.ico")
        images[-1].save(out, sizes=[(s, s) for s in SIZES], append_images=images[:-1])
