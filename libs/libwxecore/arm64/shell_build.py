# SPDX-License-Identifier: MIT
"""Native shell folders, path helpers and version resources."""
import re

# Filesystem operations go through kernel32, including CreateDirectoryW.
services = {'WxeCommandLineToArgvW': 0x233}


def build(work, src, cc, run, thunks, dll):
    def compile_unit(name, unit):
        run(*cc, src / (unit + '.c'), '-o', work / (name + '.obj'))

    # The common path sources also contain functions for other DLLs.
    # Limit their reachability before COFF linking, like portable() does.
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]

    def select(group, source, functions):
        bc = work / (group + '.bc')
        run('opt-' + version, '-passes=internalize,globaldce',
            '-internalize-public-api-list=' + ','.join(functions.split()), source, '-o', bc)
        run(*cc, bc, '-o', work / (group + '.obj'))

    def helpers(unit, functions):
        name = 'shell-' + unit
        source = work / (name + '-all.bc')
        run(*cc, '-emit-llvm', '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=',
            '-DWXE_dllimport=__attribute__((dllimport))', '-DWXE_noreturn=__attribute__((noreturn))',
            src / 'win32' / (unit + '.c'), '-o', source)
        select(name, source, functions)

    # Reuse the generated Unicode case table and scalar memory routines.
    select('shell-common', work / 'all.bc', 'wxe_uppercase memcpy memset memmove')
    ansi = ('PathRemoveFileSpecA PathCombineA PathAddBackslashA PathRemoveBackslashA '
            'PathStripPathA PathFileExistsA PathIsDirectoryA PathIsRelativeA PathIsRootA '
            'PathRenameExtensionA PathAddExtensionA PathMatchSpecA')
    wide = 'StrTrimW PathAddBackslashW PathIsPrefixW PathAddExtensionW PathRenameExtensionW'
    filesystem = 'PathFileExistsW PathIsDirectoryW'
    helpers('paths_ansi', ansi)
    helpers('clr_runtime', wide)
    helpers('find', filesystem)
    helpers("system64", "PathAppendA")
    compile_unit('shell-hls', 'win32/hls')
    compile_unit('shell-path', 'arm64/shell_paths')
    thunks(work, 'stream_alias', ['SHCreateMemStream'], local='Shell_')
    dll('shlwapi', 'stream_alias shell-hls shell-path shell-paths_ansi shell-clr_runtime shell-find shell-system64 shell-common',
        ' '.join((ansi, wide, filesystem, 'PathAppendA SHCreateMemStream=Shell_SHCreateMemStream,@12')), ['kernel32'])
    compile_unit('shell-folders', 'arm64/shell')
    dll('shell32', 'shell-folders shell-common', '', ['kernel32', 'ole32', 'ntdll'])
    folders = ['SHGetFolderPathA', 'SHGetFolderPathW']
    thunks(work, 'folder_alias', folders, local='Folder_')
    dll('shfolder', 'folder_alias', ' '.join(f'{f}=Folder_{f}' for f in folders), ['shell32'])
    compile_unit('shell-version', 'win32/version')
    thunks(work, 'version_alias', ['VerLanguageNameW'], local='Version_')
    dll('version', 'shell-version shell-common version_alias', 'VerLanguageNameW=Version_VerLanguageNameW', ['kernel32'])


def resource(work, run):
    """Embed a known VERSIONINFO resource in the version probe itself."""
    rc = work / 'shell-version.rc'
    res = work / 'shell-version.res'
    rc.write_text("""1 VERSIONINFO
FILEVERSION 1,2,3,42
PRODUCTVERSION 4,5,6,7
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "anyOS ARM64"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
""")
    run('llvm-rc', '/no-preprocess', '/fo', res, rc)
    return res
