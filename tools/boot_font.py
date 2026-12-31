#!/usr/bin/env python3
"""Render the start screen font from Inter: python3 tools/boot_font.py

Writes kernel/src/graphics/boot_font.bin: cell width, cell height, then for each
character from space to tilde and then ÄÖÜäöüßÁÉÍÓÚÑáéíóúñ¿¡ĄĆĘŁŃŚŹŻąćęłńśźż its advance and the coverage of
the cell. bootloader/uefi/src/screen.rs relies on this order.
"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
SIZE, WIDTH, HEIGHT = 15, 16, 20

font = ImageFont.truetype(str(ROOT / "sysroot/System/fonts/inter-regular.ttf"), SIZE)
data = bytearray([WIDTH, HEIGHT])
for char in [chr(code) for code in range(32, 127)] + list("ÄÖÜäöüßÁÉÍÓÚÑáéíóúñ¿¡ĄĆĘŁŃŚŹŻąćęłńśźż"):
    cell = Image.new("L", (WIDTH, HEIGHT))
    ImageDraw.Draw(cell).text((0, 0), char, 255, font)
    data.append(round(font.getlength(char)))
    data += cell.tobytes()
path = ROOT / "kernel/src/graphics/boot_font.bin"
path.write_bytes(data)
print(path.relative_to(ROOT), len(data))
