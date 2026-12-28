# SPDX-License-Identifier: MIT
"""Compile the shared flat GDI+ API for ARM64."""
import re


def build(work, src, cc, run):
    manifest = (src / 'src/rootfs.rs').read_text()
    # The in-memory renderer uses the same DC and bitmap handles as GDI32.
    # Image streams, codecs and metafile playback need additional backends.
    names = re.findall(r'^gdiplus\.dll!(Gdip\w+)=', manifest, re.M)
    exports = sorted({name for name in names if not re.search(
        r'Metafile|From(File|Stream|Resource)|SaveImage|GetImageEncoder', name)})
    win = src / 'win32'
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    units = []
    for path in [*sorted(win.glob('gdiplus*.c')), *sorted((win / 'gdiplus').glob('*.c'))]:
        obj = work / ('plus-' + path.stem + '.bc')
        run(*cc, '-emit-llvm', '-D__declspec(x)=', '-D__builtin_ia32_pause()=__asm__ volatile ("yield")',
            '-I', win, path, '-o', obj)
        units.append(obj)
    run('llvm-link-' + version, *units, '-o', work / 'plus-all.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(exports), work / 'plus-all.bc', '-o', work / 'plus.bc')
    run(*cc, work / 'plus.bc', '-o', work / 'gdiplus.obj')
    return ' '.join(exports)
