"""Turn raw window captures into 1280x800 Chrome Web Store screenshots.

The desktop window is captured including its DWM shadow, so a few pixels of the
desktop leak in at the edges. Crop to the app's client area and fit to the exact
1280x800 the store requires.
"""
import os
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "store-assets" / "screenshots"
TEMP = Path(os.environ["TEMP"])

# Captured with MoveWindow at (x, y, 1280, 800); the client area sits inside the frame.
CROP = (8, 1, 1263, 783)
SHOTS = [
    ("ph-shot-1.png", "screenshot-1-library-1280x800.png"),
    ("ph-shot-reader.png", "screenshot-2-reader-1280x800.png"),
    ("ph-shot-tag.png", "screenshot-3-tags-1280x800.png"),
]


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for source, name in SHOTS:
        path = TEMP / source
        if not path.exists():
            print(f"skip {source}: not captured")
            continue
        image = Image.open(path).convert("RGB").crop(CROP).resize((1280, 800), Image.LANCZOS)
        target = OUT / name
        image.save(target, "PNG", optimize=True)
        print(f"{target.relative_to(ROOT)}  {image.width}x{image.height}  {target.stat().st_size} B")


if __name__ == "__main__":
    main()
