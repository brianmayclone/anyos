# SPDX-License-Identifier: MIT
"""Compile the shared flat GDI+ API for ARM64."""
import re
import routes


def build(work, src, cc, run):
    jpeg(work, src, run)
    manifest = routes.table(src)
    exports = sorted(set(re.findall(r'^gdiplus\.dll!(Gdip\w+)=', manifest, re.M)))
    exports.extend(['GdipAddPathString', 'GdipAddPathStringI'])
    exports.extend(['GdipNewPrivateFontCollection', 'GdipDeletePrivateFontCollection',
                    'GdipGetFontCollectionFamilyCount', 'GdipGetFontCollectionFamilyList',
                    'GdipPrivateAddFontFile', 'GdipPrivateAddMemoryFont'])
    win = src / 'win32'
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    units = []
    zlib = src.parent.parent / 'third_party/libgit2/deps/zlib'
    codecs = [zlib / (name + '.c') for name in
              ('inflate', 'inftrees', 'inffast', 'crc32', 'adler32', 'zutil', 'deflate', 'trees')]
    for path in [src / 'arm64/private_fonts.c', src / 'arm64/path_text.c', win / 'stream.c', win / 'png.c', *codecs, *sorted(win.glob('gdiplus*.c')), *sorted((win / 'gdiplus').glob('*.c'))]:
        obj = work / ('plus-' + path.stem + '.bc')
        options = ['-DZ_SOLO='] if path in codecs else []
        if path.name in ('gdiplus.c', 'codecs.c'):
            options.append('-DWXE_JPEG')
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


def jpeg(work, src, run):
    folder = work / 'jpeg'
    folder.mkdir(exist_ok=True)
    for name in ('ttf.rs', 'variation.rs', 'cff.rs'):
        (folder / name).symlink_to((src.parent / 'libfont/src' / name).resolve())
    (folder / 'glyphs.rs').symlink_to((src / 'arm64/glyphs.rs').resolve())
    lib = src.parent / 'libimage/src'
    for name in ('jpeg.rs', 'jpeg', 'jpeg_tables.rs', 'types.rs',
                 'gif.rs', 'lzw.rs', 'tiff.rs', 'deflate.rs'):
        (folder / name).symlink_to((lib / name).resolve())
    (folder / 'lib.rs').write_bytes((src / 'arm64/jpeg.rs').read_bytes())
    manifest = folder / 'Cargo.toml'
    manifest.write_text("""[package]
name = "wxe_jpeg"
version = "0.1.0"
edition = "2021"
[features]
host = []
[lib]
path = "lib.rs"
crate-type = ["staticlib"]
[profile.release]
panic = "abort"
lto = true
codegen-units = 1
[workspace]
""")
    target = 'aarch64-pc-windows-msvc'
    run('cargo', 'build', '--offline', '--quiet', '-j1', '--manifest-path', manifest,
        '--target-dir', folder, '--target', target, '-Zbuild-std=core,alloc', '--release')
    (folder / target / 'release/wxe_jpeg.lib').replace(work / 'wxe_jpeg.lib')
