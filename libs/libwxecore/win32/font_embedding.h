// SPDX-License-Identifier: MIT
// Values of T2EMBED.DLL and FONTSUB.DLL.
#pragma once
enum { E_NONE = 0, E_API_NOTIMPL = 1, E_HDCINVALID = 6, E_NOTATRUETYPEFONT = 0xa, E_FACENAMEINVALID = 0x113, E_PERMISSIONSINVALID = 0x117, E_PBENABLEDINVALID = 0x118 };
enum { EMBED_PREVIEWPRINT = 1, EMBED_EDITABLE, EMBED_INSTALLABLE, EMBED_NOEMBEDDING };
enum { TTFCFP_FLAGS_SUBSET = 1, TTFCFP_FLAGS_TTC = 4, TTFCFP_FLAGS_GLYPHLIST = 8 };
enum { ERR_GENERIC = 1000, ERR_MEM = 1005 };
typedef void *(*PackageAlloc)(size_t);
typedef void *(*PackageRealloc)(void *, size_t);
typedef void (*PackageFree)(void *);
__declspec(dllexport) int TTGetEmbeddingType(Handle dc, u32 *type);
__declspec(dllexport) u32 CreateFontPackage(const u8 *source, u32 bytes, u8 **out, u32 *room, u32 *written, u16 flags, u16 face, u16 format,
                             u16 language, u16 platform, u16 encoding, const u16 *list, u16 listed, PackageAlloc allocate,
                             PackageRealloc reallocate, PackageFree release, void *reserved);
