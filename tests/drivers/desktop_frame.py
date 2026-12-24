"""For the modelled cards: is the picture on the screen the one that the
compositor has finished in its memory? The place of that comes from the last
copy between the two."""
import struct


def compare(screen, stride, width, height, copy, load):
    """`copy`: address in the finished frame, bytes from the start of the screen"""
    if copy is None:
        return print("desktop: nothing copied by the card")
    source, place = copy
    y, x = divmod(place, stride)
    start = source - y * width * 4 - x
    wrong, first = 0, None
    for row in range(height):
        wanted = struct.unpack(f"<{width}I", load(start + row * width * 4, width * 4))
        seen = struct.unpack_from(f"<{width}I", screen, row * stride)
        if wanted != seen:
            bad = [i for i in range(width) if (wanted[i] ^ seen[i]) & 0xFFFFFF]
            wrong += len(bad)
            if bad and first is None:
                first = (bad[0], row)
    return print(f"desktop: {wrong} of {width * height} pixels differ from the finished frame"
                 + (f", first at {first}" if first else ""), flush=True)
