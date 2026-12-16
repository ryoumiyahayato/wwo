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


    sheet = Image.new("RGB", (3380, 3000), "#191e20")
    draw = ImageDraw.Draw(sheet)
    ivory, gold, ash = "#e7deca", "#d2a46b", "#afbdba"
    draw.text((64, 52), "World Bridges", font=serif(95), fill=ivory)
    draw.text((3316, 115), "WWO   /   1900      +Y UP    +Z SPAN      45° × 45°", font=mono(39), fill=gold, anchor="rm")
    for i, entry in enumerate(meta["assets"]):
        x, y = 64 + (i%2)*1652, 212 + (i//2)*1390
        sheet.paste(Image.open(folder / (entry["id"] + ".png")).resize((1600,1200)), (x,y))
        draw.line((x,y,x+1600,y),fill=gold,width=3)
        draw.text((x,y+1248), "0"+str(i), font=mono(44), fill=gold,anchor="lm")
        draw.text((x+100,y+1248), entry["label_zh"],font=cn(42),fill=ivory,anchor="lm")
        draw.text((x+1600,y+1248), str(entry["triangles"])+" TRI", font=mono(40), fill=gold, anchor="rm")
        draw.text((x+100,y+1312), entry["id"]+".glb",font=mono(33),fill=ash,anchor="lm")
    sheet.save(root / meta["preview"])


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
