"""Exercise the Android-target ELF on an x86-64 Linux host, without a desktop."""
import struct
import subprocess
import sys


def event(kind, x=0, y=0):
    return struct.pack("<iii", kind, x, y)


def test(path):
    tick = event(1)
    stream = (
        tick + tick
        + event(3) + tick + event(4, 58, 90) + event(2) + tick
        + event(4, 60, 91) + event(5, 60, 91) + tick
        + event(4, 0, 0) + tick + event(6) + tick
    )
    output = subprocess.run(
        [path], input=stream, stdout=subprocess.PIPE, timeout=5, check=True
    ).stdout
    size = 256 * 160 * 4
    frames = [output[i:i+size] for i in range(0, len(output), size)]
    assert len(output) == 5 * size, "focus loss and close must suppress redraws"
    assert frames[0] != frames[1], "the planet must move"
    # Focus loss suppresses input. The first valid hit fills one indicator.
    slot = (10 * 256 + 15) * 4
    bars = [struct.unpack_from("<I", frame, slot)[0] for frame in frames]
    assert bars == [0xff544033] * 3 + [0xff81ffd2, 0xff544033], bars
    print("PASS motion, focus, resume, hit, miss and close")


if __name__ == "__main__":
    test(sys.argv[1])
