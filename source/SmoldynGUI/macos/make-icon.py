"""Draws the Smoldyn GUI's app icon, icon.png (1024 x 1024), with Pillow.

The icon is a rounded square holding a membrane (a ring) with molecules,
shaded spheres, inside and outside it. Run it with `python3 make-icon.py`
in this folder; bundle-macos.sh turns icon.png into an .icns file.
"""

import math
import random

from PIL import Image, ImageDraw, ImageFilter

SIZE = 1024
SCALE = 4  # drawn large, then reduced, for smooth edges
S = SIZE * SCALE


def sphere(img, cx, cy, r, color):
    """A shaded sphere: the color, lit from the upper left."""
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    steps = 40
    for k in range(steps):
        t = k / steps
        rr = r * (1 - t)
        ox = -r * 0.35 * t
        oy = -r * 0.35 * t
        light = 0.55 + 0.45 * t
        c = tuple(min(255, int(v * light + 255 * 0.35 * t * t)) for v in color)
        d.ellipse([cx + ox - rr, cy + oy - rr, cx + ox + rr, cy + oy + rr], fill=c + (255,))
    img.alpha_composite(layer)


def main():
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    margin = int(S * 0.09)
    d.rounded_rectangle([margin, margin, S - margin, S - margin], radius=int(S * 0.2), fill=(18, 30, 52, 255))

    # soft glow inside the membrane
    glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse([S * 0.3, S * 0.3, S * 0.7, S * 0.7], fill=(60, 110, 170, 120))
    img.alpha_composite(glow.filter(ImageFilter.GaussianBlur(S * 0.06)))

    c, ring = S / 2, S * 0.27
    width = int(S * 0.028)
    d = ImageDraw.Draw(img)
    d.ellipse([c - ring, c - ring, c + ring, c + ring], outline=(120, 200, 255, 255), width=width)

    rng = random.Random(4)
    red, blue, yellow = (235, 70, 60), (70, 130, 245), (245, 200, 60)
    placed = []

    def place(color, r, inside, count):
        n = 0
        while n < count:
            a = rng.uniform(0, 2 * math.pi)
            dist = rng.uniform(0, ring - r - width * 1.5) if inside else rng.uniform(ring + r + width * 1.5, S * 0.36)
            x, y = c + dist * math.cos(a), c + dist * math.sin(a)
            if min(x, y) < margin + r * 1.6 or max(x, y) > S - margin - r * 1.6:
                continue
            if any(math.hypot(x - px, y - py) < r + pr + S * 0.012 for px, py, pr in placed):
                continue
            placed.append((x, y, r))
            sphere(img, x, y, r, color)
            n += 1

    place(red, S * 0.045, True, 5)
    place(yellow, S * 0.032, True, 3)
    place(blue, S * 0.04, False, 7)

    img = img.resize((SIZE, SIZE), Image.LANCZOS)
    img.save("icon.png")


if __name__ == "__main__":
    main()
