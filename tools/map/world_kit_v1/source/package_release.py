"""Compose the Blender contact sheet and package only the requested files.
Requires Pillow and Windows fonts, or set WWO_FONT_DIR to a font directory.
"""

import argparse, hashlib, json, os
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
from PIL import Image, ImageDraw, ImageFont
import validate


def compose(root, meta):
    folder = root.parent / (root.name + "-renders")
    fontdir = Path(os.getenv("WWO_FONT_DIR", "C:/Windows/Fonts"))

    def font(names, px):
        for name in names:
            path = fontdir / name
            if path.exists():
                return ImageFont.truetype(str(path), px)
        raise FileNotFoundError(names)

    def mono(px):
        return font(["consola.ttf", "DejaVuSansMono.ttf"], px)

    def cn(px):
        return font(["msyhbd.ttc", "NotoSansCJK-Bold.ttc"], px)

    def serif(px):
        return font(["georgia.ttf", "DejaVuSerif.ttf"], px)

    W = 4608
    pad, gap = 112, 32
    rows = [
        (0, 4, "聚落", "VILLAGES"),
        (4, 7, "资源开采", "EXTRACTION"),
        (7, 10, "工业与港口", "INDUSTRY & PORTS"),
        (10, 14, "交通载体", "TRANSPORT"),
    ]

    def dims(n):
        w = (W - 2 * pad - gap * (n - 1)) // n
        return w, round(w * 0.75)

    H = 310 + sum(242 + dims(b - a)[1] for a, b, *_ in rows) + 122
    bg = "#1b2023"
    paper = "#e5ddca"
    accent = "#cfac73"
    pale = "#97b9ac"
    faint = "#9faeae"
    rule = "#445150"
    im = Image.new("RGB", (W, H), bg)
    pen = ImageDraw.Draw(im)

    def label(x, y, t, f, c=paper, anchor="lm"):
        pen.text((x, y), t, font=f, fill=c, anchor=anchor)

    def line(y):
        pen.line((pad, y, W - pad, y), rule, 3)

    label(pad, 76, "WWO    /    HISTORICAL SANDBOX      +      ASSET FOLIO    05", mono(34), pale)
    label(pad, 193, "World Kit  ·  1900", serif(121))
    label(W - pad, 115, "全球通用组件包", cn(62), paper, "rm")
    total = meta["total_triangles"]
    label(
        W - pad,
        218,
        f"VOL. 01     /     14 GLB     /     {total:,} TRIS     /     45° × 45°",
        mono(36),
        pale,
        "rm",
    )
    y = 310
    for a, b, title, eng in rows:
        line(y)
        w, h = dims(b - a)
        label(pad, y + 55, title, cn(43))
        label(pad + len(title) * 45 + 37, y + 58, eng, mono(36), pale)
        count = sum(it["triangles"] for it in meta["assets"][a:b])
        label(W - pad, y + 57, f"{b - a:02d} ASSETS    /    {count:,} TRIS", mono(33), faint, "rm")
        for j, it in enumerate(meta["assets"][a:b]):
            x = pad + j * (w + gap)
            with Image.open(folder / (it["id"] + ".png")) as src:
                im.paste(src.convert("RGB").resize((w, h), Image.Resampling.LANCZOS), (x, y + 106))
            baseline = y + h + 157
            label(x, baseline, f"{a + j + 1:02d}", mono(43), accent)
            label(x + 77, baseline - 2, it["label_zh"], cn(39))
            label(x + w, baseline, f"{it['triangles']} tris", mono(34), pale, "rm")
            label(x, baseline + 49, it["id"] + ".glb", mono(30), faint)
        y += 242 + h
    line(y)
    label(
        pad,
        y + 51,
        "BLENDER 4.3.2    /    CYCLES    /    GLB READBACK    /    INDIVIDUAL SCALE",
        mono(30),
        faint,
    )
    label(W - pad, y + 51, "+Y UP    +Z FRONT    /    COLOR_0    /    ROUGHNESS 0.94", mono(30), pale, "rm")
    im.save(root / meta["preview"])


def main(root):
    validate.main(root)
    meta = json.loads((root / "manifest.json").read_text(encoding="utf8"))
    compose(root, meta)
    archive = root.parent / (meta["package"] + ".zip")
    paths = [root / e["file"] for e in meta["assets"]] + sorted((root / "source").glob("*.py"))
    paths += [root / n for n in ["manifest.json", meta["preview"], meta["validation"], "README.md"]]
    with ZipFile(archive, "w", ZIP_DEFLATED, compresslevel=9) as z:
        for f in paths:
            z.write(f, f.relative_to(root).as_posix())
    with ZipFile(archive) as z:
        assert z.testzip() is None and len(z.namelist()) == len(paths)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    Path(str(archive) + ".sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
    print(archive, digest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent)
    main(parser.parse_args().root.resolve())
