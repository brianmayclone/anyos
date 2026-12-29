# Repeated Direct3D 11 uploads (#2436)

The [probe](windows_d3d11_upload.c) reuses one 2 MiB dynamic vertex buffer.
Each batch maps it four times with `D3D11_MAP_WRITE_DISCARD`, fills it with a
different pattern and copies it to a separate staging buffer after each unmap.
Only then does it read all four staging buffers and compare every byte with
the corresponding source. This checks that later writes preserve earlier
copies. The pattern depends on both the transfer number and word offset.

## Reproduction

```sh
for pair in i686:32 x86_64:64; do
    "${pair%:*}-w64-mingw32-gcc-posix" -O2 -fno-builtin-memcpy -static -s \
        -Wall -Wextra -Werror -o "upload${pair#*:}.exe" \
        tests/graphics/windows_d3d11_upload.c -ld3d11
done
```

Put both programs in the guest under `C:\t`. Run `wxe setup`, then
`wxe run c:/t/upload32.exe` and `wxe run c:/t/upload64.exe` with the
default provider. Each process must print `UPLOAD PASS` for its width and
exit with 0. Exit 1 indicates an API failure, 2 a timer error and 3 a
byte mismatch.

## Software guests, 29 December 2026

Both private overlays used base `22acbee0c433` (0.6.7900) and the
[published WXE files](wxe-venus-wakeup.md) from `3c4ba1bc25`.
Readback verified eight DLLs, three ID files and the following executables
on each disk.

| File | SHA-256 |
| --- | --- |
| upload32.exe | `4ea33e3dd0517800db71be5fd7fb4fcfc6e3281caa5ddbfc02c312da78b2d98c` |
| upload64.exe | `ffa80911a4258d8dfdcd18e0b232ad7f40ecd4833a02af3705f29a47a2b16f85` |

All four processes verified 32 transfers each (64 MiB per process).
The guest counter ran at 10 MHz. Each cell below sums the 32 intervals
around `memcpy` in a single process, excluding map, unmap, resource copies
and readback.

| Configuration | PE32 ticks | PE32+ ticks |
| --- | ---: | ---: |
| Venus on llvmpipe | 139904 | 195516 |
| VGA | 20015 | 14965 |

Both widths loaded `wxe-d3d11.dll`. The SysWOW64 and System32 links
pointed to `d3d11_32.dll` and `d3d11.dll` respectively. Both PE32 processes
reported error 126 for the optional SysWOW64 card DLL and loaded
`wxe-vulkan.dll` linked to `vulkan_32.dll`. PE32+ loaded the System32
card DLL linked to `vulkan_card.dll` and, on VGA only, the fallback linked
to `vulkan.dll`. All five link targets matched the staged hashes.

These single observations include scheduling and timer overhead. The test
does not inspect the host mapping policy, identify where the buffer was
allocated or measure physical GPU throughput. The write-combining and
game performance questions remain open.
