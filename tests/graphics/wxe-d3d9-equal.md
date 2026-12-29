# Direct3D 9 depth equality across vertex shaders (#2398)

Build the [PE32 probe](../compat/windows_d3d9_equal32.c) from the repository root.

```sh
i686-w64-mingw32-gcc-posix -Os -static -s -Wall -Wextra -Werror -o equal.exe tests/compat/windows_d3d9_equal32.c -ld3d9
```

Place the executable at `C:\t\equal.exe` in a private VirGL guest with the
Nine provider installed. Leave `WXE_D3D9_PROVIDER` unset. Run `wxe setup`
and then `wxe run c:/t/equal.exe`. Check for the PE32 load of
`wxe-d3d9.dll`, the complete `EQUAL PASS` message and process exit 0.

Two VS 2.0 programs use the same four dot products for position and
different colour instructions. At each of 16 translations the first
program writes red and records depth in D24S8. The probe reads the
128 × 128 X8R8G8B8 target and checks that the red area moves right.
The second program uses `D3DCMP_EQUAL` with depth writes disabled.
Changing the depth offset by −0.02 and then +0.02 must leave every red
pixel unchanged. Restoring the original offset must turn the entire
red area green. Each readback also checks the black background.

## Software VirGL, 29 December 2026

On base `22acbee0c433` (0.6.7900) with host llvmpipe and the
[WXE packages](wxe-venus-wakeup.md) from `3c4ba1bc25`, the probe
passed all 16 positions and both controls at each position. The sum of
the initial red pixel counts was 69,482. The executable exited with 0.
The earlier run lost the start of its success message in the serial
log. The final probe uses debug output and also checks the centroid.

The guest disk contained the following files, verified by SHA-256.
After setup, `SysWOW64/wxe-d3d9.dll` linked to `/System/share/wxe/d3d9.dll`.

| File | SHA-256 |
| --- | --- |
| equal.exe | `575d35db332ace18b32ea7fddb31e2611f9fce3aff89fa50f4131252e3adae10` |
| d3d9.dll | `d26d16e228057e32db3a64a79b298b1ee576d30e097fe6f0da74c5d7afd70403` |
| d3d9.id | `57f74172a309f623461372ae30af9b2c11220b59f9bf3532bb11062dc96e6368` |

This checks render-target contents before presentation. It does not
compare patched and unpatched builds, reproduce a game scene, measure
frame rate or establish behaviour on a physical GPU.
