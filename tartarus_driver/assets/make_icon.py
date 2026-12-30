"""Makes assets/icon.ico (the exe's and the tray's icon) from the configui logo.

The logo is the keypad mark at the top left of the configui page (an SVG on
a 32 x 32 grid): keys in rows, a round button and a long key. Here it is
drawn white on a blue rounded square (configui's accent color, #2563eb).

Needs Pillow:  python -m pip install pillow
Run:           python tartarus_driver/assets/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

BLUE = (37, 99, 235, 255)
WHITE = (255, 255, 255, 255)
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
SCALE = 4  # drawn this many times larger, then shrunk: smooth edges


def draw(size: int) -> Image.Image:
    big = size * SCALE
    u = big / 32  # one unit of the logo's 32 x 32 grid
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    def rect(x, y, w, h, r, fill):
        d.rounded_rectangle([x * u, y * u, (x + w) * u, (y + h) * u], radius=r * u, fill=fill)

    rect(1, 1, 30, 30, 8, BLUE)
    for x, y in [(7, 7), (13.5, 7), (20, 7), (7, 13.5), (13.5, 13.5), (20, 13.5)]:
        rect(x, y, 5, 5, 1.2, WHITE)
    d.ellipse([(10 - 2.6) * u, (23 - 2.6) * u, (10 + 2.6) * u, (23 + 2.6) * u], fill=WHITE)
    rect(15, 20.5, 10, 5, 2.5, WHITE)
    return img.resize((size, size), Image.LANCZOS)


def main():
    out = Path(__file__).with_name("icon.ico")
    images = [draw(s) for s in SIZES]
    images[-1].save(out, format="ICO", sizes=[(s, s) for s in SIZES], append_images=images[:-1])
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
