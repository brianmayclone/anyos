# SPDX-License-Identifier: MIT
"""Compile selected shared PE32+ functions. Remove unused x86 code before codegen."""
import re
import sys

KERNEL = """
GetComputerNameA GetComputerNameW GetComputerNameExW
ReadProcessMemory WriteProcessMemory GetVolumeInformationA GetVolumeInformationByHandleW GetDiskFreeSpaceExA Process32First Process32Next
FormatMessageA FormatMessageW Module32First Module32Next
GetNumberFormatW GetNumberFormatEx GetCurrencyFormatW GetCurrencyFormatEx GetCalendarInfoEx
IsValidLanguageGroup GetDateFormatW GetTimeFormatW GetDateFormatEx GetTimeFormatEx
GetThreadDescription SetThreadDescription GetThreadPriorityBoost SetThreadPriorityBoost
GetProcessPriorityBoost SetProcessPriorityBoost
GetPhysicallyInstalledSystemMemory GlobalMemoryStatusEx GlobalMemoryStatus K32GetProcessMemoryInfo
GetProcessWorkingSetSize GetProcessWorkingSetSizeEx SetProcessWorkingSetSize SetProcessWorkingSetSizeEx
SetThreadStackGuarantee SetThreadAffinityMask SetProcessAffinityMask DiscardVirtualMemory
LocalAlloc LocalReAlloc GlobalAlloc GlobalFree GlobalLock GlobalUnlock GlobalSize GlobalFlags
GlobalHandle GlobalReAlloc CreateStreamOnHGlobal GetHGlobalFromStream SHCreateMemStream
FindResourceA FindResourceW FindResourceExA FindResourceExW LoadResource LockResource SizeofResource
EnumResourceTypesA EnumResourceTypesW EnumResourceTypesExA EnumResourceTypesExW
EnumResourceNamesA EnumResourceNamesW EnumResourceNamesExA EnumResourceNamesExW
EnumResourceLanguagesA EnumResourceLanguagesW
MapViewOfFileEx MapViewOfFileFromApp CreateFileMappingFromApp DeleteFileA
SetCurrentDirectoryA SetEnvironmentVariableA GetFullPathNameA IsDBCSLeadByte IsDBCSLeadByteEx
CompareStringOrdinal CompareStringW CompareStringA CompareStringEx lstrcmpW lstrcmpiW lstrcmpA lstrcmpiA
SystemTimeToFileTime FileTimeToSystemTime FileTimeToDosDateTime DosDateTimeToFileTime
GetSystemTime GetLocalTime GetTimeZoneInformation GetDynamicTimeZoneInformation
GetTimeZoneInformationForYear TzSpecificLocalTimeToSystemTime SystemTimeToTzSpecificLocalTime
FileTimeToLocalFileTime LocalFileTimeToFileTime QueryUnbiasedInterruptTime
QueryUnbiasedInterruptTimePrecise QueryInterruptTimePrecise QueryInterruptTime
IsValidCodePage GetCPInfo GetCPInfoExW
lstrcpynA lstrcpynW lstrcpyA lstrcpyW lstrcatA lstrcatW lstrlenA lstrlenW
GetSystemDefaultLangID GetUserDefaultLangID GetSystemDefaultUILanguage GetUserDefaultUILanguage
GetUserDefaultLCID ConvertDefaultLocale GetSystemDefaultLCID LCIDToLocaleName LocaleNameToLCID
GetSystemDefaultLocaleName GetUserDefaultLocaleName GetThreadLocale SetThreadLocale
GetThreadUILanguage SetThreadUILanguage SetThreadPreferredUILanguages GetThreadPreferredUILanguages
GetSystemPreferredUILanguages GetUserPreferredUILanguages IsValidLocaleName GetUserGeoID GetGeoInfoW
IsValidLocale ResolveLocaleName EnumSystemLocalesW EnumSystemLocalesA EnumSystemLocalesEx
GetLocaleInfoA ExpandEnvironmentStringsA CreateDirectoryA
GetTempPathA GetTempFileNameA GetEnvironmentVariableA VerSetConditionMask VerifyVersionInfoW VerifyVersionInfoA
GetLocaleInfoEx GetLocaleInfoW VerLanguageNameW AreFileApisANSI GetStringTypeW GetStringTypeExW
GetStringTypeA GetStringTypeExA LCMapStringEx LCMapStringW IdnToAscii IdnToUnicode
""".split()


def shared(work, src, cc, run, unit, sources, exports):
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    units = []
    for name in sources:
        obj = work / (unit + '-' + name.replace('/', '-') + '.bc')
        run(*cc, '-emit-llvm', '-Wno-tautological-constant-out-of-range-compare', '-I', work, '-I', src / 'win32', '-D__declspec(x)=WXE_##x',
            '-DWXE_dllexport=', '-DWXE_dllimport=', '-DWXE_noreturn=__attribute__((noreturn))',
            '-DWXE_noinline=__attribute__((noinline))', src / (name + '.c'), '-o', obj)
        units.append(obj)
    run('llvm-link-' + version, *units, '-o', work / (unit + '-all.bc'))
    code = work / (unit + '.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(exports), work / (unit + '-all.bc'), '-o', code)
    run(*cc, code, '-o', work / (unit + '.obj'))


def kernel(work, src, cc, run):
    for name in ('nls', 'codepages'):
        run(sys.executable, '-B', src / 'win32' / (name + '.py'), work / (name + '.inc'))
    resources = (src / 'win32/resource.c').read_text().replace('"pause"', '"yield"')
    (work / 'resources.c').write_text(resources)
    # PE32+ layouts are shared for these helpers. Avoid changing the
    # compiler's architecture macros in public headers or unrelated sources.
    for file in ('nls', 'stream'):
        text = (src / 'win32' / (file + '.c')).read_text()
        (work / (file + '.c')).write_text(text.replace('#ifdef _M_X64', '#ifdef _WIN64'))
    shared(work, src, cc, run, 'version_check', [str(work / 'nls')], ['RtlVerifyVersionInfo', 'VerSetConditionMask'])
    memory = (src / 'win32/memory_status.c').read_text()
    # Stack bounds use X18 in kernel_ext.c. CPUID has no ARM64 equivalent.
    (work / 'memory.c').write_text(memory[:memory.index('// StackBase')] +
        memory[memory.index('#ifdef _M_IX86'):memory.index('int WIN(IsProcessorFeaturePresent,')] +
        memory[memory.index('int __stdcall GetProcessAffinityMask('):])
    shared(work, src, cc, run, 'common', [str(work / 'resources'), 'kernel64', 'strings', 'secur32', 'win32/calendar',
                                         'win32/system64', 'win32/priority_boost', 'win32/remote64', 'win32/legacy_files64',
                                         'win32/codepages', 'win32/toolhelp', 'win32/format', str(work / 'nls'),
                                         str(work / 'stream'), str(work / 'memory')], KERNEL)


def contract_probe(work, run):
    # Force a real API-set import, without installing a duplicate host DLL.
    definition = work / 'contract.def'
    definition.write_text('LIBRARY api-ms-win-core-sysinfo-l1-1-0.dll\nEXPORTS\nGetSystemTime\n')
    run('llvm-dlltool', '-m', 'arm64', '-d', definition, '-l', work / 'contract.lib')


def contracts(repo, expected, available):
    # Fileless API sets resolve by family, not by the DLL in the Intel route.
    source = (repo / 'kernel/src/task/loader/windows/api_set.rs').read_text()
    hosts = re.findall(r'\("([\w-]+)", "(\w+)\.dll"\)', source)
    for dll, name in expected:
        match = re.fullmatch(r'api-ms-win-(.+)-l([1-3])-([1-4])-\d{1,2}', dll)
        if not match:
            continue
        family, major, minor = match.groups()
        if family.startswith('crt-') and (major, minor) != ('1', '1'):
            continue
        for prefix, host in hosts:
            if family == prefix or family.startswith(prefix + '-'):
                if (host, name) in available:
                    yield dll, name
                break
