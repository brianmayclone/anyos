"""Read-only check of the exFAT partition in an image: chains, bitmap, entry checksums."""
import struct
import sys

f = open(sys.argv[1], 'rb')


def at(o, n):
    f.seek(o)
    return f.read(n)


start = None
for i in range(128):
    e = at(1024 + i * 128, 128)
    if e[:16] != bytes(16):
        lba = struct.unpack_from('<Q', e, 32)[0]
        if at(lba * 512 + 3, 8) == b'EXFAT   ':
            start = lba * 512
            break
assert start is not None, 'no exFAT partition'
b = at(start, 512)
fat_off, fat_len, heap, clusters, root = struct.unpack_from('<IIIII', b, 80)
sec = 1 << b[108]
size = sec << b[109]
fat = struct.unpack('<%dI' % (clusters + 2), at(start + fat_off * sec, (clusters + 2) * 4))
used, bad, files, dirs = {}, [], 0, 0


def chain(first, count, name, contiguous):
    out, c = [], first
    while True:
        if not 2 <= c < clusters + 2:
            bad.append('%s: cluster %d outside, %d of %s' % (name, c, len(out), count))
            return out
        if c in used:
            bad.append('%s: cluster %d also in %s' % (name, c, used[c]))
            return out
        used[c] = name
        out.append(c)
        if count is not None and len(out) == count:
            return out
        c = c + 1 if contiguous else fat[c]
        if count is None and c >= 0xfffffff8:
            return out


def data(cs):
    return b''.join(at(start + heap * sec + (c - 2) * size, size) for c in cs)


bitmap = None


def walk(cs, path):
    global bitmap, files, dirs
    d, i = data(cs), 0
    while i < len(d) and d[i]:
        t = d[i]
        if t == 0x81:
            c, n = struct.unpack_from('<IQ', d, i + 20)
            bitmap = data(chain(c, -(-n // size), 'bitmap', False))
        elif t == 0x82:
            c, n = struct.unpack_from('<IQ', d, i + 20)
            chain(c, -(-n // size), 'upcase', False)
        elif t == 0x85:
            n = d[i + 1] + 1
            s = d[i:i + n * 32]
            k = 0
            for j, x in enumerate(s):
                if j not in (2, 3):
                    k = ((k >> 1 | (k & 1) << 15) + x) & 0xffff
            st = s[32:64]
            name = b''.join(s[j + 2:j + 32] for j in range(64, len(s), 32) if s[j] == 0xc1).decode('utf-16le')[:st[3]]
            full = path + '/' + name
            if k != struct.unpack_from('<H', s, 2)[0] or st[0] != 0xc0:
                bad.append(full + ': entry set damaged')
            else:
                c, n_bytes = struct.unpack_from('<IQ', st, 20)
                folder = s[4] & 0x10
                files += not folder
                dirs += bool(folder)
                if n_bytes:
                    # The last cluster of a chain must also end it.
                    got = chain(c, -(-n_bytes // size), full, st[1] & 2)
                    if folder:
                        walk(got, full)
            i += (n - 1) * 32
        i += 32


walk(chain(root, None, 'root', False), '')
free = [c for c in used if not bitmap[(c - 2) >> 3] >> ((c - 2) & 7) & 1]
marked = sum(bin(x).count('1') for x in bitmap[:clusters // 8])
if free:
    bad.append('%d used clusters are marked free, first %d in %s' % (len(free), free[0], used[free[0]]))
print('EXFAT %s: files %d folders %d, clusters used %d, marked without use %d, errors %d' % (
    'ok' if not bad else 'BAD', files, dirs, len(used), marked - len(used), len(bad)))
for x in bad[:8]:
    print('EXFAT   ' + x)
