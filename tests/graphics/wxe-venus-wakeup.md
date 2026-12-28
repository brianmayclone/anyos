# WXE Venus wake-up probe (#2466)

The PE32+ probe used to retry with the CPU provider when the card DLL
failed to load. That could report success without exercising Venus.
Both builds now load the installed provider by its absolute Windows path.
The same basename means different things in the two system directories.

Build with MinGW and Vulkan headers using
`bash tests/compat/build-pe-venus-wakeup.sh wake32.exe wake64.exe`.
Place both programs in `C:\t` in a private Venus VM and run `wxe setup`,
then `wxe run c:/t/wake64.exe 15` and `wxe run c:/t/wake32.exe 15`.
Check the loader output and Vulkan device name as well as the exit code.

## Software VM, 29 December 2026

Two fresh overlays used base `22acbee0c433`, anyOS 0.6.7900 x86-64 and
VirtIO GPU Venus 0x404155. We reused the [private Mesa providers](wxe-d3d12.md)
with SHA-256 prefixes `1055474eebf2` (card), `73c4655581d1` (CPU) and
`9b50924f97af` (32-bit Venus). Both 15-second runs reported
`Virtio-GPU Venus (llvmpipe (LLVM 22.1.2, 256 bits))`.

| Probe | Requested DLL | Successful pipeline cache queries | Exit |
| --- | --- | ---: | ---: |
| PE32+ | `C:\Windows\System32\wxe-vulkan-card.dll` | 13,317 | 0 |
| PE32 | `C:\Windows\SysWOW64\wxe-vulkan.dll` | 15,274 | 0 |

The PE32+ loader recorded the full path. The PE32 loader logged only
`wxe-vulkan.dll`. The SysWOW64 path comes from the compiled argument.

On the second overlay, replace only `/System/share/wxe/vulkan_card.dll`
with the nine bytes `Not a DLL` before setup. Run each PE32+ build in a
fresh process with argument `3`. The file was present but unloadable.
The probe from `6ecbebf5d6` loaded `System32\wxe-vulkan.dll`, reported
llvmpipe (LLVM 19.1.7), answered 3,153 queries and exited with 0.
The revised probe got loader error 126 and stopped at `CHECK(dll)`
(exit 36 in this build) without reporting any queries.

The counts measure successful `vkGetPipelineCacheData` calls. They do
not count ring wake-ups or establish long-term game stability. Testing
a release build in a long game session remains open.
