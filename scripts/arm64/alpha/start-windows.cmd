@echo off
rem Starts anyOS for ARM64 in a window of QEMU. Changes nothing on Windows.
rem start-windows.cmd [memory in MiB]
setlocal
set "HERE=%~dp0"
set "MEMORY=%~1"
if not defined MEMORY set "MEMORY=2048"
if not defined QEMU_FOLDER set "QEMU_FOLDER=C:\msys64\clangarm64"
set "QEMU=%QEMU_FOLDER%\bin\qemu-system-aarch64.exe"
set "FIRMWARE=%QEMU_FOLDER%\share\qemu\edk2-aarch64-code.fd"
if not exist "%QEMU%" (
    echo QEMU for Windows on ARM is missing: "%QEMU%"
    echo README.md says how to install it. Set QEMU_FOLDER if it is elsewhere.
    pause
    exit /b 1
)
if not exist "%FIRMWARE%" (
    echo The firmware of QEMU is missing: "%FIRMWARE%"
    pause
    exit /b 1
)
if not exist "%HERE%anyos-arm64.img" (
    echo anyos-arm64.img has to be in the same folder as this file.
    pause
    exit /b 1
)
cd /d "%HERE%"
"%QEMU%" -name "anyOS ARM64 alpha" -machine virt,gic-version=3,its=off -accel whpx -cpu host -smp 4 -m %MEMORY% ^
 -bios "%FIRMWARE%" -display gtk,zoom-to-fit=on -device ramfb -device virtio-gpu-device ^
 -device virtio-keyboard-device -device virtio-mouse-device -nic none ^
 -drive if=none,id=os,file=anyos-arm64.img,format=raw -device nvme,drive=os,serial=anyos,addr=2,bootindex=1 ^
 -serial file:anyos-arm64.log
if errorlevel 1 (
    echo.
    echo QEMU ended with an error. If it names WHPX, "Windows Hypervisor Platform" is off. See README.md.
    pause
)
