# SPDX-License-Identifier: MIT
"""Compile the shared PE32+ software renderer for Windows ARM64."""
import re
import subprocess

EXPORTS = """
GetDC GetWindowDC ReleaseDC FillRect FrameRect InvertRect GetSysColorBrush
DrawTextA DrawTextW DrawTextExW wxe_dc_present wxe_gdi_destroy wxe_gdi_hooks
PlayEnhMetaFile PlayEnhMetaFileRecord EnumEnhMetaFile
CreateEnhMetaFileW GetEnhMetaFileW SetEnhMetaFileBits
CloseEnhMetaFile CopyEnhMetaFileW DeleteEnhMetaFile GetEnhMetaFileBits GetEnhMetaFileHeader
EnumFontFamiliesExW ExtSelectClipRgn GdiComment PolyPolygon SetPolyFillMode
wxe_resource_bitmap wxe_checkbox_bitmap wxe_bitmap_pixels wxe_dc_begin wxe_dc_end wxe_dc_pixels wxe_dc_valid wxe_meta_extend
CreateCompatibleDC CreateDCW CreateDCA DeleteDC SaveDC RestoreDC GdiFlush
StartDocW StartPage EndPage EndDoc AbortDoc
GetDeviceCaps GetStockObject GetObjectType GetObjectW GetObjectA
SelectObject GetCurrentObject DeleteObject
CreateCompatibleBitmap CreateBitmap CreateBitmapIndirect CreateDIBitmap
CreateDIBSection GetDIBits SetDIBits StretchDIBits SetDIBitsToDevice
GetDIBColorTable SetDIBColorTable GetBitmapBits GetBitmapDimensionEx SetBitmapDimensionEx
BitBlt PatBlt StretchBlt AlphaBlend GetStretchBltMode SetStretchBltMode
GetPixel SetPixel SetPixelV GetNearestColor
CreateSolidBrush CreateHatchBrush CreatePatternBrush CreateBrushIndirect CreateDIBPatternBrushPt
CreatePen CreatePenIndirect GetDCPenColor SetDCPenColor GetDCBrushColor SetDCBrushColor
GetBrushOrgEx SetBrushOrgEx GetROP2 SetROP2
GetCurrentPositionEx MoveToEx LineTo Rectangle RoundRect Ellipse Polygon Polyline
CreateFontA CreateFontW CreateFontIndirectW CreateFontIndirectA
GetTextFaceW GetTextFaceA TextOutA TextOutW GetTextExtentPoint32A GetTextExtentPoint32W
GetTextMetricsW GetTextMetricsA GetTextAlign SetTextAlign GetTextColor SetTextColor
SetBkColor GetBkColor SetBkMode GetBkMode
CreateRectRgn CreateRectRgnIndirect SetRectRgn GetRgnBox CombineRgn OffsetRgn
PtInRegion RectInRegion EqualRgn GetRegionData GetClipBox GetClipRgn
SelectClipRgn IntersectClipRect ExcludeClipRect PtVisible RectVisible
GetMapMode SetMapMode SetViewportOrgEx GetViewportOrgEx SetWindowOrgEx GetWindowOrgEx
GetViewportExtEx GetWindowExtEx SetViewportExtEx SetWindowExtEx LPtoDP DPtoLP
GetGraphicsMode SetGraphicsMode SetWorldTransform GetWorldTransform ModifyWorldTransform
""".split()


def build_gdi(work, src, cc):
    """Emit work/gdi.obj and return the export string expected by dll()."""
    version = re.search(r'clang version (\d+)', subprocess.check_output(
        [cc[0], '--version'], text=True))[1]
    glyphs = (src.parents[1] / 'kernel/src/graphics/font_8x16.bin').read_bytes()
    if len(glyphs) != 95 * 16:
        raise ValueError('Unexpected 8x16 font size')
    (work / 'font.h').write_text('static const unsigned char glyphs[] = {' +
                                 ','.join(map(str, glyphs)) + '};')

    # Internalize before code generation, as in build-wxe-user.py. This
    # excludes unrelated display management, layered windows and WGL.
    units = []
    for name in ('win32/dib_mirror', 'win32/text_cache',
                 'win32/metafile/file', 'win32/metafile/record', 'win32/metafile/play', 'arm64/gdi_bind'):
        obj = work / ('gdi-' + name.rsplit('/', 1)[-1] + '.bc')
        options = ['-D__declspec(x)=']
        if name == 'arm64/gdi_bind':
            options += ['-I', src / 'arm64/gdi_include', '-I', work]
        if name in ('win32/metafile/record', 'win32/metafile/play'):
            options += ['-D__builtin_ia32_pause()=__asm__ volatile ("yield")']
        if name == 'win32/metafile/file':
            options += ['-Wno-unused-value']
        subprocess.run([*cc, '-emit-llvm', *options, src / (name + '.c'), '-o', obj], check=True)
        units.append(obj)
    linked, reduced = work / 'gdi-all.bc', work / 'gdi-selected.bc'
    subprocess.run(['llvm-link-' + version, *units, '-o', linked], check=True)
    subprocess.run(['opt-' + version, '-passes=internalize,globaldce',
                    '-internalize-public-api-list=' + ','.join(EXPORTS), linked, '-o', reduced], check=True)
    subprocess.run([*cc, reduced, '-o', work / 'gdi.obj'], check=True)
    return ' '.join(EXPORTS)
