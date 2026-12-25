#!/usr/bin/env python3
"""Writes the #391 pages into a directory and, with --serve, serves them.

usage: python3 -I pages.py DIRECTORY [--serve PORT]

A request with `?delay` in it waits a seeded 0-600 ms first, so images arrive spread out.
"""

import functools
import http.server
import pathlib
import random
import struct
import sys
import time
import zlib

WORDS = ("alloy browser engine skeleton muscle layout cascade paint raster compose present "
         "event loop window pointer resize fetch image text document style").split()
IMAGES, SIDE = 120, 160


def png(width, height, seed):
    # Stored deflate blocks: the only kind `main` at 3efa5e1 inflates.
    noise = random.Random(seed)
    colour = [noise.randrange(256) for _ in range(3)]
    rows = b"".join(
        b"\0" + bytes(value for x in range(width)
                        for value in (*((base + x + y) % 256 for base in colour), 255))
        for y in range(height)
    )

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows, 0)) + chunk(b"IEND", b"")


def page(title, body):
    return (f"<!DOCTYPE html><html><head><title>{title}</title><style>"
            "body { margin: 8px; } p { margin: 8px 0; } h2 { color: #224488; } a { color: #0044cc; }"
            f"</style></head><body>{body}</body></html>")


def write(directory):
    # `short` is about one screen; `text` is a long article of the same sections.
    for name, sections in (("short", 4), ("medium", 30), ("text", 150)):
        words = random.Random(391)
        text = "".join(
            f"<h2>Section {number}</h2><p>{' '.join(words.choice(WORDS) for _ in range(60))} "
            f"<a href='{name}.html'>link {number}</a></p>"
            for number in range(sections)
        )
        (directory / f"{name}.html").write_text(page(name, text))
    for suffix, query in (("images", ""), ("images-delayed", "?delay")):
        body = "".join(f"<p>image {n} <img src='{n}.png{query}' width='{SIDE}' height='{SIDE}'></p>"
                       for n in range(IMAGES))
        (directory / f"{suffix}.html").write_text(page(suffix, body))
    for number in range(IMAGES):
        (directory / f"{number}.png").write_bytes(png(SIDE, SIDE, number))


class Handler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        if "?delay" in self.path:
            time.sleep(random.Random(self.path).uniform(0, 0.6))
        super().do_GET()

    def log_message(self, *arguments):
        pass


def main():
    directory = pathlib.Path(sys.argv[1])
    directory.mkdir(parents=True, exist_ok=True)
    write(directory)
    if "--serve" in sys.argv:
        port = int(sys.argv[sys.argv.index("--serve") + 1])
        handler = functools.partial(Handler, directory=str(directory))
        http.server.ThreadingHTTPServer(("127.0.0.1", port), handler).serve_forever()


if __name__ == "__main__":
    main()
