import argparse
import json
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "target" / "jgt9"


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def preview(color):
    width, height = 160, 90
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    pixels = bytearray()
    for y in range(height):
        pixels.append(0)
        for x in range(width):
            stripe = (x + y // 2) % 90
            pixel = color if stripe < 34 else (26, 29, 40)
            if 39 <= stripe <= 45:
                pixel = (255, 242, 215)
            pixels.extend(pixel)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


IMAGES = [preview(color) for color in [(255, 96, 55), (35, 165, 205), (65, 195, 138)]]


def entry(directory, kind, name, number):
    directory.mkdir(parents=True)
    field = "skinname" if kind == "skin" else "name"
    metadata = json.dumps({field: name}) if number != 4 else "{"
    (directory / f"ui_{kind}.json").write_text(metadata, encoding="utf-8")
    if number != 2:
        image = b"invalid" if number == 3 else IMAGES[number % len(IMAGES)]
        (directory / "preview.png").write_bytes(image)


def generate(variant):
    if ROOT.parent.is_symlink() or ROOT.exists() or ROOT.is_symlink():
        raise SystemExit("Use a fresh target/jgt9 directory without symlinks.")
    ROOT.mkdir(parents=True)
    if variant == "failed":
        return
    cars = ROOT / "content" / "cars"
    tracks = ROOT / "content" / "tracks"
    cars.mkdir(parents=True)
    tracks.mkdir()
    if variant == "empty":
        return
    for number in range(1000):
        car = cars / f"gt_{number:04}"
        name = "Éclair GT" if number < 2 else f"Veloce {number:04}"
        entry(car / "ui", "car", name, number)
        entry(car / "skins" / "ocean", "skin", "海 Blue", number)
        if number < 500:
            entry(car / "skins" / "night", "skin", "海 Blue" if number == 0 else "Night", number + 1)
    for number in range(300):
        track = tracks / f"ring_{number:04}" / "ui"
        name = "Åsen" if number < 2 else f"Autodromo {number:04}"
        entry(track, "track", name, number)
        entry(track / "short", "track", "短い", number + 1)
        if number < 50:
            entry(track / "club", "track", "短い" if number == 0 else "Club", number + 2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("variant", choices=["large", "empty", "failed"])
    generate(parser.parse_args().variant)
