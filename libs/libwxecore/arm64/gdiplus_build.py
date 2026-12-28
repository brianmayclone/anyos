# SPDX-License-Identifier: MIT
"""Compile the shared flat GDI+ API for ARM64."""
import re
import routes


def build(work, src, cc, run):
    manifest = routes.table(src)
    exports = sorted(set(re.findall(r'^gdiplus\.dll!(Gdip\w+)=', manifest, re.M)))
    win = src / 'win32'
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    units = []
    zlib = src.parent.parent / 'third_party/libgit2/deps/zlib'
    codecs = [zlib / (name + '.c') for name in
              ('inflate', 'inftrees', 'inffast', 'crc32', 'adler32', 'zutil', 'deflate', 'trees')]
    for path in [win / 'stream.c', win / 'png.c', *codecs, *sorted(win.glob('gdiplus*.c')), *sorted((win / 'gdiplus').glob('*.c'))]:
        obj = work / ('plus-' + path.stem + '.bc')
        options = ['-DZ_SOLO='] if path in codecs else []
        if path.name == 'image_draw.c':
            options.append('-DWXE_EMFPLUS_PLAYBACK')
        if path.name == 'stream.c':
            # Select the 64-bit LocalAlloc path in the shared stream implementation.
            options.append('-D_M_X64=100')
        run(*cc, *options, '-emit-llvm', '-D__declspec(x)=', '-D__builtin_ia32_pause()=__asm__ volatile ("yield")',
            '-I', win, path, '-o', obj)
        units.append(obj)
    run('llvm-link-' + version, *units, '-o', work / 'plus-all.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(exports), work / 'plus-all.bc', '-o', work / 'plus.bc')
    run(*cc, work / 'plus.bc', '-o', work / 'gdiplus.obj')
    return ' '.join(exports)
