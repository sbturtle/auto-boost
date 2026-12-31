"""화면 글꼴(font-500·600·700.woff2)을 다시 만들 때만 쓴다. fonttools[woff] 필요.

    python make_font.py <Pretendard-Medium.otf 등이 있는 폴더>

src 의 문자열에 나오는 글자만 남겨 용량을 줄인다. 화면 문구에 새 글자를 넣었으면 다시 돌린다.
앱 이름을 적는 600 굵기에는 자주 쓰는 한글 2,350자(KS X 1001)를 모두 넣는다.
(빠뜨린 글자가 있으면 `cargo test` 가 알려 준다.)
Pretendard 라이선스(OFL)는 고친 글꼴에 원래 이름을 쓰지 못하게 하므로 이름을 "AutoBoost Sans" 로 바꾼다.
"""
import re
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

HERE = Path(__file__).parent
FAMILY = "AutoBoost Sans"
FACES = {500: "Medium", 600: "SemiBold", 700: "Bold"}

text = {chr(c) for c in range(0x20, 0x7F)}
for path in (HERE.parent / "src").rglob("*.rs"):
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.lstrip().startswith("//"):
            for s in re.findall(r'"((?:[^"\\]|\\.)*)"', line):
                text |= set(s)
glyphs = "".join(sorted(text))
# euc_kr 은 이 표준에 없는 글자를 두 바이트로 적지 못한다
common = {c for c in map(chr, range(0xAC00, 0xD7A4)) if len(c.encode("euc_kr", "ignore")) == 2}
assert len(common) == 2350

for weight, style in FACES.items():
    font = TTFont(Path(sys.argv[1]) / f"Pretendard-{style}.otf", recalcTimestamp=False)
    missing = text - set(map(chr, font.getBestCmap()))
    assert not missing, f"Pretendard 에 없는 글자: {missing}"
    options = subset.Options(layout_features=["kern", "tnum", "ccmp", "liga"], name_IDs=[0, 1, 2, 3, 4, 5, 6, 13, 14, 16, 17])
    cut = subset.Subsetter(options)
    cut.populate(text=glyphs + "".join(common if weight == 600 else []))
    cut.subset(font)
    names = {1: f"{FAMILY} {style}", 2: "Regular", 3: f"{FAMILY} {style}", 4: f"{FAMILY} {style}",
             6: f"AutoBoostSans-{style}", 16: FAMILY, 17: style}
    for record in list(font["name"].names):
        if record.nameID in names:
            record.string = names[record.nameID]
    font.flavor = "woff2"
    out = HERE / f"font-{weight}.woff2"
    font.save(out)
    print(out.name, out.stat().st_size, "bytes")

(HERE / "font-glyphs.txt").write_text(glyphs, encoding="utf-8")
print(len(glyphs), "glyphs")
