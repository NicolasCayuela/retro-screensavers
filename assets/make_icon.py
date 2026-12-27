"""Draws the logo, a glossy early-2000s monitor showing green hills and
3D pipes, as icon.ico and logo.png. Original artwork."""
import os

import numpy as np
from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
N = 1024
Y, X = (np.mgrid[0:N, 0:N] + 0.5) * 32 / N  # 32 by 32 grid


def rounded(x0, y0, x1, y1, r):
    dx = np.maximum(np.maximum(x0 + r - X, X - x1 + r), 0)
    dy = np.maximum(np.maximum(y0 + r - Y, Y - y1 + r), 0)
    return np.hypot(dx, dy) <= r


def ramp(t, *stops):
    """Colours along `t`; stops are (position, (r, g, b))."""
    at = [s[0] for s in stops]
    return np.stack([np.interp(t, at, [s[1][k] for s in stops]) for k in range(3)], -1)


def pipe(put, area, path, r, color, ball_start=True):
    """Draws a shaded pipe with tight elbows, a dark outline and end balls."""
    parts = [(a, b, r) for a, b in zip(path, path[1:])] + [(path[-1], path[-1], r * 1.5)]
    if ball_start:
        parts.append((path[0], path[0], r * 1.5))
    best = np.full((N, N), 9.0)
    ox, oy, edge = np.zeros((N, N)), np.zeros((N, N)), np.zeros((N, N), bool)
    for (ax, ay), (bx, by), radius in parts:
        length = (bx - ax) ** 2 + (by - ay) ** 2
        t = np.clip(((X - ax) * (bx - ax) + (Y - ay) * (by - ay)) / max(length, 1e-9), 0, 1)
        px, py = (X - ax - t * (bx - ax)) / radius, (Y - ay - t * (by - ay)) / radius
        d = np.hypot(px, py)
        near = d < (1 if length == 0 else np.minimum(best, 1.0))
        best, ox, oy = np.where(near, d, best), np.where(near, px, ox), np.where(near, py, oy)
        edge |= d * radius < radius + 0.22
        put(area & (np.hypot(X - 0.5 - ax - t * (bx - ax), Y - 0.8 - ay - t * (by - ay)) < radius), (0, 20, 40), 0.18)
    put(area & edge, np.array(color) * 0.25)
    nz = np.sqrt(np.clip(1 - best**2, 0, 1))
    light = np.clip(-0.45 * ox - 0.6 * oy + 0.66 * nz, 0, 1)
    shine = np.clip(2 * light * nz - 0.66, 0, 1) ** 12
    rim = np.clip(0.5 * ox + 0.6 * oy, 0, 1) ** 3  # reflected light underneath
    shaded = np.array(color) * (0.32 + 0.8 * light + 0.35 * rim)[..., None] + 230 * shine[..., None]
    put(area & (best < 1), np.clip(shaded, 0, 255))


def layer():
    """Empty picture and a function that paints on it."""
    img = np.zeros((N, N, 4))

    def put(mask, color, alpha=1.0):
        a = (mask * alpha)[..., None]
        img[..., :3] = img[..., :3] * (1 - a) + np.asarray(color) * a
        img[..., 3:] = np.maximum(img[..., 3:], a * 255)

    return img, put


def picture(img):
    return Image.fromarray(img.round().clip(0, 255).astype(np.uint8), "RGBA")


RED, GREEN, BLUE, YELLOW = (235, 60, 35), (85, 195, 40), (45, 115, 240), (255, 195, 20)


def landscape(put, screen, y0, y1):
    k = (y1 - y0) / 24
    sky = (Y - y0) / k
    put(screen, ramp(sky, (0, (25, 95, 215)), (8, (85, 160, 245)), (15, (195, 228, 255))))
    for cx, cy, w in [(6, 5, 3), (8.6, 4.2, 2.6), (11, 5.2, 2.6), (22, 3.6, 2.2), (24.4, 3, 2.6), (27, 3.9, 2.2), (16, 8.6, 1.8), (18, 8.3, 1.6)]:
        d = np.hypot((X - cx) / w, (sky - cy) / (w * 0.5))
        put(screen, (255, 255, 255), np.clip(1.6 * (1 - d), 0, 0.95))
    back = 15.2 - 1.5 * np.sin((X - 3) / 6.5)
    put(screen & (sky > back), ramp(sky - back, (0, (135, 200, 85)), (7, (50, 130, 35))))
    hill = 13.6 + 0.018 * (X - 21) ** 2
    grass = 0.5 + 0.5 * np.sin(X * 1.1 + sky * 0.5)
    put(screen & (sky > hill), ramp(sky - hill, (0, (190, 235, 95)), (2, (120, 200, 50)), (10, (35, 120, 20))))
    put(screen & (sky > hill), (225, 250, 130), 0.10 * grass)


def front():
    """The face of the monitor, seen straight on."""
    img, put = layer()
    put(rounded(0, 0, 32, 32, 3), (8, 32, 105))
    put(rounded(0.35, 0.35, 31.65, 31.65, 2.7),
        ramp(Y, (0, (190, 218, 255)), (3, (95, 155, 250)), (16, (40, 100, 225)), (27, (30, 85, 210)), (32, (95, 170, 255))))
    put(rounded(0.9, 0.7, 31.1, 2.2, 0.75), (255, 255, 255), 0.55)
    put(rounded(2.6, 2.9, 29.4, 27.3, 1.7), (150, 190, 250))
    put(rounded(2.9, 3.2, 29.4, 27.3, 1.6), (6, 28, 95))
    screen = rounded(3.4, 3.8, 28.6, 26.6, 1.2)
    landscape(put, screen, 3.8, 26.6)
    pipe(put, screen, [(24.8, 8.2), (24.8, 14), (17, 14), (17, 30)], 1.15, BLUE)
    pipe(put, screen, [(1, 21.8), (12.5, 21.8), (12.5, 17.2), (22, 17.2)], 1.3, GREEN, False)
    pipe(put, screen, [(7.2, 8), (7.2, 24.3), (34, 24.3)], 1.45, RED)
    pipe(put, screen, [(12.6, 9.4), (20.6, 9.4), (20.6, 21), (26, 21)], 1.4, YELLOW)
    glass = 13 - 0.012 * (X + 4) ** 2
    put(screen & (Y < glass), (255, 255, 255), np.clip(0.34 - 0.02 * (Y - 3.8), 0, 1))
    for i in range(3):
        put(rounded(4 + 2.2 * i, 28.6, 5.5 + 2.2 * i, 29.8, 0.5), (15, 55, 160))
        put(rounded(4 + 2.2 * i, 28.8, 5.5 + 2.2 * i, 29.9, 0.5), (130, 180, 255), 0.7)
    put(np.hypot(X - 27.2, Y - 29.3) < 1.05, (10, 50, 130))
    put(np.hypot(X - 27.2, Y - 29.3) < 0.8, ramp(np.hypot(X - 27, Y - 29.1), (0, (235, 255, 190)), (0.8, (70, 200, 40))))
    return picture(img)


def warp(img, corners):
    """Moves the picture's corners to `corners` (clockwise from top left)."""
    s = N / 32
    rows, right = [], []
    for (u, v), (x, y) in zip([(0, 0), (N, 0), (N, N), (0, N)], corners):
        x, y = x * s, y * s
        rows += [[x, y, 1, 0, 0, 0, -u * x, -u * y], [0, 0, 0, x, y, 1, -v * x, -v * y]]
        right += [u, v]
    return img.transform((N, N), Image.PERSPECTIVE, np.linalg.solve(np.array(rows, float), right), Image.BICUBIC)


def polygon(points):
    mask = Image.new("L", (N, N))
    ImageDraw.Draw(mask).polygon([(x * N / 32, y * N / 32) for x, y in points], fill=255)
    return np.asarray(mask) > 0


def draw_large():
    body, put = layer()
    # Foot and neck.
    silver = ramp(X, (6, (95, 125, 190)), (12, (215, 230, 255)), (16, (255, 255, 255)), (26, (75, 105, 175)))
    put(np.hypot((X - 16) / 9.4, (Y - 28.2) / 2.75) <= 1, (12, 40, 120))
    put(np.hypot((X - 16) / 9, (Y - 28.1) / 2.4) <= 1, silver * 0.72)
    put(np.hypot((X - 16) / 9, (Y - 27.6) / 2.2) <= 1, silver)
    put(np.hypot((X - 15.4) / 6, (Y - 27.2) / 1.2) <= 1, (255, 255, 255), 0.45)
    put(polygon([(12, 22), (20.5, 22), (19.5, 27.6), (12.8, 27.6)]), silver * 0.78)
    # Tube housing receding to the right.
    put(polygon([(24, 1.9), (26.4, 2.2), (30.6, 6), (30.9, 7), (30.9, 18.4), (30.4, 19.6), (26.4, 24.6), (24, 25)]), (8, 30, 100))
    side = polygon([(24, 2.3), (26.2, 2.6), (30.2, 6.4), (30.5, 7.2), (30.5, 18.2), (30, 19.3), (26.2, 24.1), (24, 24.6)])
    put(side, ramp(Y, (2, (110, 165, 245)), (7, (45, 100, 215)), (24, (14, 48, 140))))
    put(side, (0, 10, 60), np.clip((X - 26) / 9, 0, 0.5))
    for i in range(5):
        put(side & (X > 27.3) & (X < 29.6) & (np.abs(Y - 9.5 - 1.5 * i) < 0.32), (8, 28, 95))
    out = picture(body)
    face = warp(front(), [(0.9, 4.1), (26.4, 1.5), (26.4, 25.2), (0.9, 23.4)])
    out.alpha_composite(face)
    # Soft shadow on the ground, down and to the right.
    alpha = out.getchannel("A").point(lambda a: a * 0.45)
    shadow = Image.new("RGBA", (N, N), (0, 10, 40, 0))
    shadow.putalpha(ImageChops.offset(alpha, N // 50, N // 40).filter(ImageFilter.GaussianBlur(N / 70)))
    shadow.alpha_composite(out)
    return shadow


def draw_small():
    """Straight and simple, to stay readable in a title bar."""
    img, put = layer()
    metal = ramp(X, (8, (120, 140, 175)), (15, (245, 248, 255)), (24, (110, 130, 170)))
    put(rounded(12, 24, 20, 29, 0.5), metal * 0.85)
    put(np.hypot((X - 16) / 8.5, (Y - 28.6) / 2.1) <= 1, metal)
    put(rounded(0, 1, 32, 26, 3), (10, 45, 140))
    put(rounded(0.8, 1.8, 31.2, 25.2, 2.3), ramp(Y, (2, (150, 195, 255)), (6, (60, 130, 240)), (25, (30, 95, 225))))
    screen = rounded(3, 4, 29, 23, 0.6)
    landscape(put, screen, 4, 23)
    pipe(put, screen, [(8, 8.5), (8, 19.8), (34, 19.8)], 1.9, RED)
    pipe(put, screen, [(14.5, 9), (23.5, 9), (23.5, 15)], 1.8, YELLOW)
    return picture(img)


def resize(img, size):
    out = img.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")
    return out.filter(ImageFilter.UnsharpMask(0.6, 60, 0)) if size <= 24 else out


large, small = draw_large(), draw_small()
sizes = [16, 20, 24, 32, 40, 48, 64, 256]
images = [resize(small if s <= 24 else large, s) for s in sizes]
images[-1].save(os.path.join(HERE, "icon.ico"), sizes=[(s, s) for s in sizes], append_images=images[:-1])
images[-1].save(os.path.join(HERE, "logo.png"))
