#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Draws logo.bmp, the picture that machines with UEFI show when they start.

Needs rsvg-convert and Pillow. Run it from anywhere.
"""
import io
from pathlib import Path
import subprocess
from PIL import Image, ImageDraw, ImageFont

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ICON = 144

icon = Image.open(io.BytesIO(subprocess.check_output(
    ["rsvg-convert", "-w", str(ICON), "-h", str(ICON), ROOT / "apps/avmmanager/icon.svg"]))).convert("RGBA")
font = ImageFont.truetype(str(ROOT / "sysroot/System/fonts/inter-bold.ttf"), 40)
# The firmware draws on black and knows no transparency.
logo = Image.new("RGB", (240, 216))
logo.paste(icon, ((logo.width - ICON) // 2, 0), icon)
ImageDraw.Draw(logo).text((logo.width // 2, 192), "AVM", font=font, fill="white", anchor="mm")
logo.save(HERE / "logo.bmp")
