"""Run under Python 3.10+ in LXE and on Linux, without third-party modules."""
import os


def check():
    source, writer = os.pipe()
    reader, target = os.pipe()
    try:
        # Either descriptor should be sufficient for a nonblocking transfer.
        os.set_blocking(target, False)
        try:
            os.splice(source, target, 1)
        except BlockingIOError:
            pass
        else:
            raise RuntimeError("empty input did not report EAGAIN")
        os.set_blocking(target, True)
        for size in (1, 1000, 4096, 4017, 119):
            data = bytes(n % 251 for n in range(size))
            if os.write(writer, data) != size:
                raise RuntimeError("short write to empty pipe")
            copied = bytearray()
            while len(copied) < size:
                count = os.splice(source, target, 997)
                if count <= 0 or count > 997:
                    raise RuntimeError("wrong prefix size")
                copied.extend(os.read(reader, count))
            if copied != data:
                raise RuntimeError("wrong payload")
        os.close(writer)
        writer = None
        if os.splice(source, target, 1) != 0:
            raise RuntimeError("missing EOF")
    finally:
        for fd in (source, writer, reader, target):
            if fd is not None:
                os.close(fd)


if __name__ == "__main__":
    check()
    print("PY_SPLICE_OK")
