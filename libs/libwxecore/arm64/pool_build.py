# SPDX-License-Identifier: MIT
"""Compile the shared PE32+ thread pool as part of kernel32."""


def build(work, src, cc, run):
    # The Intel build puts the implementation in a separate DLL. On ARM64
    # every dependency is in kernel32, including the two dispatcher hooks.
    run(*cc, '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=__attribute__((dllexport))',
        '-DWXE_dllimport=', '-DWxeCloseHandle=CloseHandle',
        '-DWxeWaitForSingleObject=WaitForSingleObject',
        src / 'threadpool.c', '-o', work / 'pool.obj')
