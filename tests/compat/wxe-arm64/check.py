"""Check linked ARM64 WXE fixtures offline with the production PE reader and LLVM."""
import argparse
from pathlib import Path
import re
import subprocess
import tempfile

REPO = Path(__file__).resolve().parents[3]
PREFLIGHT = r'''
extern crate alloc;
#[allow(dead_code, unused_imports)]
#[path = "libs/libwxecore/src/pe.rs"]
mod pe;

fn main() {
    for name in std::env::args().skip(1) {
        let data = std::fs::read(&name).unwrap();
        let image = pe::inspect_arm64(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(image.is_dll, name.ends_with(".dll"), "{name}");
        assert!(image.is_dll || image.entry_rva != 0, "{name}");
    }
}
'''

KERNEL = {"NtQueryDirectoryFile", "RtlNtStatusToDosError", "NtClose", "NtTerminateProcess", "NtTerminateThread", "WxeCreateThread",
          "WxeGetExitCodeThread", "WxeThreadExit", "WxeWaitForSingleObject",
          "RtlRaiseException", "RtlAddVectoredExceptionHandler", "RtlAddVectoredContinueHandler",
          "RtlRemoveVectoredExceptionHandler", "RtlRemoveVectoredContinueHandler", "WxeVirtualQuery"}
RAW = {"WxeRawAlloc", "WxeRawFree", "WxeRawRealloc", "WxeRawSize"}
KERNEL.update(RAW, {"RtlGetCurrentPeb", "NtDelayExecution", "NtQuerySystemTime",
                    "NtQueryPerformanceCounter", "NtAllocateVirtualMemory", "NtFreeVirtualMemory",
                    "NtProtectVirtualMemory"})
KERNEL.update({"RtlLookupFunctionEntry", "RtlPcToFileHeader", "RtlUnwindEx", "WxeCreateGuid"})
KERNEL.update({"RtlCaptureContext", "RtlRestoreContext", "RtlVirtualUnwind"})
SERVICE_MAP = {}
for line in (REPO / "libs/libwxecore/arm64/services.txt").read_text().splitlines():
    if line and not line.startswith("#"):
        number, name = line.split()
        SERVICE_MAP["Wxe" + name.lstrip("+")] = int(number, 16)
KERNEL.update(SERVICE_MAP, {"WxeSetUnhandledExceptionFilter", "WxeUnhandledExceptionFilter"})
KERNEL.update({"WxeLocalHostName", "memset", "memcpy", "RtlUpcaseUnicodeChar", "WxeRegistryStore", "WxeCurrentPrincipal", "WxeRestrict", "WxeKeyboardLayout"})
CRT = {"ntdll.dll": RAW | {"WxeRandomStrong"}, "kernel32.dll": set("""
    CreateProcessW WaitForSingleObject GetExitCodeProcess SearchPathW
    DeleteFileW GetFileAttributesExW GetFileInformationByHandle GetCurrentProcess
    DuplicateHandle GetConsoleCP GetFileAttributesW PeekConsoleInputW ReadConsoleInputW
    SetFileAttributesW SetStdHandle
    GetFullPathNameW GetCurrentProcessId GetFileAttributesA CreateDirectoryW GetCurrentDirectoryW
    GetModuleHandleA GetProcAddress
    RemoveDirectoryW SetCurrentDirectoryW
    GetProcessTimes GetSystemTimeAsFileTime SetFileTime
    AcquireSRWLockExclusive CreateThread ExitThread CloseHandle CreateFileW EnterCriticalSection ExitProcess FlsAlloc
    FlsFree FlsGetValue FlsSetValue FlushFileBuffers GetCurrentThreadId GetEnvironmentVariableW
    GetFileSizeEx GetFileType GetLastError GetModuleFileNameW GetProcessHeap GetStdHandle
    HeapAlloc HeapFree HeapReAlloc InitializeCriticalSectionEx LeaveCriticalSection
    MultiByteToWideChar ReadFile ReleaseSRWLockExclusive SetEndOfFile SetFilePointer
    SetFilePointerEx SetLastError Sleep WideCharToMultiByte WriteFile""".split())}
IMPORTS = {
    "ntdll.dll": {},
    "vcruntime140.dll": {
        "ntdll.dll": {"__C_specific_handler", "WxeCxxFrameHandler3", "WxeCxxFrameHandler4", "WxeCxxThrowException",
                      "WxeWaitWord", "WxeWakeWord", "wxe_data_image", "wxe_span"},
        "kernel32.dll": {"ExitProcess", "GetProcessHeap", "HeapAlloc", "HeapFree",
                         "TlsAlloc", "TlsFree", "TlsGetValue2", "TlsSetValue"},
        "ucrtbase.dll": {"atexit", "free", "malloc"},
    },
    "wxe-cxx-simple.exe": {
        "vcruntime140.dll": {"_CxxThrowException", "__CxxFrameHandler3"},
        "kernel32.dll": {"ExitProcess"}, "ucrtbase.dll": {"free"},
    },
    "wxe-cxx-terminate.exe": {
        "vcruntime140.dll": {"_CxxThrowException", "__CxxFrameHandler3",
                             "__std_terminate", "set_terminate"},
        "kernel32.dll": {"ExitProcess"}, "ucrtbase.dll": {"free"},
    },
    "wxe-cxx.exe": {
        "vcruntime140.dll": {"_CxxThrowException", "__CxxFrameHandler3", "__CxxFrameHandler4",
                             "__current_exception", "__current_exception_context",
                             "__uncaught_exceptions", "__processing_throw",
                             "__std_terminate", "_Init_thread_header", "_Init_thread_abort",
                             "_Init_thread_footer"},
        "kernel32.dll": {"CloseHandle", "CreateThread", "ExitProcess",
                         "GetExitCodeThread", "WaitForSingleObject"},
        "ucrtbase.dll": {"free"},
    },
    "wxe-cxx-runtime.exe": {
        "vcruntime140.dll": set("""
            ??0exception@std@@QEAA@AEBV01@@Z ??0exception@std@@QEAA@PEBD@Z
            ??1exception@std@@UEAA@XZ ??2@YAPEAX_K@Z ??3@YAXPEAX_K@Z
            ?what@exception@std@@UEBAPEBDXZ __CxxFrameHandler3 __RTDynamicCast __RTtypeid
            __std_type_info_compare __std_type_info_hash _purecall _set_purecall_handler""".split()),
        "kernel32.dll": {"ExitProcess"}, "ucrtbase.dll": {"_initterm", "atexit", "exit", "free"},
    },
    "oleaut32.dll": {
        "kernel32.dll": set("CompareStringW GetDateFormatW GetLocalTime GetLocaleInfoW GetTimeFormatW".split()),
        "ucrtbase.dll": set("__stdio_common_vsprintf _errno free malloc memcmp memcpy memset".split()),
    },
    "kernel32.dll": {"ntdll.dll": KERNEL},
    "kernelbase.dll": {"kernel32.dll": set()},
    "msvcrt.dll": CRT,
    "ucrtbase.dll": CRT,
    "wxe-stdio.exe": {
        "ucrtbase.dll": set("""
            _initterm atexit exit fclose feof ferror fflush fopen fprintf fread fseek ftell fwrite
            printf""".split()),
        "kernel32.dll": set("""
            DeleteFileW ExitProcess GetCurrentProcessId""".split()),
    },
    "wxe-process.exe": {
        "kernelbase.dll": set("""
            ExitProcess FindClose FindFirstFileW FlsAlloc FlsFree FlsGetValue FlsSetValue
            FreeLibrary GetCurrentProcessId GetModuleHandleW GetProcAddress GetProcessHeap
            GetStdHandle GetSystemInfo GetSystemTimeAsFileTime HeapAlloc HeapFree HeapReAlloc
            HeapSize LoadLibraryW QueryPerformanceCounter QueryPerformanceFrequency Sleep
            AddVectoredContinueHandler RemoveVectoredContinueHandler
            RaiseException SetUnhandledExceptionFilter VirtualAlloc VirtualFree VirtualProtect WriteConsoleW""".split()),
    },
    "wxe-memory-order.exe": {
        "kernel32.dll": set("""
            AcquireSRWLockExclusive CloseHandle CreateEventW CreateThread ExitProcess
            GetExitCodeThread InterlockedCompareExchange InterlockedExchange
            ReleaseSRWLockExclusive SetEvent WaitForSingleObject""".split()),
    },
    "wxe-console.exe": {
        "msvcrt.dll": set("""
            __getmainargs printf""".split()),
        "kernel32.dll": set("""
            AcquireSRWLockExclusive CloseHandle CreateFileW CreateThread DeleteFileW ExitProcess
            FreeEnvironmentStringsW GetCommandLineW GetCurrentProcessId GetEnvironmentStringsW
            GetEnvironmentVariableW GetExitCodeThread GetProcessHeap HeapAlloc HeapFree ReadFile
            ReleaseSRWLockExclusive SleepConditionVariableSRW TlsAlloc TlsFree TlsGetValue
            TlsSetValue WaitForSingleObject WakeAllConditionVariable WriteFile""".split()),
    },
    **{f"wxe-{name}.dll": {"kernel32.dll": {"RaiseException"}, "ntdll.dll": {"__C_specific_handler"}}
       for name in ("attach", "plugin", "refuse")},
    "wxe-libraries.exe": {
        "kernel32.dll": set("""
            CloseHandle CreateThread ExitProcess ExitThread GetExitCodeThread GetLastError
            GetProcAddress LoadLibraryW Sleep WaitForSingleObject""".split()),
        "wxe-attach.dll": {"wxe_state", "wxe_value"},
    },
    "wxe-refused.exe": {"kernel32.dll": {"ExitProcess"}, "wxe-refuse.dll": {"wxe_state"}},
    "wxe-unaligned.exe": {
        "kernel32.dll": {"ExitProcess", "IsProcessorFeaturePresent"},
        "ntdll.dll": {"__C_specific_handler"},
    },
    "wxe-traps.exe": {
        "kernel32.dll": {"ExitProcess"},
        "ntdll.dll": {"RtlCaptureContext", "RtlRestoreContext", "__C_specific_handler"},
    },
    "comdlg32.dll": {
        "user32.dll": set("""
            GetFocus GetKeyState BeginPaint CheckDlgButton CreateWindowExW DefWindowProcW DestroyWindow DialogBoxIndirectParamW
            DrawTextW EnableWindow EndDialog EndPaint EnumThreadWindows FillRect FrameRect GetAncestor
            GetClientRect GetDC GetDlgItem GetDlgItemInt GetParent GetSysColor GetSysColorBrush GetSystemMetrics
            GetWindowLongPtrW GetWindowRect GetWindowThreadProcessId InvalidateRect IsDlgButtonChecked
            IsWindowEnabled LoadCursorW MessageBoxW RegisterClassW ReleaseDC SendDlgItemMessageW SendMessageW
            SetDlgItemInt SetFocus SetForegroundWindow SetWindowLongPtrW""".split()),
        "gdi32.dll": set("""
            BitBlt CreateCompatibleBitmap SetBkColor CreateCompatibleDC CreateFontIndirectW CreateSolidBrush DeleteDC DeleteObject EnumFontFamiliesExW
            GetDeviceCaps GetTextMetricsW SelectObject SetBkMode SetTextColor""".split()),
        "kernel32.dll": set("""
            GetCurrentThreadId GetModuleHandleW GetProcessHeap HeapAlloc HeapFree MulDiv MultiByteToWideChar
            SetLastError WideCharToMultiByte""".split()),
        "ntdll.dll": {"WxeDialogError", "WxeOpenFileNameW", "WxeSaveFileNameW", "memcpy"},
        "ucrtbase.dll": {"free", "malloc"},
    },
    "wxe-filetime.exe": {
        "kernel32.dll": set("""
            CloseHandle CompareFileTime CreateFileW DeleteFileW ExitProcess GetFileInformationByHandle
            GetFileTime GetLastError GetSystemTimeAsFileTime GetSystemTimePreciseAsFileTime GetTempFileNameW
            GetTempPath2W GetTempPathW SetFileTime WriteFile""".split()),
    },
    "wxe-fileidentity.exe": {
        "kernel32.dll": set("""
            CloseHandle CreateFileW DeleteFileW ExitProcess GetFileAttributesW GetFileInformationByHandle
            GetLastError GetTempPathW MoveFileExW ReadFile SetFilePointer WriteFile""".split()),
    },
    "wxe-createfile2.exe": {
        "kernel32.dll": set("""
            CloseHandle CreateFile2 CreateSymbolicLinkW DeleteFileW ExitProcess GetFileAttributesW
            GetHandleInformation GetLastError SetFileAttributesW SetFileInformationByHandle WriteFile""".split()),
    },
    "wxe-registryspeed.exe": {
        "advapi32.dll": set("""
            RegCloseKey RegCreateKeyExW RegDeleteTreeW RegOpenKeyExW RegQueryValueExW RegSetValueExW""".split()),
        "kernel32.dll": set("""
            ExitProcess GetStdHandle GetTickCount WriteFile""".split()),
    },
    "wxe-pipehandle.exe": {
        "kernel32.dll": set("""
            CloseHandle CreateEventW CreateFileMappingW CreatePipe CreateProcessW DuplicateHandle ExitProcess
            GetCommandLineW GetExitCodeProcess GetLastError GetModuleFileNameW MapViewOfFile ReadFile SetEvent
            WaitForSingleObject WriteFile""".split()),
    },
    "wxe-pipewait.exe": {
        "kernel32.dll": set("""
            CancelIo CancelIoEx CloseHandle ConnectNamedPipe CreateEventW CreateFileW CreateIoCompletionPort
            CreateNamedPipeW CreateThread DisconnectNamedPipe ExitProcess GetExitCodeThread GetLastError
            GetNamedPipeHandleStateW GetOverlappedResult GetQueuedCompletionStatus PeekNamedPipe ReadFile
            ReadFileEx SetEvent SetLastError SetNamedPipeHandleState Sleep SleepEx TransactNamedPipe
            WaitForMultipleObjects WaitForSingleObject WaitNamedPipeW WriteFile WriteFileEx""".split()),
    },
    "wxe-windowsize.exe": {
        "kernel32.dll": set("""
            ExitProcess""".split()),
        "user32.dll": set("""
            AdjustWindowRectEx ClientToScreen CreateWindowExW DefWindowProcW DestroyWindow GetClientRect
            GetSystemMetrics GetWindowRect RegisterClassW SetWindowPos""".split()),
    },
    "wxe-windowtext.exe": {
        "kernel32.dll": set("""
            ExitProcess GetModuleHandleW""".split()),
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW DestroyWindow GetWindowTextA GetWindowTextLengthW GetWindowTextW
            RegisterClassW SetWindowTextA SetWindowTextW""".split()),
    },
    "wxe-staticwindow.exe": {
        "kernel32.dll": set("""
            CreateThread ExitProcess GetExitCodeThread Sleep WaitForSingleObject""".split()),
        "user32.dll": set("""
            CreateWindowExA DefWindowProcA DispatchMessageA GetClassNameA GetMessageA GetWindowLongPtrA
            IsWindow MapVirtualKeyA PostMessageA PostQuitMessage SendMessageA SetWindowLongPtrA ToUnicode""".split()),
    },
    "wxe-gdipquality.exe": {
        "gdiplus.dll": set("""
            GdipBitmapGetPixel GdipBitmapLockBits GdipBitmapSetPixel GdipBitmapUnlockBits
            GdipCreateBitmapFromHBITMAP GdipCreateBitmapFromScan0 GdipCreateFromHDC
            GdipCreateHBITMAPFromBitmap GdipCreateImageAttributes GdipCreateSolidFill GdipDeleteBrush
            GdipDeleteGraphics GdipDisposeImage GdipDisposeImageAttributes GdipDrawImageI
            GdipDrawImageRect GdipDrawImageRectI GdipDrawImageRectRect GdipDrawImageRectRectI
            GdipFillEllipseI GdipFillRectangleI GdipGetCompositingQuality GdipGetDC
            GdipGetImageDimension GdipGetImageEncoders GdipGetImageEncodersSize
            GdipGetImageGraphicsContext GdipGetImagePixelFormat GdipGetImageType GdipGetSmoothingMode
            GdipLoadImageFromFile GdipLoadImageFromStream GdipReleaseDC GdipSaveImageToFile
            GdipSaveImageToStream GdipSetCompositingMode GdipSetCompositingQuality
            GdipSetImageAttributesColorKeys GdipSetImageAttributesColorMatrix GdipSetInterpolationMode
            GdipSetPixelOffsetMode GdipSetSmoothingMode GdiplusShutdown GdiplusStartup""".split()),
        "gdi32.dll": set("""
            CreateCompatibleDC CreateDIBSection DeleteDC DeleteObject GetObjectA GetPixel GetTextColor
            SelectObject SetPixel SetTextColor""".split()),
        "ole32.dll": set("""
            CreateStreamOnHGlobal""".split()),
        "kernel32.dll": set("""
            DeleteFileW ExitProcess GetTempFileNameW GetTempPathW""".split()),
    },
    "wxe-gdipshapes.exe": {
        "gdiplus.dll": set("""
            GdipAddPathEllipse GdipAddPathLine GdipAddPathRectangleI GdipBitmapGetPixel
            GdipBitmapLockBits GdipBitmapSetPixel GdipBitmapSetResolution GdipBitmapUnlockBits
            GdipCloneBitmapAreaI GdipClosePathFigure GdipCombineRegionPath GdipCreateBitmapFromScan0
            GdipCreateHatchBrush GdipCreateImageAttributes GdipCreateLineBrushFromRect GdipCreateMatrix2
            GdipCreatePath GdipCreatePathGradientFromPath GdipCreatePen1 GdipCreateRegionRect
            GdipCreateSolidFill GdipCreateTexture GdipDeleteBrush GdipDeleteGraphics GdipDeleteMatrix
            GdipDeletePath GdipDeletePen GdipDeleteRegion GdipDisposeImage GdipDisposeImageAttributes
            GdipDrawImagePoints GdipDrawImageRectI GdipDrawImageRectRectI GdipDrawLineI
            GdipDrawRectangleI GdipFillPath GdipFillRectangle GdipFillRectangleI GdipFillRegion
            GdipGetImageGraphicsContext GdipGetImageHorizontalResolution GdipGetPathWorldBounds
            GdipGetPointCount GdipGetRegionScansCount GdipGetVisibleClipBounds GdipGraphicsClear
            GdipImageRotateFlip GdipResetClip GdipRestoreGraphics GdipRotateWorldTransform
            GdipSaveGraphics GdipScaleWorldTransform GdipSetClipPath GdipSetClipRectI
            GdipSetImageAttributesWrapMode GdipSetPathGradientCenterColor GdipSetPenDashStyle
            GdipSetPixelOffsetMode GdipSetSmoothingMode GdipTransformPath GdipTranslateWorldTransform
            GdiplusStartup""".split()),
        "kernel32.dll": set("""
            ExitProcess""".split()),
    },
    "wxe-gdiptext.exe": {
        "gdiplus.dll": set("""
            GdipCreateFont GdipCreateFontFamilyFromName GdipCreateFontFromLogfontW GdipCreateFromHDC
            GdipCreateSolidFill GdipCreateStringFormat GdipDeleteFont GdipDeleteFontFamily
            GdipDeleteGraphics GdipDeleteStringFormat GdipDrawString GdipGetEmHeight GdipGetFamily
            GdipGetFamilyName GdipGetFontHeightGivenDPI GdipGetFontSize GdipGetFontStyle
            GdipGetGenericFontFamilySansSerif GdipGetLineSpacing GdipGetLogFontW
            GdipGetStringFormatAlign GdipMeasureString GdipSetStringFormatAlign
            GdipStringFormatGetGenericTypographic GdiplusStartup""".split()),
        "gdi32.dll": set("""
            CreateCompatibleDC CreateDIBSection GdiFlush SelectObject""".split()),
        "kernel32.dll": set("""
            ExitProcess""".split()),
    },
    "wxe-gdipwindow.exe": {
        "gdiplus.dll": set("""
            GdipCreateFromHDC GdipCreateFromHWND GdipCreateFromHWNDICM GdipCreateSolidFill
            GdipDeleteGraphics GdipFillRectangleI GdipGetDpiX GdipGetDpiY GdiplusStartup""".split()),
        "user32.dll": set("""
            CreateWindowExW DestroyWindow GetDC ReleaseDC""".split()),
        "gdi32.dll": set("""
            GetDeviceCaps""".split()),
        "kernel32.dll": set("""
            ExitProcess""".split()),
    },
    "wxe-hiddenpaint.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleA", "Sleep"},
        "user32.dll": set(("RegisterClassExW CreateWindowExW DefWindowProcW ShowWindow UpdateWindow "
                           "RedrawWindow InvalidateRect ValidateRect PeekMessageW DispatchMessageW DestroyWindow").split()),
    },
    "wxe-sysbrush.exe": {
        "kernel32.dll": {"ExitProcess"},
        "user32.dll": set("GetSysColorBrush GetSysColor GetDC ReleaseDC".split()),
        "gdi32.dll": set("SelectObject GetObjectW DeleteObject".split()),
        "shlwapi.dll": {"ColorRGBToHLS", "ColorHLSToRGB"},
    },
    "wxe-fixedtext.exe": {
        "kernel32.dll": {"ExitProcess", "GetCommandLineA"},
        "user32.dll": set("CreateWindowExA FillRect SendMessageA SendMessageW".split()),
        "gdi32.dll": set("""
            CreateCompatibleDC CreateDIBSection CreateFontA CreateSolidBrush ExcludeClipRect GdiFlush
            GetStockObject GetTextExtentPoint32A GetTextMetricsA PatBlt Rectangle RestoreDC SaveDC
            SelectClipRgn SelectObject""".split()),
    },
    "wxe-dibcolors.exe": {
        "kernel32.dll": {"ExitProcess"},
        "user32.dll": {"GetDC", "LoadBitmapW"},
        "gdi32.dll": set("""
            AlphaBlend BitBlt CreateCompatibleBitmap CreateCompatibleDC CreateDIBSection DeleteDC
            DeleteObject GdiFlush GetDIBColorTable GetDIBits GetPixel PatBlt SelectObject
            SetDIBColorTable SetDIBits SetPixel StretchBlt""".split()),
    },
    "wxe-clipregion.exe": {
        "kernel32.dll": {"ExitProcess"},
        "gdi32.dll": set("""
            CreateBitmap CreateCompatibleDC CreateRectRgn ExtSelectClipRgn GetClipBox
            GetClipRgn SelectObject""".split()),
    },
    "wxe-measuretext.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleW"},
        "gdi32.dll": {"CreateCompatibleDC"},
        "user32.dll": set("CreateWindowExW DefWindowProcW DrawTextW GetDC RegisterClassW".split()),
    },
    "wxe-focus.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleW"},
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW DestroyWindow GetFocus IsWindow RegisterClassW SetFocus""".split()),
    },
    "wxe-messagerect.exe": {
        "kernel32.dll": set("CreateThread ExitProcess GetExitCodeThread WaitForSingleObject".split()),
        "user32.dll": set("""
            ClientToScreen CreateWindowExW DestroyWindow GetClientRect GetWindowRect
            LoadCursorW ScreenToClient""".split()),
    },
    "wxe-timerthread.exe": {
        "kernel32.dll": set("CreateThread ExitProcess GetExitCodeThread GetLastError Sleep WaitForSingleObject".split()),
        "user32.dll": set("CreateWindowExW DestroyWindow GetMessageW KillTimer PeekMessageW SetTimer".split()),
    },
    "wxe-messagelimit.exe": {
        "kernel32.dll": set("""
            CreateThread ExitProcess GetCurrentThreadId GetExitCodeThread GetLastError WaitForSingleObject""".split()),
        "user32.dll": {"PeekMessageW", "PostThreadMessageW"},
    },
    "wxe-loopwakes.exe": {
        "kernel32.dll": set("""
            CreateEventW CreateThread ExitProcess GetStdHandle QueryPerformanceCounter
            QueryPerformanceFrequency SetEvent Sleep WaitForSingleObject WriteFile""".split()),
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW DispatchMessageW GetMessageW InvalidateRect KillTimer
            MsgWaitForMultipleObjectsEx PeekMessageW PostMessageW RegisterClassExW SetTimer
            UpdateWindow ValidateRect""".split()),
    },
    "wxe-tabs.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleA"},
        "user32.dll": set("""
            BeginDeferWindowPos CreateWindowExW DeferWindowPos DefWindowProcW DestroyWindow
            DispatchMessageW EndDeferWindowPos GetClientRect GetMessageTime KillTimer
            MsgWaitForMultipleObjectsEx PeekMessageW RegisterClassExW SendMessageW
            SetCoalescableTimer SetTimer""".split()),
    },
    "wxe-combo.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleW"},
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW DestroyWindow RegisterClassExW
            SendDlgItemMessageW SendMessageA SendMessageW""".split()),
    },
    "wxe-editlines.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleW"},
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW RegisterClassW SendMessageA SendMessageW
            SetWindowTextW ShowWindow""".split()),
    },
    "wxe-accel.exe": {
        "kernel32.dll": {"ExitProcess", "GetModuleHandleA"},
        "user32.dll": set("""
            CopyAcceleratorTableW CreateAcceleratorTableW CreateWindowExW DefWindowProcW
            DestroyAcceleratorTable DestroyWindow RegisterClassExW TranslateAcceleratorW""".split()),
    },
    "wxe-menu.exe": {
        "kernel32.dll": {"ExitProcess", "GetACP"},
        "user32.dll": set("""
            AppendMenuA AppendMenuW CheckMenuItem CreateMenu CreatePopupMenu DeleteMenu DestroyMenu
            EnableMenuItem GetMenuItemCount GetMenuItemID GetMenuItemInfoW GetMenuState GetMenuStringW
            GetSubMenu InsertMenuA InsertMenuW IsMenu ModifyMenuA ModifyMenuW RemoveMenu SetMenuItemBitmaps""".split()),
    },
    "wxe-clipwrite.exe": {
        "kernel32.dll": set("ExitProcess GlobalAlloc GlobalLock GlobalSize GlobalUnlock".split()),
        "user32.dll": set("""CloseClipboard EmptyClipboard GetClipboardData GetDesktopWindow
            IsClipboardFormatAvailable OpenClipboard SetClipboardData""".split()),
    },
    "wxe-clipread.exe": {
        "kernel32.dll": set("ExitProcess GlobalLock GlobalSize GlobalUnlock".split()),
        "user32.dll": set("CloseClipboard GetClipboardData IsClipboardFormatAvailable OpenClipboard".split()),
    },
    "wxe-pickers.exe": {
        "kernel32.dll": {"ExitProcess"},
        "comdlg32.dll": {"GetOpenFileNameW", "GetSaveFileNameW", "CommDlgExtendedError"},
    },
    "wxe-dialog.exe": {
        "comdlg32.dll": set("""
            ChooseColorA ChooseColorW ChooseFontA ChooseFontW CommDlgExtendedError GetOpenFileNameA
            GetOpenFileNameW GetSaveFileNameA GetSaveFileNameW""".split()),
        "gdi32.dll": {"GetObjectW"},
        "kernel32.dll": {"ExitProcess", "GetModuleHandleA"},
        "user32.dll": set("""
            LoadMenuA LoadMenuW GetSubMenu GetMenuItemCount GetMenuItemID DestroyMenu IsMenu
            LoadAcceleratorsW CopyAcceleratorTableW TranslateAcceleratorW DestroyAcceleratorTable
            CreateDialogParamW CreateDialogParamA DialogBoxParamW DialogBoxParamA EndDialog
            IsDialogMessageW IsDialogMessageA GetDlgItemTextW GetDlgItemTextA SetDlgItemTextW
            SetDlgItemTextA SendDlgItemMessageW DestroyWindow
            SetDlgItemInt GetDlgItemInt CheckDlgButton IsDlgButtonChecked""".split()),
    },
    "wxe-gdiplus.exe": {
        "ole32.dll": {"CreateStreamOnHGlobal"},
        "kernel32.dll": {"CreateFileW", "ReadFile", "WriteFile", "CloseHandle", "ExitProcess", "DeleteFileW", "GetTempFileNameW", "GetTempPathW"},
        "gdi32.dll": set("""
            CreateCompatibleDC CreateDIBSection SelectObject DeleteObject DeleteDC PlayEnhMetaFile
            CreateDCW GetDeviceCaps StartDocW StartPage EndPage AbortDoc EndDoc GetEnhMetaFileW CreateSolidBrush Rectangle
            DeleteEnhMetaFile""".split()),
        "gdiplus.dll": set("""
            GdipGetPointCount GdipGetPathTypes GdipCloneFont
            GdipNewPrivateFontCollection GdipDeletePrivateFontCollection GdipPrivateAddFontFile
            GdipPrivateAddMemoryFont GdipGetFontCollectionFamilyCount GdipGetFontCollectionFamilyList
            GdipCreateFontFamilyFromName GdipGetFamilyName GdipGetEmHeight GdipGetCellAscent
            GdipGetCellDescent GdipGetLineSpacing
            GdipSaveImageToStream GdipLoadImageFromStream
            GdipCreateRegionRectI GdipCombineRegionRectI GdipSetClipRegion GdipDeleteRegion
            GdipSetLineTransform GdipSetPathGradientTransform
            GdipCreatePathGradientI GdipSetPathGradientCenterPointI GdipSetPathGradientSurroundColorsWithCount GdipSetPathGradientFocusScales GdipSetPathGradientPresetBlend
            GdipAddPathLineI GdipDrawPath GdipSetPenWidth GdipSetPenLineCap197819 GdipSetPenLineJoin GdipSetPenDashStyle GdipSetPenDashArray GdipSetPenDashOffset
            GdipAddPathEllipseI GdipCreateRegionPath GdipCloneRegion GdipTranslateRegionI GdipFillRegion
            GdipIsVisiblePathPointI GdipIsVisibleRegionPointI GdipIsVisibleRegionPoint
            GdipIsVisibleRegionRectI GdipIsVisibleRegionRect GdipIsVisiblePointI GdipIsVisibleRectI
            GdipCreateImageAttributes GdipSetImageAttributesColorMatrix GdipDisposeImageAttributes
            GdipCreateMatrix GdipScaleMatrix GdipRotateMatrix GdipTranslateMatrix
            GdipSetWorldTransform GdipResetWorldTransform GdipDeleteMatrix
            GdipAddPathArcI GdipAddPathString GdipAddPathStringI
            GdipAddPathRectangleI GdipSetPathFillMode GdipCreateLineBrushFromRect
            GdipCreatePathGradientFromPath GdipSetPathGradientCenterColor
            GdipSetPixelOffsetMode GdipFlattenPath
            GdipCreatePath GdipAddPathBezierI GdipClosePathFigure GdipFillPath GdipSetClipPath
            GdipSetClipRectI GdipDeletePath GdipResetClip
            GdipMeasureString GdipCreateStringFormat GdipDeleteStringFormat GdipSetStringFormatAlign
            GdipSetStringFormatLineAlign GdipSetStringFormatFlags GdipSetStringFormatTrimming
            GdipSetInterpolationMode GdipDrawImageRectRectI GdipDrawImagePointsI
            GdipImageRotateFlip GdipGetImageWidth GdipGetImageHeight
            GdipGetImageRawFormat GdipDrawImageRectI GdipRecordMetafileI GdipGetHemfFromMetafile GdipGetMetafileHeaderFromEmf
            GdipRecordMetafileStreamI GdipCreateMetafileFromStream GdipTranslateWorldTransform
            GdipGetImageEncoders GdipGetImageEncodersSize GdipSaveImageToFile GdipLoadImageFromFile
            GdiplusStartup GdiplusShutdown GdipCreateBitmapFromScan0 GdipGetImageGraphicsContext
            GdipGraphicsClear GdipBitmapGetPixel GdipCreateSolidFill GdipCreatePen1 GdipFillRectangleI
            GdipDrawLineI GdipGetGenericFontFamilySansSerif GdipCreateFont GdipDrawString GdipDeleteFont
            GdipDeleteFontFamily GdipDeletePen GdipDeleteBrush GdipDeleteGraphics GdipDisposeImage""".split()),
    },
    "gdiplus.dll": {
        "kernel32.dll": set("""
            MultiByteToWideChar WideCharToMultiByte SetEndOfFile HeapAlloc GetProcessHeap SetFilePointerEx
            GetFileSizeEx FindResourceW Sleep FlushFileBuffers SizeofResource GetLastError ReadFile
            CloseHandle HeapFree CreateFileW HeapReAlloc WriteFile LoadResource""".split()),
        "ntdll.dll": {"memcmp", "memcpy", "memmove", "memset"},
        "ucrtbase.dll": {"atan2", "cos", "calloc", "free", "malloc", "pow", "sin", "sqrt"},
        "gdi32.dll": set("""
            CreateEnhMetaFileW GetEnhMetaFileW SetEnhMetaFileBits
            CloseEnhMetaFile CombineRgn CopyEnhMetaFileW CreateCompatibleDC CreateDIBSection
            CreateFontIndirectW CreateRectRgn CreateSolidBrush DeleteDC DeleteEnhMetaFile DeleteObject
            DrawTextW EnumFontFamiliesExW ExtSelectClipRgn GdiComment GdiFlush GetCurrentObject GetDC
            GetDeviceCaps GetEnhMetaFileBits GetEnhMetaFileHeader GetObjectW GetRegionData GetStockObject
            GetTextFaceW PolyPolygon ReleaseDC RestoreDC SaveDC SelectObject SetBkMode SetPolyFillMode
            SetStretchBltMode SetTextAlign SetTextColor StretchDIBits wxe_bitmap_pixels wxe_dc_begin
            wxe_dc_end wxe_dc_pixels wxe_dc_valid wxe_meta_extend""".split()),
    },
    "gdi32.dll": {
        "kernel32.dll": set("""
            CloseHandle CreateFileW DeleteFileW WriteFile GetFileSizeEx ReadFile
            GetCurrentThreadId GetProcessHeap HeapAlloc HeapFree MultiByteToWideChar
            SetLastError Sleep WideCharToMultiByte""".split()),
        "ntdll.dll": set("""
            WxeControlPixels WxeDrawTextMask WxeGetClientRect WxeGetDisplayCaps WxeGetSurface
            WxeGetSysColor WxeMapViewOfFile WxeSetDIBitsToDevice WxeUnmapViewOfFile memcmp
            memcpy memmove memset""".split()),
    },
    "user32.dll": {
        "gdi32.dll": set("""
            BitBlt CreateCompatibleBitmap CreateCompatibleDC CreateSolidBrush DeleteDC SelectObject
            SetBkColor SetBkMode SetTextColor
            CreateFontIndirectW DeleteObject DrawTextA DrawTextExW DrawTextW FillRect FrameRect GetDC GetSysColorBrush
            GetWindowDC InvertRect ReleaseDC CreateBitmap wxe_bitmap_pixels wxe_resource_bitmap wxe_checkbox_bitmap wxe_gdi_destroy wxe_gdi_hooks""".split()),
        "kernel32.dll": set("""
            SleepEx WaitForMultipleObjectsEx FindResourceW LoadResource SizeofResource VirtualQuery AcquireSRWLockExclusive FlsAlloc FlsSetValue GetCurrentProcessId
            GetCurrentThreadId GetProcessHeap GetTickCount HeapAlloc HeapFree
            GlobalAlloc GlobalFree GlobalLock GlobalSize GlobalUnlock WideCharToMultiByte
            MultiByteToWideChar ReleaseSRWLockExclusive SetLastError Sleep""".split()),
        "ntdll.dll": set("""
            WxeControlPixels WxeFindResource WxeRawSize WxeGetKeyState WxeGetNextDlgTabItem WxeEnableWindow WxeWindowRelation
            WxeMessageBoxW WxeRaiseWindow WxePeers WxeRelatedWindow WxeIsWindowEnabled WxeGetForegroundWindow WxeGetTopWindow
            WxeKeyboardLayout WxeClipboardSequenceNumber WxeClipboardText WxeClientToScreen WxeCreateProc WxeCreateWindowExA WxeCreateWindowExW
            WxeDestroyWindow WxeGetClientRect WxeGetCursorPos WxeGetDlgItem WxeGetDpiForSystem
            WxeGetDpiForWindow WxeGetFocus WxeGetParent WxeGetSysColor WxeGetSystemMetrics
            WxeGetWindowRect WxeGetWindowTextA WxeGetWindowTextLengthA WxeGetWindowTextLengthW
            WxeGetWindowTextW WxeInvalidateRect WxeIsWindowVisible WxePostQuit
            WxeRegisterClassA WxeRegisterClassW WxeScreenToClient WxeSendA WxeSendW
            WxeSetFocus WxeSetWindowTextA WxeSetWindowTextW WxeShowWindow WxeTell
            WxeTranslateMessage WxeTryMessage WxeUnregisterClassA WxeUnregisterClassW
            WxeSetWindowPos WxeWindowStyle WxeClientFrame WxeUpdateRegion WxeValidateRect WxeWaitNews WxeWindowClassAtom WxeWindowOwner
            WxeWindowProc memcmp memcpy memmove memset""".split()),
        "ucrtbase.dll": {"free", "malloc"},
    },
    "comctl32.dll": {
        "user32.dll": set("""
            DefSubclassProc GetWindowSubclass RemoveWindowSubclass SetWindowSubclass""".split()),
        "kernel32.dll": {"SetLastError"},
    },
    "wxe-window.exe": {
        "ntdll.dll": {"WxeClipboardText"},
        "user32.dll": set("""
            MsgWaitForMultipleObjectsEx MsgWaitForMultipleObjects PeekMessageW
            GetClassNameW GetClassNameA GetDesktopWindow IsWindow IsWindowEnabled IsZoomed GetWindow
            GetAncestor IsChild IsIconic GetForegroundWindow GetTopWindow
            SetWindowPos MoveWindow GetClientRect GetWindowRect
            OpenClipboard EmptyClipboard SetClipboardData CloseClipboard IsClipboardFormatAvailable
            BeginPaint CreateWindowExW DefSubclassProc DefWindowProcW DestroyWindow
            DispatchMessageW EndPaint FillRect GetMessageW GetWindowSubclass KillTimer
            PostMessageW PostQuitMessage RegisterClassExW RemoveWindowSubclass SendMessageA SendMessageW
            SetTimer SetWindowSubclass ShowWindow TranslateMessage UpdateWindow""".split()),
        "kernel32.dll": set("""
            CloseHandle CreateEventW SetEvent CreateThread ExitProcess GetCurrentThreadId GetExitCodeThread
            GlobalAlloc GlobalLock GlobalUnlock GetLastError GetModuleHandleW WaitForSingleObject""".split()),
        "gdi32.dll": {"CreateSolidBrush", "DeleteObject", "TextOutW"},
        "comctl32.dll": {"InitCommonControlsEx"},
    },
    "wxe-gdi.exe": {
        "gdi32.dll": set("""
            BitBlt CreateCompatibleDC CreateDIBSection DeleteDC DeleteObject SelectObject""".split()),
        "kernel32.dll": {"ExitProcess"},
    },
    "wxe-translated.exe": {"ntdll.dll": {"NtCreateFile", "NtReadFile", "NtClose", "NtTerminateProcess"}},
    "wxe-x86entry.exe": {},
    "wxe-calls.exe": {"ntdll.dll": {"NtCreateFile", "NtWriteFile", "NtClose", "NtQuerySystemTime", "NtContinue",
                                    "NtRaiseException", "NtTerminateProcess"}},
    "bcryptprimitives.dll": {"advapi32.dll": {"ProcessPrng"}},
    "bcrypt.dll": {
        "ntdll.dll": {"memcpy", "memset"},
        "advapi32.dll": {"SystemFunction036"},
    },
    "wxe-pool.exe": {"kernel32.dll": set("""
        CreateWaitableTimerExW SetWaitableTimer CancelWaitableTimer WaitForMultipleObjects GetLastError
        CreateEventW WaitForSingleObject SetEvent CloseHandle GetCurrentThreadId CreateThreadpoolWork
        SubmitThreadpoolWork WaitForThreadpoolWorkCallbacks CloseThreadpoolWork CreateThreadpoolTimer
        SetThreadpoolTimer IsThreadpoolTimerSet WaitForThreadpoolTimerCallbacks CloseThreadpoolTimer
        CreateThreadpoolWait SetThreadpoolWait WaitForThreadpoolWaitCallbacks CloseThreadpoolWait
        SetEventWhenCallbackReturns ExitProcess""".split())},
    "wxe-watch.exe": {"kernel32.dll": set("""
        CancelIo CancelIoEx CloseHandle CreateDirectoryW CreateEventW CreateFileW CreateIoCompletionPort
        DeleteFileW ExitProcess GetCurrentProcessId GetLastError GetQueuedCompletionStatus
        ReadDirectoryChangesW RemoveDirectoryW WaitForSingleObject""".split())},
    "wxe-listing.exe": {"kernel32.dll": set("""
        WriteFile CreateFileW CloseHandle CreateDirectoryW RemoveDirectoryW DeleteFileW CreatePipe
        GetLastError GetFileInformationByHandleEx GetVolumeInformationByHandleW GetVolumeInformationW
        ExitProcess""".split())},
    "wxe-openopts.exe": {
        "ntdll.dll": {"NtCreateFile", "NtOpenFile"},
        "kernel32.dll": {"CloseHandle", "RemoveDirectoryW", "DeleteFileW", "GetFileAttributesW", "ExitProcess"},
    },
    "wxe-pipecall.exe": {
        "kernel32.dll": set("""
            ExitProcess GetLastError CloseHandle CreateNamedPipeW CreateFileW ConnectNamedPipe
            DisconnectNamedPipe CreateEventW ReadFile WriteFile FlushFileBuffers CreateThread
            WaitForSingleObject CallNamedPipeW CallNamedPipeA GetNamedPipeClientComputerNameW""".split()),
        "shlwapi.dll": {"StrTrimW"},
        "advapi32.dll": {"InitializeSecurityDescriptor", "SetSecurityDescriptorSacl", "GetSecurityDescriptorSacl"},
    },
    "wxe-duplicate.exe": {"kernel32.dll": set("""
        DuplicateHandle CreatePipe ReadFile CreateEventW SetEvent CloseHandle GetFileType
        GetLastError SetLastError ExitProcess""".split())},
    "wxe-continue.exe": {"kernel32.dll": set("""
        AddVectoredExceptionHandler RemoveVectoredExceptionHandler AddVectoredContinueHandler
        RemoveVectoredContinueHandler RaiseException ExitProcess GetLastError CreateIoCompletionPort
        PostQueuedCompletionStatus GetQueuedCompletionStatusEx""".split())},
    "wxe-events.exe": {
        "advapi32.dll": {"OpenProcessToken", "CreateRestrictedToken", "CreateProcessAsUserW"},
        "kernel32.dll": set("""
        CloseHandle CreateEventW CreateProcessW CreateToolhelp32Snapshot ExitProcess ExitThread
        GenerateConsoleCtrlEvent GetCommandLineW GetCurrentProcessId GetExitCodeProcess GetLastError
        GetModuleFileNameW GetStdHandle GetTickCount LoadLibraryW Process32FirstW Process32NextW
        ReadConsoleW ReadFile SetConsoleCtrlHandler SetEvent SetLastError Sleep TerminateProcess
        Thread32First Thread32Next WaitForSingleObject WriteFile""".split())},
    "wxe-events.dll": {"kernel32.dll": {"ExitProcess", "GetModuleHandleW", "LoadLibraryW",
                                       "SetConsoleCtrlHandler"}},
    "wxe-term.exe": {"kernel32.dll": set("""
        SetErrorMode GetErrorMode SetConsoleCtrlHandler
        CloseHandle CreateFileW ExitProcess GetConsoleCP GetConsoleMode GetConsoleOutputCP
        GetConsoleProcessList GetConsoleScreenBufferInfo GetConsoleTitleA GetConsoleTitleW
        GetCurrentProcessId GetLargestConsoleWindowSize GetLastError GetNumberOfConsoleInputEvents
        GetStdHandle SetConsoleCP SetConsoleMode SetConsoleOutputCP SetConsoleTextAttribute
        SetConsoleTitleW WriteConsoleW""".split())},
    "wxe-heap.exe": {"kernel32.dll": set("""
        ExitProcess GetLastError GetProcessHeap GetProcessHeaps HeapAlloc HeapCreate HeapDestroy HeapFree
        HeapLock HeapQueryInformation HeapReAlloc HeapSetInformation HeapSize HeapUnlock HeapValidate
        HeapWalk""".split())},
    "wxe-math.exe": {
        "kernel32.dll": {"ExitProcess"},
        "ucrtbase.dll": set("""
            _wmakepath_s _wsplitpath_s wcsncmp
            _errno _statusfp _clearfp _dsign sqrtf logf roundf cos tan asin acos atan atan2 fmod sinf
            atan2f pow floor ceil floorf truncf _fpclass cbrt sqrt _isnan _finite _dclass _dtest
            _fdclass _fdsign round log log2 log2f exp2 exp2f exp""".split()),
        "api-ms-win-crt-math-l1-1-0.dll": {"sin", "powf", "log10"},
        "api-ms-win-crt-private-l1-1-0.dll": {"_o__aligned_malloc", "_o__aligned_free", "_o_ceilf", "_o_wcscat_s"},
    },
    "wxe-crtthread.exe": {
        "ucrtbase.dll": {"_beginthreadex", "_endthreadex", "_errno", "__doserrno"},
        "kernel32.dll": set("""GetLastError GetCurrentThreadId WaitForSingleObject ResumeThread
            GetExitCodeThread CloseHandle FlsAlloc FlsSetValue FlsFree ExitProcess""".split()),
    },
    **{f"wxe-{name}.exe": {
        "kernel32.dll": set("""ConvertThreadToFiber CreateFiber SwitchToFiber DeleteFiber
            ConvertFiberToThread RaiseException ExitProcess""".split()),
        **({"vcruntime140.dll": {"__C_specific_handler"}} if name == "fiberseh" else {}),
    } for name in ("fiberseh", "fiberescape")},
    "wxe-fiber.exe": {"kernel32.dll": set("""
        ConvertFiberToThread ConvertThreadToFiber CreateFiber CreateFiberEx DeleteFiber ExitProcess
        FlsAlloc FlsFree FlsGetValue FlsSetValue GetCurrentThreadStackLimits IsThreadAFiber SwitchToFiber""".split())},
    "wxe-pipe.exe": {"kernel32.dll": set("""
        CancelIoEx CloseHandle ConnectNamedPipe CreateEventW CreateFileW CreateIoCompletionPort
        CreateNamedPipeW DisconnectNamedPipe ExitProcess GetCurrentProcessId GetLastError
        GetQueuedCompletionStatus ReadFile WaitForSingleObject WriteFile""".split())},
    "wxe-port.exe": {"kernel32.dll": set("""CloseHandle CreateFileW CreateIoCompletionPort DeleteFileW
        ExitProcess GetCurrentProcessId GetLastError GetQueuedCompletionStatus GetQueuedCompletionStatusEx
        CreateEventW GetCurrentThreadId GetFileSizeEx ReadFileEx WriteFileEx SleepEx WaitForSingleObjectEx
        WaitForMultipleObjectsEx PostQueuedCompletionStatus ReadFile WriteFile""".split())},
    "wxe-cmd.exe": {"kernel32.dll": set("""
        CloseHandle CopyFileW CreateDirectoryW CreateFileW CreateProcessW DeleteFileW ExitProcess
        FindClose FindFirstFileW FindNextFileW FreeEnvironmentStringsW GetCommandLineW
        GetCurrentDirectoryW GetEnvironmentStringsW GetEnvironmentVariableW GetExitCodeProcess
        GetFileAttributesW GetFileSizeEx GetFullPathNameW GetLastError GetLocalTime GetProcessHeap
        GetStdHandle GetTickCount HeapAlloc HeapFree MoveFileExW MultiByteToWideChar ReadFile
        RemoveDirectoryW SetConsoleCtrlHandler SetCurrentDirectoryW SetEnvironmentVariableW
        SetFilePointer Sleep WaitForSingleObject WideCharToMultiByte WriteFile""".split())},
    "wxe-child.exe": {"ntdll.dll": {"NtQueryInformationFile"},
                      "ucrtbase.dll": {"_get_osfhandle", "_write"},
                      "kernel32.dll": set("""GetCommandLineW GetEnvironmentVariableW GetCurrentDirectoryW
        GetStdHandle SetStdHandle GetStartupInfoW GetFileType ReadFile WriteFile ExitProcess""".split())},
    "wxe-spawn.exe": {"kernel32.dll": set("""CreatePipe CreateNamedPipeW CreateFileW WriteFile SetHandleInformation CreateProcessW CreateProcessA
        InitializeProcThreadAttributeList UpdateProcThreadAttribute DeleteProcThreadAttributeList
        CreateJobObjectW AssignProcessToJobObject SetInformationJobObject QueryInformationJobObject
        WaitForSingleObject GetExitCodeProcess OpenThread ResumeThread TerminateProcess
        GetLastError DuplicateHandle GetThreadPriority SetThreadPriority GetThreadContext SetThreadContext
        WaitForMultipleObjects GetThreadId GetExitCodeThread ReadFile CloseHandle ExitProcess""".split())},
    "wxe-registry.exe": {
        "advapi32.dll": set("""
            CreateRestrictedToken IsTokenRestricted EqualSid GetTokenInformation IsValidSid OpenProcessToken RegCloseKey RegCreateKeyExW
            RegEnumKeyExW RegEnumKeyExA RegQueryInfoKeyW RegQueryInfoKeyA RegEnumValueW
            RegEnumValueA RegDeleteTreeW RegDeleteTreeA RegEnumKeyW RegEnumKeyA
            RegDeleteKeyW RegDeleteValueW RegGetValueW RegOpenKeyExW RegQueryValueExW
            RegSetValueExW""".split()),
        "kernel32.dll": {"CloseHandle", "ExitProcess", "GetLastError"},
    },
    "wxe-random.exe": {
        "bcrypt.dll": set("""BCryptGenRandom BCryptOpenAlgorithmProvider BCryptCloseAlgorithmProvider
            BCryptCreateHash BCryptHashData BCryptFinishHash BCryptDestroyHash BCryptGetProperty
            BCryptHash BCryptDuplicateHash BCryptDeriveKeyPBKDF2 BCryptSetProperty
            BCryptGenerateSymmetricKey BCryptDecrypt BCryptDestroyKey""".split()),
        "advapi32.dll": {"SystemFunction036", "CryptAcquireContextW", "CryptGenRandom", "CryptReleaseContext"},
        "kernel32.dll": {"ExitProcess"},
    },
    "iphlpapi.dll": {"ntdll.dll": {"WxeNetworkInfo"}},
    "ws2_32.dll": {
        "kernel32.dll": set("""
            CloseHandle CreateEventW CreateThread FlsAlloc FlsFree FlsGetValue FlsSetValue
            GetLastError GetModuleHandleW GetProcAddress GetProcessHeap HeapAlloc HeapFree
            MultiByteToWideChar QueryPerformanceCounter ResetEvent SetEvent SetLastError Sleep
            PostQueuedCompletionStatus WaitForMultipleObjectsEx""".split()),
        "ntdll.dll": set("""
            WxeInetCall WxeLocalHostName WxeLookupAddress WxeNetworkInfo""".split()),
    },
    "wxe-sharedpage.exe": {
        "ntdll.dll": {"__C_specific_handler"},
        "kernel32.dll": set("""ExitProcess VirtualQuery VirtualProtect VirtualFree WriteProcessMemory
            CreateProcessW ReadProcessMemory GetLastError TerminateProcess
            WaitForSingleObject CloseHandle GetTickCount64 GetSystemTimePreciseAsFileTime Sleep IsProcessorFeaturePresent""".split()),
    },
    "wxe-gitapi.exe": {
        "advapi32.dll": {"OpenSCManagerA", "OpenServiceA", "QueryServiceStatusEx",
                         "CloseServiceHandle", "SetEntriesInAclA"},
        "ntdll.dll": {"NtCreateNamedPipeFile", "NtSetEaFile"},
        "kernel32.dll": {"GetLastError", "LocalFree", "ExitProcess"},
        "ucrtbase.dll": {"_execl", "_execlp", "_spawnvp", "_errno"},
    },
    "wxe-gitprobe.exe": {"kernel32.dll": set("""CreateDirectoryW SetEnvironmentVariableW
        CreateProcessW WaitForSingleObject GetExitCodeProcess TerminateProcess GetStdHandle
        CreateFileW WriteFile ReadFile DeleteFileW CloseHandle ExitProcess""".split())},
    "wxe-loopback.exe": {
        "kernel32.dll": set("""CreateThread CreateProcessW WaitForSingleObject GetExitCodeProcess
            GetExitCodeThread TerminateProcess CloseHandle CreateFileW ReadFile DeleteFileW ExitProcess""".split()),
        "ws2_32.dll": set("""WSAStartup WSACleanup socket bind listen accept send recv closesocket""".split()),
    },
    "wxe-net.exe": {
        "ntdll.dll": {"WxeNetworkInfo"},
        "iphlpapi.dll": {"GetAdaptersAddresses", "GetAdaptersInfo"},
        "ws2_32.dll": set("""
            WSACleanup WSAGetLastError WSAStartup WSARecv WSASend accept bind closesocket connect getsockname
            inet_addr listen recv recvfrom select send sendto socket""".split()),
        "kernel32.dll": {"ExitProcess", "CreateIoCompletionPort", "GetQueuedCompletionStatus", "CloseHandle",
                         "GetHandleInformation", "SetHandleInformation", "SetFileCompletionNotificationModes", "GetLastError"},
    },
    "combase.dll": {
        "ole32.dll": set("""
            CoRegisterClassObject CoRevokeClassObject CoSuspendClassObjects CoResumeClassObjects
            CoAddRefServerProcess CoReleaseServerProcess
            CLSIDFromString CoCreateGuid CoCreateInstance CoCreateInstanceEx CoGetClassObject CoDecrementMTAUsage CoGetApartmentType
            CoIncrementMTAUsage CoInitialize CoInitializeEx CoRegisterMessageFilter
            CoTaskMemAlloc CoTaskMemFree CoTaskMemRealloc CoUninitialize GetErrorInfo
            IIDFromString OleInitialize OleUninitialize SetErrorInfo StringFromCLSID
            StringFromGUID2 StringFromIID""".split()),
        "kernel32.dll": {"GetProcessHeap", "HeapAlloc", "HeapFree"},
        "ntdll.dll": {"memcpy"},
    },
    "wxe-combase.exe": {
        "combase.dll": set("""
            CoGetApartmentType RoInitialize RoUninitialize WindowsCreateString
            WindowsDeleteString WindowsDuplicateString WindowsGetStringRawBuffer""".split()),
        "kernel32.dll": {"ExitProcess"},
    },
    "wxe-paths.exe": {
        "shlwapi.dll": set("""
            PathAppendW PathCombineA PathCombineW PathFileExistsW PathFindExtensionW
            PathFindFileNameW PathIsDirectoryW PathIsRelativeW PathMatchSpecA PathMatchSpecW
            PathRemoveFileSpecW""".split()),
        "kernel32.dll": {"ExitProcess"},
    },
    "userenv.dll": {"advapi32.dll": {"GetUserProfileDirectoryW"}},
    "secur32.dll": {
        "kernel32.dll": {"MultiByteToWideChar", "SetLastError", "WideCharToMultiByte"},
        "ntdll.dll": {"WxeLocalHostName", "WxeLocalUserName"},
    },
    "advapi32.dll": {
        "secur32.dll": {"GetUserNameW"},
        "kernel32.dll": set("""
            WxeCreateProcessWithLimits GetEnvironmentVariableW GetComputerNameW GetFileAttributesW WideCharToMultiByte
            CloseHandle CreateDirectoryW CreateFileW GetLastError GetSystemTimeAsFileTime
            MultiByteToWideChar ReadFile SetEndOfFile SetFilePointer WriteFile
            GetProcessHeap HeapAlloc HeapFree RegCloseKey RegCreateKeyA RegCreateKeyExA
            RegEnumKeyExW RegEnumKeyExA RegQueryInfoKeyW RegQueryInfoKeyA RegEnumValueW
            RegEnumValueA RegDeleteTreeW RegDeleteTreeA RegEnumKeyW RegEnumKeyA
            RegCreateKeyExW RegCreateKeyW RegDeleteKeyA RegDeleteKeyExA RegDeleteKeyExW
            RegDeleteKeyW RegDeleteValueA RegDeleteValueW RegFlushKey RegGetValueA
            RegGetValueW RegOpenCurrentUser RegOpenKeyA RegOpenKeyExA RegOpenKeyExW
            RegOpenKeyW RegQueryValueA RegQueryValueExA RegQueryValueExW RegQueryValueW
            RegSetValueExA RegSetValueExW SetLastError Sleep""".split()),
        "ntdll.dll": set("""
            memcpy memset WxeNamedPrincipal WxeCurrentPrincipal WxeLocalUserName WxeProcessDetail WxeRandomStrong WxeRestrict WxeService RtlUpcaseUnicodeChar""".split()),
    },
    "wxe-streams.exe": {
        "ntdll.dll": {"RtlGetCurrentPeb", "WxeSpawnChild"},
        "kernel32.dll": set("""
            CloseHandle CreateFileW CreateNamedPipeW CreatePipe CreateProcessW ExitProcess GetCommandLineW GetCurrentProcessId
            GetExitCodeProcess GetHandleInformation GetLastError ReadFile WaitForSingleObject WriteFile""".split()),
    },
    "wxe-fileinfo.exe": {
        "ntdll.dll": {"NtQueryInformationFile"},
        "kernel32.dll": set("""
            CloseHandle CreateFileW DeleteFileW ExitProcess FlushFileBuffers GetFileInformationByHandle GetTempFileNameW
            GetTempPathW WriteFile""".split()),
    },
    "wxe-files.exe": {
        "advapi32.dll": {"EventRegister", "EventSetInformation", "EventUnregister"},
        "ntdll.dll": {"RtlCaptureStackBackTrace", "__C_specific_handler", "NtDeviceIoControlFile", "NtQueryVolumeInformationFile", "RtlGetNtVersionNumbers",
                      "VerSetConditionMask", "RtlVerifyVersionInfo", "RtlLookupFunctionEntry",
                      "RtlAddGrowableFunctionTable", "RtlGrowFunctionTable", "RtlDeleteGrowableFunctionTable"},
        "kernel32.dll": set("""
            CloseHandle CompareFileTime CopyFileW CreateFileW DeleteFileW ExitProcess VirtualAlloc VirtualFree
            VirtualProtect FlushInstructionCache CreateThread WaitForSingleObject GetExitCodeThread RaiseException
            FindClose FindFirstStreamW FindNextStreamW GetCompressedFileSizeW GetLastError GetComputerNameExW
            GetCurrentDirectoryA GetFileTime GetLogicalDriveStringsA GetLogicalDriveStringsW
            GetSystemDirectoryW GetTempFileNameW GetTempPathW GetWindowsDirectoryA MoveFileW
            ReadFile WriteFile""".split()),
    },
    "shfolder.dll": {"shell32.dll": {"SHGetFolderPathA", "SHGetFolderPathW"}},
    "wxe-keymap.exe": {
        "user32.dll": set("""
            CreateWindowExW DefWindowProcW DispatchMessageW GetKeyNameTextW GetKeyboardLayout
            GetMessageW MapVirtualKeyA MapVirtualKeyExA MapVirtualKeyExW MapVirtualKeyW
            RegisterClassW VkKeyScanExW""".split()),
        "kernel32.dll": {"ExitProcess", "GetCommandLineW", "GetLastError", "SetLastError", "Sleep"},
    },
    "wxe-keyboard.exe": {
        "kernel32.dll": {"LoadLibraryW", "GetProcAddress", "ExitProcess"},
        "user32.dll": {"ToUnicodeEx"},
    },
    "shell32.dll": {
        "kernel32.dll": set("""
            CreateDirectoryW GetFileAttributesW GetLastError GetProcessHeap SetLastError""".split()),
        "ole32.dll": {"CoTaskMemAlloc"},
        "ntdll.dll": {"WxeCommandLineToArgvW"},
    },
    "version.dll": {
        "kernel32.dll": set("""
            CloseHandle CreateFileW GetFileSizeEx GetLastError GetProcessHeap HeapAlloc
            HeapFree MultiByteToWideChar ReadFile SetFilePointer SetLastError VerLanguageNameW
            WideCharToMultiByte""".split()),
    },
    "wxe-shell.exe": {
        "shell32.dll": {"CommandLineToArgvW", "SHGetKnownFolderPath"},
        "shfolder.dll": {"SHGetFolderPathA", "SHGetFolderPathW"},
        "ole32.dll": {"CoTaskMemFree"},
        "kernel32.dll": {"ExitProcess", "LocalFree"},
    },
    "wxe-version.exe": {
        "version.dll": {"GetFileVersionInfoSizeW", "GetFileVersionInfoW", "VerQueryValueW"},
        "kernel32.dll": set("""
            ExitProcess FindResourceW GetModuleFileNameW LoadResource LockResource
            SizeofResource""".split()),
    },
    "ole32.dll": {
        "kernel32.dll": set("""
            CreateStreamOnHGlobal FlsAlloc FlsFree FlsGetValue FlsSetValue GetCurrentThreadId
            GetHGlobalFromStream GetProcessHeap HeapAlloc HeapFree HeapReAlloc
            RegOpenKeyExW RegCloseKey RegGetValueW LoadLibraryW FreeLibrary GetProcAddress""".split()),
        "ntdll.dll": {"WxeCreateGuid", "WxeRestrict"},
    },
    "shlwapi.dll": {
        "kernel32.dll": set("""
            GetFileAttributesW MultiByteToWideChar SHCreateMemStream WideCharToMultiByte""".split()),
    },
    "wxe-variant.exe": {
        "kernel32.dll": {"ExitProcess"},
        "oleaut32.dll": set("""SafeArrayCreateVector SafeArrayGetElement SafeArrayLock SafeArrayPutElement
            SafeArrayUnlock SysAllocString SysAllocStringByteLen SysAllocStringLen SysFreeString
            SysReAllocStringLen SysStringByteLen SysStringLen VariantChangeType VariantChangeTypeEx
            VariantClear VariantCopy VariantCopyInd VariantInit""".split()),
    },
    "wxe-factory.dll": {},
    "wxe-classes.exe": {
        "kernel32.dll": {"ExitProcess"},
        "ole32.dll": set("""
            CoInitializeEx CoUninitialize CoRegisterClassObject CoRevokeClassObject CoGetClassObject
            CoSuspendClassObjects CoResumeClassObjects CoAddRefServerProcess CoReleaseServerProcess
            CoCreateInstanceEx""".split()),
    },
    "wxe-activate.exe": {
        "kernel32.dll": {"ExitProcess"},
        "advapi32.dll": {"RegCreateKeyExW", "RegSetValueExW", "RegCloseKey", "RegDeleteKeyW", "RegDeleteValueW"},
        "ole32.dll": {"CoInitializeEx", "CoUninitialize", "CoCreateInstance"},
    },
    "wxe-ole.exe": {
        "ole32.dll": set("""
            CLSIDFromString CoCreateGuid CoInitializeEx CoTaskMemFree CoTaskMemRealloc
            CoUninitialize CreateStreamOnHGlobal GetHGlobalFromStream StringFromCLSID""".split()),
        "kernel32.dll": set("""
            ExitProcess GlobalAlloc GlobalFree GlobalLock GlobalUnlock""".split()),
    },
    "wxe-base.exe": {
        "api-ms-win-core-sysinfo-l1-1-0.dll": {"GetSystemTime"},
        "kernelbase.dll": set("""
            CloseHandle CompareStringW CreateFileMappingW ExitProcess FileTimeToSystemTime
            GetCurrentProcessId GetCurrentThreadId GetCurrentThreadStackLimits GetDateFormatW
            GetDriveTypeW GetExitCodeProcess GetProcessId GetTempPathW GetThreadId
            GetSystemTimes EnumTimeFormatsEx FindStringOrdinal K32EnumProcessModules
            K32GetModuleBaseNameW QueryFullProcessImageNameW GetModuleHandleW
            GetVersionExW GlobalMemoryStatusEx MapViewOfFile SystemTimeToFileTime
            UnmapViewOfFile""".split()),
    },
    "wxe-ntdll.exe": {"ntdll.dll": {"NtTerminateProcess"}},
    "wxe-seh.exe": {
        "ntdll.dll": {"RtlCaptureContext", "RtlLookupFunctionEntry", "__C_specific_handler"},
        "kernel32.dll": {"AddVectoredExceptionHandler", "RemoveVectoredExceptionHandler",
                         "ExitProcess", "RaiseException", "VirtualQuery"},
    },
    "wxe-threads.exe": {"kernel32.dll": {"CreateThread", "WaitForSingleObject",
                                         "GetExitCodeThread", "CloseHandle", "ExitProcess"}},
    "wxe-context.exe": {
        "kernel32.dll": {"CloseHandle", "CreateEventW", "CreateThread", "ExitProcess",
                         "ExitThread", "GetExitCodeThread", "GetLastError", "GetThreadContext",
                         "ResumeThread", "SetEvent", "SetThreadContext", "SuspendThread",
                         "WaitForSingleObject"},
        "ntdll.dll": {"memset"},
    },
    "wxe-x18.exe": {"kernel32.dll": {"CreateThread", "WaitForSingleObject",
                                         "GetExitCodeThread", "CloseHandle", "ExitProcess"}},
}


LAYOUTS = ("kbdus.dll", "kbdgr.dll", "kbdsg.dll", "kbdfr.dll", "kbdpl1.dll")
for layout in LAYOUTS:
    IMPORTS[layout] = {"user32.dll": {"MapVirtualKeyExW", "ToUnicodeEx"}, "kernel32.dll": {"Sleep"}}


def check_imports(folder):
    exports = {}
    for image, expected in IMPORTS.items():
        text = subprocess.check_output(["llvm-readobj", "--coff-imports", "--coff-exports",
                                        folder / image], text=True)
        imports = {}
        for record in re.findall(r"^Import \{\n(.*?)^\}", text, re.M | re.S):
            dll = re.search(r"^  Name: (\S+)", record, re.M)[1].lower()
            imports.setdefault(dll, set()).update(re.findall(r"^  Symbol: (\S+)", record, re.M))
        if image == "kernelbase.dll":
            expected = {"kernel32.dll": exports["kernel32.dll"]}
        if imports != expected or "DelayImport {" in text:
            raise SystemExit(f"{image}: unexpected imports {imports}, expected {expected}")
        exports[image] = set(re.findall(r"^Export \{\n  Ordinal: \d+\n  Name: (\S+)", text, re.M))
    for layout in LAYOUTS:
        if exports[layout] != {"KbdLayerDescriptor"}:
            raise SystemExit(f"{layout}: unexpected exports {exports[layout]}")
    if exports["kernelbase.dll"] != exports["kernel32.dll"]:
        raise SystemExit("kernelbase exports differ from kernel32")
    for dll in ("ucrtbase.dll", "msvcrt.dll"):
        missing = {"__getmainargs", "_initterm", "printf", "atexit", "exit", "fopen",
                   "fread", "fwrite", "fclose", "__stdio_common_vfprintf"} - exports[dll]
        if missing:
            raise SystemExit(f"{dll} lacks {sorted(missing)}")
    required = {"KiUserExceptionDispatcher", "RtlVirtualUnwind", "RtlUnwindEx",
                "RtlRestoreContext", "WxeProcessStart", "RtlAddFunctionTable", "RtlDeleteFunctionTable"}
    missing = required - exports["ntdll.dll"]
    if missing:
        raise SystemExit(f"ntdll.dll lacks {sorted(missing)}")
    for image, deps in IMPORTS.items():
        for dll, names in deps.items():
            host = {"api-ms-win-core-sysinfo-l1-1-0.dll": "kernel32.dll"}.get(dll, dll)
            if dll.startswith("api-ms-win-crt-"):
                host = "ucrtbase.dll"
            missing = names - exports[host]
            if missing:
                raise SystemExit(f"{image}: {dll} lacks {sorted(missing)}")


def check_services(path):
    # Compare instruction words independently of the generator and disassembler aliases.
    text = subprocess.check_output(["llvm-objdump", "-d", path], text=True)
    symbols = re.split(r"^[0-9a-fA-F]+ <([^>]+)>:\n", text, flags=re.M)
    code = dict(zip(symbols[1::2], symbols[2::2]))

    def expect(name, *words):
        actual = re.findall(r"^\s*[0-9a-f]+:\s+([0-9a-f]{8})\s", code.get(name, ""), re.M)
        if [int(v, 16) for v in actual[:len(words)]] != list(words):
            raise SystemExit(f"{name}: missing or incorrect ARM64 instructions {actual[:len(words)]}")

    svc, ret, brk = 0xd4000001, 0xd65f03c0, 0xd4200000
    services = {
        "NtTerminateProcess": 1, "NtTerminateThread": 2, "NtClose": 3,
        "NtContinue": 0x13, "NtRaiseException": 0x14, "WxeVirtualQuery": 0x228,
        "NtReadFile": 4, "NtWriteFile": 5, "WxeRawAlloc": 0x200,
        "WxeRawFree": 0x201, "WxeRawRealloc": 0x202, "WxeRawSize": 0x203,
        "WxeWaitForSingleObject": 0x274, "WxeCreateThread": 0x27a,
        "WxeGetExitCodeThread": 0x27c,
    }
    # Pin key private numbers independently of the table used to generate thunks.
    services.update(WxeNamedPrincipal=0x310, WxeListDirectory=0x31a, WxeCreateFileW=0x106, WxeWriteConsoleW=0x210, WxeGetEnvironmentVariableW=0x221,
                    WxeSetEvent=0x271, WxeTlsAlloc=0x275, WxeWaitCondition=0x281, WxeReadFile=0x2b9,
                    WxeWriteFile=0x2ba, WxeEnvironmentBlock=0x2d9, WxeWaitWord=0x331, WxeWakeWord=0x332)
    services.update(WxeRaiseWindow=0x151, WxeMessageBoxW=0x10c, WxeOpenFileNameW=0x136,
                    WxeSaveFileNameW=0x137, WxeDialogError=0x138)
    services.update(WxePeers=0x317, WxeRelatedWindow=0x162, WxeIsWindowEnabled=0x148,
                    WxeGetForegroundWindow=0x163, WxeGetTopWindow=0x161)
    services.update(WxeRegisterClassW=0x11b, WxeCreateWindowExW=0x112, WxeCreateProc=0x11c,
                    WxeWindowProc=0x12d, WxeGetSurface=0x118, WxeSetDIBitsToDevice=0x115,
                    WxeKeyboardLayout=0x2a5, WxeClipboardSequenceNumber=0x174, WxeClipboardText=0x18c, WxeDrawTextMask=0x152, WxeWaitNews=0x333, WxeTell=0x334,
                    WxeTryMessage=0x14c, WxeWindowOwner=0x14d, WxeUpdateRegion=0x16e)
    services.update(WxeCommandLineToArgvW=0x233, WxeCreateGuid=0x29d, WxeCurrentPrincipal=0x2aa,
                    WxeRandomStrong=0x2af, WxeRegistryStore=0x336, WxeLocalUserName=0x2ab,
                    WxeService=0x2c2, WxeRestrict=0x31d, WxeProcessDetail=0x2dd, WxeInetCall=0x306,
                    WxeLookupAddress=0x2a1, WxeNetworkInfo=0x2ae, WxeLocalHostName=0x2ac)
    for name, number in (SERVICE_MAP | services).items():
        expect(name, 0x52800008 | (number << 5), svc, ret)  # mov w8, #number
    # Forward W0 to W1 and load the full-width -1 / -2 pseudohandle in X0.
    expect("WxeProcessExit", 0x2a0003e1, 0x92800000, 0x52800028, svc, brk)
    expect("WxeThreadExit", 0x2a0003e1, 0x92800020, 0x52800048, svc, brk)
    expect("RtlGetCurrentPeb", 0xf9403240, ret)  # ldr x0, [x18, #0x60]


def check(folder):
    with tempfile.TemporaryDirectory() as work:
        tool = Path(work) / "preflight"
        subprocess.run(["rustc", "--edition=2021", "--cfg", "test", "-Ccodegen-units=1",
                        "-o", tool, "-"], input=PREFLIGHT, text=True, cwd=REPO, check=True)
        subprocess.run([tool, *(folder / name for name in IMPORTS)], check=True)
        host = Path(work) / "cxxmeta"
        subprocess.run(["clang", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                        REPO / "tests/compat/wxe-arm64/cxxmeta.c",
                        REPO / "libs/libwxecore/arm64/cxxmeta.c", "-o", host], check=True)
        subprocess.run([host], check=True)
    check_imports(folder)
    check_services(folder / "ntdll.dll")
    print(f"PASS {len(IMPORTS)} PE images, imports, service numbers, exit thunks and PEB access")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    check(parser.parse_args().folder.resolve())
