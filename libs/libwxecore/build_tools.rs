// SPDX-License-Identifier: MIT
//! Imports shared by the console utilities of both widths.
pub fn build(dir: &std::path::Path) {
    println!("cargo:rerun-if-changed=win32/tools");
    super::build_program(dir, "tools", &[
        ("kernel32", "CloseHandle CompareStringOrdinal CopyFileW CreateDirectoryW CreateFileW CreateToolhelp32Snapshot ExitProcess FindClose FindFirstFileW FindNextFileW GetCommandLineW GetCurrentProcessId GetEnvironmentVariableW GetFileAttributesW GetFullPathNameW GetLastError GetModuleFileNameW GetStdHandle GetTickCount LocalFree OpenProcess PeekConsoleInputW Process32FirstW Process32NextW ReadConsoleInputW ReadFile Sleep TerminateProcess WideCharToMultiByte WriteFile"),
        ("advapi32", "OpenProcessToken GetTokenInformation EqualSid RegOpenKeyExW RegQueryValueExW RegEnumValueW RegEnumKeyExW RegCloseKey OpenSCManagerW OpenServiceW QueryServiceStatus EnumServicesStatusW CloseServiceHandle GetFileSecurityW ConvertSecurityDescriptorToStringSecurityDescriptorW"),
    ]);
}
