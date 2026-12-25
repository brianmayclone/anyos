#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf '%s\n' 'LIBRARY kernel32.dll' EXPORTS ExitProcess GetTempPathW GetTempFileNameW DeleteFileW >"$work/kernel32.def"
printf '%s\n' 'LIBRARY gdi32.dll' EXPORTS CreateDIBSection DeleteObject GetObjectA CreateCompatibleDC DeleteDC SelectObject SetPixel GetPixel SetTextColor GetTextColor >"$work/gdi32.def"
printf '%s\n' 'LIBRARY ole32.dll' EXPORTS CreateStreamOnHGlobal >"$work/ole32.def"
printf '%s\n' 'LIBRARY gdiplus.dll' EXPORTS GdipSaveImageToFile GdipLoadImageFromFile GdipGetImageEncodersSize GdipGetImageEncoders GdipSaveImageToStream GdipLoadImageFromStream \
    GdipCreateBitmapFromHBITMAP GdipCreateHBITMAPFromBitmap GdipBitmapGetPixel GdiplusStartup GdiplusShutdown GdipCreateBitmapFromScan0 \
    GdipGetImageGraphicsContext GdipCreateFromHDC GdipGetDC GdipReleaseDC GdipCreateSolidFill GdipFillRectangleI GdipSetCompositingQuality \
    GdipSetPixelOffsetMode GdipSetSmoothingMode GdipGetSmoothingMode GdipSetCompositingMode GdipSetInterpolationMode \
    GdipBitmapLockBits GdipBitmapUnlockBits GdipBitmapSetPixel GdipGetImagePixelFormat GdipGetImageDimension \
    GdipCreateImageAttributes GdipDisposeImageAttributes GdipSetImageAttributesColorMatrix GdipSetImageAttributesColorKeys \
    GdipGetImageType GdipDrawImageI GdipDrawImageRectRectI GdipDrawImageRectRect GdipDrawImageRect \
    GdipFillEllipseI GdipDrawImageRectI GdipGetCompositingQuality GdipDeleteBrush GdipDeleteGraphics GdipDisposeImage >"$work/gdiplus.def"
for dll in kernel32 gdiplus gdi32 ole32; do
    llvm-dlltool -m i386:x86-64 -d "$work/$dll.def" -l "$work/$dll.lib"
done
clang --target=x86_64-pc-windows-msvc -Os -ffreestanding -fno-stack-protector -Wall -Wextra -Werror \
    -c "$(dirname "$0")/windows_gdip_quality.c" -o "$work/quality.obj"
lld-link /machine:x64 /nodefaultlib /entry:mainCRTStartup /subsystem:console \
    /out:"$1" "$work/quality.obj" "$work/kernel32.lib" "$work/ole32.lib" "$work/gdi32.lib" "$work/gdiplus.lib"
