#!/usr/bin/env python3
"""Generate Chrome Web Store promotional tiles for PageHub.

The store requires a 440x280 small tile and accepts a 1400x560 marquee tile.
Both are drawn from the same palette as website/style.css so the listing matches
the landing page. Rendered at 3x and downsampled for clean edges.

    python scripts/make-store-assets.py

Output: store-assets/promo-small-440x280.png, store-assets/promo-marquee-1400x560.png
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICON = ROOT / "extension" / "icon128.png"
OUT = ROOT / "store-assets"

# website/style.css
MIST = "#edf2f2"
PAPER = "#fffefa"
INK = "#1f3738"
MUTED = "#4c6364"
LINE = "#b3c2c2"
ACCENT = "#e0e9a9"

FONT_DIR = Path("C:/Windows/Fonts")
SS = 3  # supersample factor


def font(name: str, size: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONT_DIR / name), size * SS)


def wordmark(size: int) -> ImageFont.FreeTypeFont:
    return font("georgiab.ttf", size)


def body(size: int) -> ImageFont.FreeTypeFont:
    return font("msyh.ttc", size)


def icon(size: int) -> Image.Image:
    return Image.open(ICON).convert("RGBA").resize((size, size), Image.LANCZOS)


def tile(width: int, height: int) -> Image.Image:
    return Image.new("RGBA", (width * SS, height * SS), MIST)


def draw_card(canvas: Image.Image, box: tuple[int, int, int, int], radius: int, icon_px: int) -> None:
    """Paper card with the accent sheet offset behind it, mirroring .desk::before."""
    draw = ImageDraw.Draw(canvas)
    x0, y0, x1, y1 = (v * SS for v in box)
    offset = 6 * SS

    draw.rounded_rectangle(
        (x0 + offset * 2, y0 + offset * 2, x1 + offset * 2, y1 + offset * 2),
        radius=radius * SS, fill=ACCENT,
    )
    draw.rounded_rectangle((x0 + offset, y0 + offset, x1 + offset, y1 + offset), radius=radius * SS, fill="#d4e1df")
    draw.rounded_rectangle((x0, y0, x1, y1), radius=radius * SS, fill=PAPER, outline="#a4b3b1", width=SS)

    mark = icon(icon_px * SS)
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    canvas.alpha_composite(mark, (cx - mark.width // 2, cy - mark.height // 2))


def centered(draw: ImageDraw.ImageDraw, text: str, face, width: int, top: int, fill: str) -> None:
    box = draw.textbbox((0, 0), text, font=face)
    draw.text(((width * SS - (box[2] - box[0])) // 2 - box[0], top * SS), text, font=face, fill=fill)


def small_tile() -> Image.Image:
    canvas = tile(440, 280)
    draw_card(canvas, (146, 42, 294, 190), radius=28, icon_px=104)
    draw = ImageDraw.Draw(canvas)
    centered(draw, "PageHub", wordmark(34), 440, 206, INK)
    centered(draw, "All You Need Is Calm.", body(13), 440, 249, MUTED)
    return canvas.resize((440, 280), Image.LANCZOS).convert("RGB")


def marquee() -> Image.Image:
    canvas = tile(1400, 560)
    draw = ImageDraw.Draw(canvas)

    # Hairline frame, same weight the landing page uses between sections.
    draw.rectangle((56 * SS, 56 * SS, 1344 * SS, 504 * SS), outline=LINE, width=SS)

    draw_card(canvas, (150, 190, 330, 370), radius=30, icon_px=118)

    draw = ImageDraw.Draw(canvas)
    draw.text((420 * SS, 200 * SS), "PageHub", font=wordmark(88), fill=INK)
    draw.text((424 * SS, 312 * SS), "把打开的标签页，收成自己的书架。", font=body(26), fill=MUTED)
    draw.text((424 * SS, 366 * SS), "离线阅读 · 本地资料库 · 无需在线账户", font=body(20), fill=MUTED)

    draw.rounded_rectangle((424 * SS, 418 * SS, 664 * SS, 424 * SS), radius=3 * SS, fill=ACCENT)
    return canvas.resize((1400, 560), Image.LANCZOS).convert("RGB")


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, image in (
        ("promo-small-440x280.png", small_tile()),
        ("promo-marquee-1400x560.png", marquee()),
    ):
        path = OUT / name
        image.save(path, "PNG", optimize=True)
        print(f"{path.relative_to(ROOT)}  {image.width}x{image.height}  {path.stat().st_size} B")


if __name__ == "__main__":
    main()
