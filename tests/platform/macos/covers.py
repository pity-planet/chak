# 앞서 들은 노래의 표지 대신 쓰는 무늬 네 장.
import struct
import sys
import zlib

n = 240


def chunk(t, d):
    return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))


PAIRS = {
    2: ((240, 240, 235), (30, 30, 34)),
    3: ((40, 120, 90), (235, 220, 160)),
    4: ((210, 60, 60), (250, 250, 250)),
    5: ((60, 90, 200), (240, 200, 210)),
}
for k, (a, b) in PAIRS.items():
    rows = b"".join(
        b"\0" + bytes(c for x in range(n) for c in (a if (x // 40 + y // 40) % 2 else b)) for y in range(n)
    )
    head = struct.pack(">IIBBBBB", n, n, 8, 2, 0, 0, 0)
    with open(f"{sys.argv[1]}/표지{k}.png", "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(rows, 6)) + chunk(b"IEND", b""))
