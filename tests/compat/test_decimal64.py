#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare the DECIMAL functions of WXE on the host with Python's decimal."""
import ctypes as c
import random
import subprocess
import tempfile
from decimal import Context, Decimal, ROUND_DOWN, ROUND_FLOOR, ROUND_HALF_EVEN
from pathlib import Path

SOURCE = Path(__file__).resolve().parents[2] / "libs/libwxecore/win32/decimal64.c"
WIDE = Context(prec=200, rounding=ROUND_HALF_EVEN)
OVERFLOW, BY_ZERO = 0x8002000A, 0x80020012


class Dec(c.Structure):
    _fields_ = [("reserved", c.c_uint16), ("scale", c.c_uint8), ("sign", c.c_uint8), ("high", c.c_uint32), ("low", c.c_uint64)]

    @classmethod
    def of(cls, number, scale, negative=False):
        return cls(0, scale, 0x80 if negative else 0, number >> 64, number & (1 << 64) - 1)

    def value(self):
        return Decimal((int(self.sign != 0), tuple(map(int, str(self.high << 64 | self.low))), -self.scale))


def fit(x, most=28):
    """The value in at most 96 bits with as many places as possible, or None."""
    for places in range(min(most, max(0, -x.as_tuple().exponent)), -1, -1):
        r = x.quantize(Decimal(1).scaleb(-places), context=WIDE)
        if abs(int(r.scaleb(places, context=WIDE))) < 1 << 96:
            return r
    return None


def main():
    random.seed(570)
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "decimal.so"
        subprocess.run(["cc", "-O2", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror", "-DWXE_HOST_TEST", SOURCE, "-o", out], check=True)
        lib = c.CDLL(str(out))
        for n in ("Add", "Sub", "Mul", "Div", "Cmp", "Round", "Fix", "Int", "FromR8", "FromR4"):
            getattr(lib, "VarDec" + n).restype = c.c_uint32

        def number():
            bits = random.choice((0, 1, 8, 31, 32, 33, 63, 64, 65, 95, 96))
            n = random.getrandbits(bits) if bits else 0
            if random.random() < .2:
                n = min(10 ** random.randrange(29) * random.randrange(1, 9), (1 << 96) - 1)
            if random.random() < .05:
                n = (1 << 96) - 1
            return Dec.of(n, random.randrange(29), random.random() < .5)

        for i in range(60000):
            a, b, r = number(), number(), Dec()
            x, y = a.value(), b.value()
            for name, exact in (("Add", WIDE.add(x, y)), ("Sub", WIDE.subtract(x, y)), ("Mul", WIDE.multiply(x, y))):
                status, want = getattr(lib, "VarDec" + name)(c.byref(a), c.byref(b), c.byref(r)), fit(exact)
                assert status == (OVERFLOW if want is None else 0), (name, x, y, hex(status))
                assert want is None or r.value() == want, (name, x, y, r.value(), want)
            status = lib.VarDecDiv(c.byref(a), c.byref(b), c.byref(r))
            if not y:
                assert status == BY_ZERO
            else:
                want = fit(WIDE.divide(x, y))
                assert status == (OVERFLOW if want is None else 0), ("Div", x, y, hex(status))
                assert want is None or r.value() == want, ("Div", x, y, r.value(), want)
            assert lib.VarDecCmp(c.byref(a), c.byref(b)) == (x > y) - (x < y) + 1, (x, y)
            places = random.randrange(29)
            assert not lib.VarDecRound(c.byref(a), places, c.byref(r))
            assert r.value() == x.quantize(Decimal(1).scaleb(-min(places, a.scale)), context=WIDE), (x, places, r.value())
            for name, mode in (("Fix", ROUND_DOWN), ("Int", ROUND_FLOOR)):
                assert not getattr(lib, "VarDec" + name)(c.byref(a), c.byref(r)) and not r.scale
                assert r.value() == x.to_integral_value(mode), (name, x, r.value())
            value = c.c_double()
            lib.VarR8FromDec(c.byref(a), c.byref(value))
            assert abs(value.value - float(x)) <= abs(float(x)) * 1e-15, (x, value.value)
            whole = c.c_int64()
            status = lib.VarI8FromDec(c.byref(a), c.byref(whole)) & 0xFFFFFFFF
            want = int(x.to_integral_value(ROUND_HALF_EVEN))
            assert (status, whole.value) == (0, want) if -(1 << 63) <= want < 1 << 63 else status == OVERFLOW, (x, want)
        for i in range(60000):
            v = random.choice((random.uniform(-10, 10), random.uniform(-1e20, 1e20), round(random.uniform(-1e6, 1e6), random.randrange(6)), random.uniform(-1, 1) * 1e-10))
            assert not lib.VarDecFromR8(c.c_double(v), c.byref(r))
            assert abs(r.value() - Decimal(v)) <= max(abs(Decimal(v)) * Decimal("5.1e-15"), Decimal("1e-28")), (v, r.value())
            if abs(v) < 1e6 and v == round(v, 5):
                assert r.value() == Decimal(repr(v)), (v, r.value())
        # Trailing zeros of an exact quotient stay, others go.
        for a, b, text in ((Dec.of(100, 2), Dec.of(2, 0), "0.50"), (Dec.of(10, 1), Dec.of(8, 0), "0.125"), (Dec.of(1, 0), Dec.of(3, 0), "0." + "3" * 28)):
            assert not lib.VarDecDiv(c.byref(a), c.byref(b), c.byref(r)) and str(r.value()) == text, (text, r.value())
        assert lib.VarDecFromR8(c.c_double(1e29), c.byref(r)) == OVERFLOW and lib.VarDecFromR8(c.c_double(float("nan")), c.byref(r)) == OVERFLOW
    print("decimal: ok")


if __name__ == "__main__":
    main()
