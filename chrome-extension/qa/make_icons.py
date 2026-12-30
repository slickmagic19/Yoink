"""Generates the extension icons (16/32/48/128) — rounded accent tile, white capture
frame corners, red record dot. Pure stdlib (zlib/struct)."""
import struct, zlib, os

ACCENT = (1, 113, 227)
ACCENT_D = (0, 100, 224)
WHITE = (255, 255, 255)
RED = (227, 25, 59)

def rounded(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r

def sample(x, y):
    # x, y in [0,1]
    if not rounded(x, y, 0.03, 0.03, 0.97, 0.97, 0.22):
        return None
    # accent gradient top->bottom
    t = (y - 0.03) / 0.94
    bg = tuple(round(ACCENT[i] + (ACCENT_D[i] - ACCENT[i]) * t) for i in range(3))
    # capture frame corners
    m, ln, th = 0.20, 0.20, 0.075
    in_tl = (m <= x <= m + ln and m <= y <= m + th) or (m <= x <= m + th and m <= y <= m + ln)
    in_br = (1 - m - ln <= x <= 1 - m and 1 - m - th <= y <= 1 - m) or (1 - m - th <= x <= 1 - m and 1 - m - ln <= y <= 1 - m)
    if in_tl or in_br:
        return WHITE
    # red record dot
    if (x - 0.5) ** 2 + (y - 0.5) ** 2 <= 0.105 ** 2:
        return RED
    return bg

def write_png(path, size):
    ss = 4
    rows = []
    for py in range(size):
        row = bytearray([0])
        for px in range(size):
            r = g = b = a = 0
            for sy in range(ss):
                for sx in range(ss):
                    c = sample((px + (sx + 0.5) / ss) / size, (py + (sy + 0.5) / ss) / size)
                    if c is not None:
                        r += c[0]; g += c[1]; b += c[2]; a += 255
            n = ss * ss
            if a:
                ca = a / n
                row += bytes((round(r / (a / 255)), round(g / (a / 255)), round(b / (a / 255)), round(ca)))
            else:
                row += b'\x00\x00\x00\x00'
        rows.append(bytes(row))
    raw = b''.join(rows)
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)
    png = b'\x89PNG\r\n\x1a\n'
    png += chunk(b'IHDR', struct.pack('>IIBBBBB', size, size, 8, 6, 0, 0, 0))
    png += chunk(b'IDAT', zlib.compress(raw, 9))
    png += chunk(b'IEND', b'')
    open(path, 'wb').write(png)

here = os.path.dirname(os.path.abspath(__file__))
out = os.path.join(os.path.dirname(here), 'icons')
for s in (16, 32, 48, 128):
    write_png(os.path.join(out, f'icon{s}.png'), s)
    print('wrote', f'icons/icon{s}.png')
