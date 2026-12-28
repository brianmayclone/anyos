# Translated AMD64 services on ARM64

Review of the local tree at `a9cef5cff`. File names below are relative to
`kernel/src/syscall/windows/` in that revision. This is a design inventory.
The separate translator reports a service at `0x2000` with X0 pointing to
RAX, R10, RDX, R8, R9, RSP and RIP in order. That entry and its rejection
policy are not visible in this revision of `arm64.rs`. The table separates
the reported exclusions from additional cases that need review.

## Frame contract

`mod.rs` dispatches on RAX and takes four arguments from R10, RDX, R8 and
R9. For AMD64 the fifth argument is at guest RSP + 40 after the return
address and home space. Each subsequent slot adds eight bytes. The ARM64
implementation of `stack_arg` in `arm64.rs` reads X4 through X7 and only
then reads memory from SP. The distinction applies even to plain file I/O.
Keep both stack pointers distinct and use checked guest address arithmetic.
A seven-word service record cannot represent a full Windows CONTEXT.

## Reported exclusions

| Service | Files | Reason |
| --- | --- | --- |
| 0x0013 NtContinue | arm64.rs, faults.rs, registers_arm64.rs | Replaces the saved native exception frame. Resume through the translator using the guest integer, SIMD, flag and instruction state. |
| 0x0014 NtRaiseException | arm64.rs, faults.rs | Dispatch and continuation refer to an exception record, the fault PC and a machine-specific CONTEXT. Preserve the guest PC during first-chance handling. |
| 0x027a CreateThread | threads.rs, arm64.rs | Creates stack, TEB and startup state. A guest entry address and return address require translated execution. Native startup sets X0, X30 and X18. |
| 0x0319 stack guarantee and guard | faults.rs, mod.rs | Guard calculations use the active stack pointer. The translator and guest stacks may have separate reserves. |
| 0x1000–0x1fff user-mode ntdll dispatch | library.rs, arm64.rs | The native path redirects ELR directly into ntdll with the live registers. AMD64 needs a guest continuation and the guest calling convention. |

## Other state-sensitive services

| Service | Files | Reason to review |
| --- | --- | --- |
| 0x0318 suspend and context | threads.rs, threads/context_arm64.rs, threads/context_x86.rs | Modes 5 and 6 read and replace register state. Keep them separate from suspend counts. A suspended host thread may be partway through a translated instruction. |
| 0x027b resume, 0x02c5 open, 0x027c exit code | threads.rs | Associate handles and suspend counts with the guest worker for its full lifetime. Resume only after publishing updated guest state. Preserve the exit code after the native worker ends. |
| 0x0001, 0x0002 termination | mod.rs, threads.rs, debugger.rs | Process and thread termination have distinct effects on outstanding workers, notifications and translator-owned storage. |
| 0x000c, 0x000d process and thread information | mod.rs | Basic information exposes PEB or TEB addresses. The process call also reads a fifth output pointer. The thread call currently accepts only the current thread and class zero. |
| 0x027d, 0x027e priority, 0x0307, 0x0308 power, 0x02ef affinity | threads.rs, mod.rs | Scalar operations can use the native scheduler after mapping identities. Process masks and guest processor counts must agree. |
| 0x0304, 0x0305 times | mod.rs | Check pseudo-handles and the fifth argument for the user-time result. Avoid charging a helper thread to an unrelated guest. |
| 0x0325 debugging | debugger.rs, debugger_arm64.rs | Events expose thread entry addresses and exception state. Operation 5 refers to an in-process CONTEXT. Break-in and continuation need guest-aware dispatch. |
| 0x02de, 0x02df snapshots | toolhelp.rs | Thread enumeration and module base addresses should describe the Windows process. Exclude private translator workers and runtime modules. |
| 0x0229 system info, 0x0011 basic information | mod.rs, arm64.rs | The first reports ARM64 architecture 12 and type 0 on the host. The second reports CPU count, mask and address limits. Distinguish the native and emulated views. |
| Shared processor page, 0x030f power information | shared_data.rs, processor_arm64.rs, processor_x86.rs, mod.rs | Code reads machine and feature bits directly from shared data. Keep them consistent with translated instruction support. The power information branch is compiled only for x86-64 at this revision. |

## Code addresses and callbacks

| Service | Files | Reason to review |
| --- | --- | --- |
| 0x0100–0x0104, 0x028e–0x028f module and export lookup, loading | mod.rs | Resolve guest image bases and exported addresses. The result of GetProcAddress may designate data or guest code. Module initialization records can point to TLS callbacks and DLL entry points. |
| 0x0279 plugin startup, 0x028d thread notifications, 0x0339 next detach | mod.rs, threads.rs | Keep readiness and callback ordering per module. The next detach record includes a module base and a callable address. Return to the guest for each call. |
| 0x0323 PE32 unloading | unload32.rs | Review separately for a 32-bit process. Pointer sizes and module lifetime differ from the AMD64 case. |
| 0x0110, 0x011b registration, 0x0111–0x0112 creation, 0x0114, 0x011c procedures | ui.rs | Class records carry procedure addresses. Window creation consumes up to twelve arguments and can return a procedure. Route calls through the owning guest thread. Service constants are in `libs/libwxeui/src/lib.rs`. |
| 0x0009–0x000b virtual memory, 0x0228 query, 0x031c remote memory | mod.rs, frees.rs, protection.rs, remote.rs | Keep guest mappings distinct from private code cache mappings. Coordinate translated block lifetime with writes, protection changes and release. Free tracing also receives RSP. |
| 0x0012, 0x026d–0x026f, 0x02f7, 0x0315 sections | sections.rs | Mapping, unmapping and aliases can change the bytes visible at a guest PC. Check view bounds and the fifth and sixth arguments. |
| 0x02ff unresolved import, 0x02b2–0x02b3 debugger text | mod.rs, debugger.rs | Report guest caller RIP for unresolved imports. Debug text can generate a debugger event but does not itself carry a resumable CONTEXT. |

## Other users of the argument frame

Check the following operations against the guest stack reader before
treating them as ordinary data transfers. A call may have no code pointer
and still return plausible but incorrect results with the host frame.

| Services | Files | Inputs to check |
| --- | --- | --- |
| 0x0004–0x0005, 0x000e–0x0010, 0x0105–0x0106 | overlapped.rs, mod.rs | File buffers, offsets, sharing flags, options and information class can be in later slots. Keep completion callbacks separate from data buffers. |
| 0x0230, 0x0234 | crt.rs | The variadic list pointer comes from slot six or five. Decode using the guest argument conventions. |
| 0x0264–0x0265, 0x02d0–0x02d1, 0x02d4, 0x02e2 | files.rs, mod.rs | Conversion lengths, disk totals, volume fields and device-control output use arguments beyond the first four. |
| 0x0273, 0x02c6–0x02c9 | handles.rs, sharing_ranges.rs | Preserve the later arguments for handle duplication and file range operations. |

For a regression test, give the guest and host frames different sentinel
values, verify the fifth, eighth, ninth and twelfth slots, then repeat with
a missing guest stack page. Check suspend and resume separately from
CONTEXT access. For callback tests compare guest module offsets, thread
identity and return values across a nested call. These are proposed checks.
No translated run was performed for this inventory.
