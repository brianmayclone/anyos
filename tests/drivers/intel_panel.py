# SPDX-License-Identifier: MIT
"""Observe the Gen9 internal panel during a driver restart rehearsal."""
import struct
from pathlib import Path

from intel_rect import Surface


def edp_pipe(route, pipes):
    """Decode the input independently of the route's enable bit."""
    return {0: pipes[0], 4: pipes[0], 5: pipes[1], 6: pipes[2]}.get(route >> 12 & 7)


def backlight_enabled(values):
    """Gen9 PP_CONTROL gates eDP power and light separately from PWM."""
    required = (1 << 2) | 1  # EDP_BLC_ENABLE and PANEL_POWER_ON
    return values.get(0xC7204, 0) & required == required and bool(values.get(0xC8250, 0) >> 31)


def panel(device, pipes, table_offset, brightness):
    """Fetch one unscaled XRGB8888 primary plane, in display order."""
    regs = device.registers
    v = regs.values
    route = v.get(0x6F400, 0)
    pipe = edp_pipe(route, pipes)
    # Inspect the model snapshot without issuing extra guest register reads.
    if not device.panel:
        raise ValueError("no internal panel configured")
    if not route >> 31:
        raise ValueError(f"eDP route disabled (06f400={route:08x})")
    if pipe is None:
        raise ValueError(f"invalid selector {route >> 12 & 7} (06f400={route:08x})")
    if pipe not in regs.started:
        raise ValueError(f"inactive pipe {pipe:x} (06f400={route:08x})")
    maximum, level = brightness(v, device.joined)
    gates = (0x7F008, 0x64000, 0xC7204, 0xC8250)
    if not (v.get(0x7F008, 0) >> 31 and v.get(0x64000, 0) >> 31
            and backlight_enabled(v) and maximum and level):
        values = " ".join(f"{at:06x}={v.get(at, 0):08x}" for at in gates)
        raise ValueError(f"panel or backlight off ({values} brightness={level}/{maximum})")
    if pipe not in regs.latched or pipe in regs.flips:
        raise ValueError("no completed guest flip")
    ctl, size, pitch, pos, offset = regs.latched[pipe]
    if v.get(pipe + 0x180) != ctl:
        raise ValueError("primary plane changed since flip")
    mode = ctl >> 10 & 7
    if (ctl >> 24 & 0x8f != 0x84 or mode not in (0, 4) or pos or offset
            or ctl & (3 << 21 | 1 << 20 | 1 << 15 | 1 << 8 | 3 << 4 | 3)):
        raise ValueError("unsupported primary plane")
    width, height = (size & 0xffff) + 1, (size >> 16) + 1
    stride = pitch * (128 if mode else 64)
    source = v.get(pipe - 0x10000 + 0x1C)
    if (source != (width - 1) << 16 | (height - 1) or width > 4096 or height > 4096
            or not width * 4 <= stride <= 65536):
        raise ValueError("invalid or scaled plane")
    if any(v.get(pipe + at, 0) >> 31 for at in (0x280, 0x380)) or v.get(pipe + 0x80, 0) & 0x27:
        raise ValueError("additional plane or cursor")
    start = v[pipe + 0x1AC] & ~4095
    surface = Surface(start, width, height, stride, mode == 4)
    output = bytearray()
    last = None
    for y in range(height):
        x = 0
        while x < width:
            address, span = surface.span(x, y)
            page, offset = divmod(address, 4096)
            if page != last:
                at = table_offset + 8 * page
                if at + 8 > len(device.table):
                    raise ValueError("outside GGTT")
                entry = struct.unpack_from("<Q", device.table, at)[0]
                data = device.memory(entry & 0x7FFFFFF000, 4096) if entry & 1 else None
                if data is None:
                    raise ValueError(f"unmapped GGTT page {page:x}")
                last = page
            count = min(span, 4096 - offset, (width - x) * 4)
            output += data[offset:offset + count]
            x += count // 4
    return pipe, start, output, width, height


class Capture:
    """One request per start. Only acknowledge after the image is closed."""
    def __init__(self, path):
        self.work = Path(path).parent
        self.turn = 1
        self.before_restart = None
        self.next_check = 0

    def poll(self, now, device, pipes, table_offset, brightness, save):
        if self.turn > 2 or now < self.next_check:
            return
        self.next_check = now + .05
        if self.turn == 2 and self.before_restart is None:
            if not (self.work / "panel-restart.request").exists():
                return
            self.before_restart = device.registers.programmed.copy()
            (self.work / "panel-restart.ready").touch()
        base = self.work / f"panel-{self.turn}"
        if not base.with_suffix(".request").exists():
            return
        try:
            pipe, start, pixels, width, height = panel(device, pipes, table_offset, brightness)
            if self.turn == 2 and device.registers.programmed.get(pipe) is self.before_restart.get(pipe):
                raise ValueError("no new flip after stop")
            save(base.with_suffix(".png"), pixels, width * 4, width, height)
            result = f"pipe {pipe:x}, live GGTT {start:x}"
        except (ValueError, OSError) as error:
            result = f"FAIL {error}"
        temp = base.with_suffix(".tmp")
        temp.write_text(result)
        temp.replace(base.with_suffix(".result"))
        self.turn += 1
