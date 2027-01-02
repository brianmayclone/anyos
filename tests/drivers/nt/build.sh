#!/bin/bash
# Build the failing test drivers: build.sh OUTPUT_FOLDER
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); out=$1; mkdir -p "$out"
printf 'LIBRARY storport.sys\nEXPORTS\nStorPortInitialize\nFunctionThatDoesNotExist\n' > "$out/storport.def"
llvm-dlltool -m i386:x86-64 -d "$out/storport.def" -l "$out/storport.lib"
for name in faulty missing; do
	flag=; [ $name = missing ] && flag=-DMISSING
	clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -w $flag -c "$here/faulty.c" -o "$out/$name.obj"
	lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/$name.sys" "$out/$name.obj" "$out/storport.lib"
done
# A Wi-Fi driver without hardware
printf 'LIBRARY ndis.sys\nEXPORTS\nNdisMRegisterWdiMiniportDriver\nNdisMOidRequestComplete\nNdisMIndicateStatusEx\nNdisAllocateMemoryWithTagPriority\nNdisFreeMemory\nNdisAllocateTimerObject\nNdisSetTimerObject\nNdisMRegisterScatterGatherDma\nNdisMAllocateNetBufferSGList\nNdisMFreeNetBufferSGList\n' > "$out/ndis.def"
printf 'LIBRARY ntoskrnl.exe\nEXPORTS\nKeBugCheckEx\n' > "$out/kernel.def"
for name in ndis kernel; do llvm-dlltool -m i386:x86-64 -d "$out/$name.def" -l "$out/$name.lib"; done
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -mno-stack-arg-probe -w -c "$here/wdisim.c" -o "$out/wdisim.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/wdisim.sys" "$out/wdisim.obj" "$out/ndis.lib" "$out/kernel.lib"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-stack-protector -mno-stack-arg-probe -w -DSLOW_RADIO -c "$here/wdisim.c" -o "$out/wdiradio.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/wdiradio.sys" "$out/wdiradio.obj" "$out/ndis.lib" "$out/kernel.lib"
# A Wi-Fi driver from before WDI, without hardware
printf 'LIBRARY ndis.sys\nEXPORTS\nNdisMRegisterMiniportDriver\nNdisMSetMiniportAttributes\nNdisMOidRequestComplete\nNdisMIndicateStatusEx\nNdisMIndicateReceiveNetBufferLists\nNdisMSendNetBufferListsComplete\nNdisAllocateMemoryWithTagPriority\nNdisFreeMemory\n' > "$out/native.def"
llvm-dlltool -m i386:x86-64 -d "$out/native.def" -l "$out/native.lib"
for name in nativesim nativehang; do
	flag=; [ $name = nativehang ] && flag=-DHANG
	clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe -w $flag -c "$here/nativesim.c" -o "$out/$name.obj"
	lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/$name.sys" "$out/$name.obj" "$out/native.lib" "$out/kernel.lib"
done
# A display driver with 3D, whose card exists only in memory
printf 'LIBRARY ntoskrnl.exe\nEXPORTS\nIoGetDeviceObjectPointer\nIoBuildDeviceIoControlRequest\nIofCallDriver\nMmAllocateContiguousMemory\nMmGetPhysicalAddress\nPsCreateSystemThread\nKeStallExecutionProcessor\nIoAllocateWorkItem\nIoQueueWorkItem\nIoFreeWorkItem\nKeQueryPerformanceCounter\nProbeForRead\nProbeForWrite\nKeDelayExecutionThread\nExAllocateTimer\nExSetTimer\nMmFreeContiguousMemory\nExAcquireResourceExclusiveLite\nstrlen\nExAllocatePoolWithTag\nDbgPrint\n__C_specific_handler\n' > "$out/gpu.def"
llvm-dlltool -m i386:x86-64 -d "$out/gpu.def" -l "$out/gpu.lib"
clang --target=x86_64-pc-windows-msvc -O1 -fasync-exceptions -fasynchronous-unwind-tables -ffreestanding -fno-builtin -fno-strict-aliasing -fno-stack-protector -mno-stack-arg-probe -w -c "$here/gpusim.c" -o "$out/gpusim.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/gpusim.sys" "$out/gpusim.obj" "$out/gpu.lib"
# The same, as large as the image of a vendor's driver has to be to count
printf 'char room[6 << 20];\n' > "$out/room.c"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -c "$out/room.c" -o "$out/room.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /include:room /out:"$out/gpusim_large.sys" "$out/gpusim.obj" "$out/room.obj" "$out/gpu.lib"
# A display driver that fails in several places
printf 'LIBRARY ntoskrnl.exe\nEXPORTS\nIoGetDeviceObjectPointer\nIoBuildDeviceIoControlRequest\nIofCallDriver\nKeStallExecutionProcessor\nKfRaiseIrql\n' > "$out/faults.def"
llvm-dlltool -m i386:x86-64 -d "$out/faults.def" -l "$out/faults.lib"
clang --target=x86_64-pc-windows-msvc -O1 -ffreestanding -fno-builtin -fno-strict-aliasing -fno-stack-protector -mno-stack-arg-probe -w -c "$here/display_faults.c" -o "$out/display_faults.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/display_faults.sys" "$out/display_faults.obj" "$out/faults.lib"
# Exceptions that a driver handles itself
printf 'LIBRARY ntoskrnl.exe\nEXPORTS\nExRaiseStatus\nProbeForRead\nRtlCompareMemory\nstrlen\nwcslen\nstrnlen\nstrcmp\nstrncmp\nstrncpy_s\nstrcpy_s\nstrcat_s\nmemcpy_s\n__C_specific_handler\n' > "$out/seh.def"
llvm-dlltool -m i386:x86-64 -d "$out/seh.def" -l "$out/seh_kernel.lib"
clang --target=x86_64-pc-windows-msvc -O2 -fasync-exceptions -fasynchronous-unwind-tables -ffreestanding -fno-stack-protector -mno-stack-arg-probe -w -c "$here/seh.c" -o "$out/seh.obj"
lld-link /driver /subsystem:native /entry:DriverEntry /nodefaultlib /dynamicbase /out:"$out/seh.sys" "$out/seh.obj" "$out/seh_kernel.lib"
