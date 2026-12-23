"""Dibuja lince.ico (necesita Pillow). Uso: python icono.py
Medidas sobre una cuadrícula de 100; se dibuja media cara y se refleja."""
import io
import os
import struct
from PIL import Image, ImageChops, ImageDraw

BIG = 2000  # se dibuja grande y se reduce: bordes suaves
K = BIG / 100

HEAD = "M 50 31 Q 44 29 38 30 Q 33 20 21 8.5 Q 14 25 14.5 45 Q 11.5 53 12 60 Q 9 69 3 76 Q 10 78 17 76.5 Q 15 84 10.5 90 Q 24 90 33 84.5 Q 41 92.5 50 93.5"
TUFT = "M 14.6 2 Q 22 7 29.8 17.5 Q 24 18.5 17.3 22 Q 17.5 12 14.6 2"
EAR = "M 22.8 23 Q 20 32 20.5 41.5 Q 26 36 32.5 33 Q 28.5 27.5 22.8 23"
MUZZLE = "M 50 66 Q 43 64.5 39 70 Q 28 71 20.5 65 Q 20 71 14.6 74.6 Q 18 75 21.5 73.6 Q 20 81 17.5 86.8 Q 26 86 33.5 80 Q 41.5 88.5 50 89.5"
STRIPES = (
    "M 13.2 60.5 Q 18 66 26 67.5 Q 19 69.5 11.2 66.5 Q 12.6 63.5 13.2 60.5",
    "M 16.5 77 Q 23 78.5 30.5 74.5 Q 26.5 81.5 15 82.5 Q 16 80 16.5 77",
)
BROW = "M 41.5 31 Q 44.5 37 45.5 45 Q 41 39 37.2 31.5 Q 39.5 31 41.5 31"
NOSE = "M 50 67 Q 46 66.8 42.5 68.5 Q 44.5 75.5 50 77"
EYE = "M 20.5 53.5 Q 27 44.5 37 49 Q 43 52.5 44 60.5 Q 35 65 28 61.5 Q 23 58.5 20.5 53.5"
EYE_SMALL = "M 18 54 Q 25 42 37 46.5 Q 45 50 46 62 Q 35 68 26 63.5 Q 21 60 18 54"

FUR = ((255, 190, 92), (232, 132, 44))  # arriba, abajo
DARK, BROWN, CREAM = (43, 32, 28), (124, 74, 46), (255, 241, 220)
GREEN, BLACK, WHITE = (200, 232, 88), (24, 20, 18), (255, 255, 255)


def points(path):
    """Curvas «M x y» y «Q control fin» a puntos."""
    t = path.split()
    out = [(float(t[1]), float(t[2]))]
    for i in range(3, len(t), 5):
        (x0, y0), (x1, y1, x2, y2) = out[-1], map(float, t[i + 1 : i + 5])
        for s in (n / 24 for n in range(1, 25)):
            a, b, c = (1 - s) ** 2, 2 * s * (1 - s), s * s
            out.append((a * x0 + b * x1 + c * x2, a * y0 + b * y1 + c * y2))
    return out


def mask(path):
    m = Image.new("L", (BIG, BIG))
    d = ImageDraw.Draw(m)
    for side in (points(path), [(100 - x, y) for x, y in points(path)]):
        d.polygon([(x * K, y * K) for x, y in side], fill=255)
    return m


def draw(size):
    tiny, small = size <= 20, size <= 40  # con menos píxeles, menos detalles y ojos más grandes
    img = Image.new("RGBA", (BIG, BIG))
    fill = lambda m, color: img.paste(color + (255,), (0, 0), m)
    column = Image.new("RGB", (1, BIG))
    for y in range(BIG):
        column.putpixel((0, y), tuple(a + (b - a) * y // BIG for a, b in zip(*FUR)))
    img.paste(column.resize((BIG, BIG)), (0, 0), mask(HEAD))
    fill(mask(EAR), DARK)
    fill(mask(TUFT), BROWN)
    fill(mask(MUZZLE), CREAM)
    for s in () if tiny else STRIPES:
        fill(mask(s), DARK)
    if not small:
        fill(mask(BROW), DARK)
    fill(mask(NOSE), DARK)
    eye = mask(EYE_SMALL if small else EYE)
    fill(eye, DARK)

    def dot(left, right, y, r, color):
        m = Image.new("L", (BIG, BIG))
        for x in (left, right):
            ImageDraw.Draw(m).ellipse([v * K for v in (x - r, y - r, x + r, y + r)], fill=255)
        fill(ImageChops.multiply(m, eye), color)

    dot(33.2, 66.8, 54.8, 7.6 if small else 7, GREEN)
    if not tiny:
        dot(33.6, 66.4, 54.8, 3 if small else 3.9, BLACK)
    if not small:
        dot(35.6, 68.8, 52.4, 1.35, WHITE)
    return img.resize((size, size), Image.LANCZOS)


def frame(img):
    """Hasta 48 px como mapa de bits (lo lee cualquier programa); más grandes, en PNG."""
    n = img.width
    if n > 48:
        b = io.BytesIO()
        img.save(b, "PNG", optimize=True)
        return b.getvalue()
    pixels = img.transpose(Image.FLIP_TOP_BOTTOM).tobytes("raw", "BGRA")
    empty_mask = bytes((n + 31) // 32 * 4 * n)
    return struct.pack("<IiiHHIIiiII", 40, n, n * 2, 1, 32, 0, len(pixels), 0, 0, 0, 0) + pixels + empty_mask


if __name__ == "__main__":
    sizes = (16, 20, 24, 32, 40, 48, 64, 256)
    frames = [frame(draw(n)) for n in sizes]
    at = 6 + 16 * len(sizes) + 2  # cada imagen empieza en un múltiplo de 8
    ico = struct.pack("<HHH", 0, 1, len(sizes))
    for n, f in zip(sizes, frames):
        ico += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(f), at)
        at += len(f) + -len(f) % 8
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "lince.ico"), "wb") as out:
        out.write(ico + bytes(2) + b"".join(f + bytes(-len(f) % 8) for f in frames))
