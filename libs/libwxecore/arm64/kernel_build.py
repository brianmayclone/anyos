# SPDX-License-Identifier: MIT
"""Compile selected shared PE32+ functions. Remove unused x86 code before codegen."""
import re
import sys

KERNEL = """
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
        run(*cc, '-emit-llvm', '-Wno-tautological-constant-out-of-range-compare', '-I', work, '-D__declspec(x)=WXE_##x',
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
    shared(work, src, cc, run, 'common', ['kernel64', 'strings', 'win32/calendar',
                                         'win32/codepages', 'win32/nls'], KERNEL)
