#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Compares the structure sizes in drivers/nt/wddm/user.rs with Microsoft's headers (#3105).
#   git clone https://github.com/microsoft/libdxg FOLDER    # MIT, checked with 5c28ebb4
#   tests/drivers/nt/wddm_sizes.sh FOLDER
# Needs clang. The headers want windows.h, so the few types they use are below.
set -euo pipefail
headers=$(realpath "$1")/include
table=$(realpath "${2:-$(dirname "$0")/../../../drivers/nt/wddm/user.rs}")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat >"$work/windows.h" <<'H'
#pragma once
#include <stdint.h>
#include <stddef.h>
#define WINAPI_FAMILY_PARTITION(x) 1
#define WINAPI_PARTITION_DESKTOP 1
#define APIENTRY __stdcall
#define NTAPI __stdcall
#define WINAPI __stdcall
#define CALLBACK __stdcall
#define CONST const
#define IN
#define OUT
#define OPTIONAL
#define EXTERN_C extern
#define VOID void
#define FAR
#define DECLSPEC_ALIGN(x) __declspec(align(x))
#define C_ASSERT(e) _Static_assert(e,#e)
#define MAX_PATH 260
#define DEFINE_GUID(...)
typedef int INT,BOOL,LONG,INT32,NTSTATUS,HRESULT; typedef unsigned UINT,ULONG,DWORD,UINT32,ULONG32,DWORD32,COLORREF;
typedef short SHORT,INT16; typedef unsigned short USHORT,WORD,UINT16; typedef uint16_t WCHAR; typedef char CHAR; typedef signed char INT8; typedef unsigned char BYTE,UCHAR,UINT8,BOOLEAN;
typedef long long LONGLONG,INT64,LONG64; typedef unsigned long long ULONGLONG,UINT64,ULONG64,DWORD64,DWORDLONG; typedef float FLOAT;
typedef uintptr_t UINT_PTR,ULONG_PTR,DWORD_PTR,SIZE_T; typedef intptr_t INT_PTR,LONG_PTR,SSIZE_T;
typedef void *PVOID,*LPVOID,*HANDLE,*HWND,*HDC,*HBITMAP,*HMONITOR,*HINSTANCE,*HMODULE; typedef const void*LPCVOID;
typedef HANDLE*PHANDLE,*LPHANDLE; typedef UINT*PUINT; typedef ULONG*PULONG; typedef DWORD*PDWORD; typedef BYTE*PBYTE; typedef UCHAR*PUCHAR; typedef BOOL*PBOOL; typedef BOOLEAN*PBOOLEAN; typedef WCHAR*PWSTR,*LPWSTR,*PWCHAR; typedef const WCHAR*PCWSTR,*LPCWSTR; typedef CHAR*PSTR,*LPSTR; typedef const CHAR*PCSTR; typedef SIZE_T*PSIZE_T; typedef UINT64*PUINT64; typedef ULONGLONG*PULONGLONG; typedef ULONG ACCESS_MASK;
typedef struct{DWORD LowPart;LONG HighPart;}LUID,*PLUID; typedef struct{unsigned a;unsigned short b,c;unsigned char d[8];}GUID,*PGUID;
typedef union _LARGE_INTEGER{struct{DWORD LowPart;LONG HighPart;};struct{DWORD LowPart;LONG HighPart;}u;LONGLONG QuadPart;}LARGE_INTEGER,*PLARGE_INTEGER;
typedef union _ULARGE_INTEGER{struct{DWORD LowPart,HighPart;};struct{DWORD LowPart,HighPart;}u;ULONGLONG QuadPart;}ULARGE_INTEGER;
typedef struct tagRECT{LONG left,top,right,bottom;}RECT,*PRECT,*LPRECT; typedef struct tagPOINT{LONG x,y;}POINT,*PPOINT; typedef struct{LONG cx,cy;}SIZE; typedef struct{BYTE peRed,peGreen,peBlue,peFlags;}PALETTEENTRY;
typedef struct{USHORT Length,MaximumLength;PWSTR Buffer;}UNICODE_STRING,*PUNICODE_STRING;
#define DECLARE_HANDLE(n) typedef struct n##__ *n
typedef RECT RECTL,*PRECTL; typedef POINT POINTL;
typedef struct{UINT a;}D3DKMT_DISPLAYPORT_OPERATION_HEADER;
H
# Notes for Microsoft's code checker, which mean nothing here.
grep -rhoE '\b_(In|Out|Inout|Outptr|Field|Check|Null|Success|Function|IRQL|When)[A-Za-z_]*_\b *\(?' "$headers" | tr -d ' ' | sort -u |
    sed -E 's/^(.*)\($/#define \1(...)/; t; s/^/#define /' >>"$work/windows.h"
grep -rhoE '#include <[^>]+>' "$headers" | sed -E 's/.*<(.*)>/\1/' | sort -u | while read -r name; do
    [[ $name == dxg/* || $name == windows.h || -e $work/$name ]] && continue
    mkdir -p "$(dirname "$work/$name")"
    echo '#include <windows.h>' >"$work/$name"
done
{
    printf '#include <windows.h>\n#include <dxg/d3dkmthk.h>\n#ifdef _M_IX86\n#define SIZE(w, n) n\n#else\n#define SIZE(w, n) w\n#endif\n'
    # Each function takes the structure of its name in capitals. Those that Direct3D
    # hands on to the driver as they are begin with D3DDDI_.
    sed -nE 's/^ *[A-Za-z0-9]+ = "D3DKMT([A-Za-z0-9]+)", ([0-9]+), ([0-9]+);$/\1 \2 \3/p' "$table" | while read -r name wide narrow; do
        kind=D3DKMT
        case $name in MakeResident | DestroyPagingQueue | MapGpuVirtualAddress | ReserveGpuVirtualAddress) kind=D3DDDI ;; esac
        echo "_Static_assert(sizeof(${kind}_${name^^}) == SIZE($wide, $narrow), \"$name\");"
    done
} >"$work/sizes.c"
count=$(grep -c _Static_assert "$work/sizes.c")
for machine in x86_64 i686; do
    clang --target=$machine-pc-windows-msvc -fms-extensions -w -fsyntax-only -I"$work" -I"$headers" "$work/sizes.c"
done
echo "$count structures match in both widths"
