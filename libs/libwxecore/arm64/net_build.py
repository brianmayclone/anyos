# SPDX-License-Identifier: MIT
"""Compile the shared Winsock PE32+ endpoint layer for WXE ARM64."""
import re

services = dict(WxeInetCall=0x306, WxeLookupAddress=0x2a1,
                WxeNetworkInfo=0x2ae, WxeLocalHostName=0x2ac)

# Use the original ordinals for programs linked with an ordinal import lib.
# The completion queue lives in kernel32 on ARM64.
EXPORTS = """
WxeSocketCompletionModes WxeBindCompletionPort WxeCancelSocket WSAStartup WSACleanup WSAGetLastError WSASetLastError
socket WSADuplicateSocketW WSASocketA WSASocketW bind listen accept connect WSAConnect
recv recvfrom send sendto shutdown closesocket getpeername getsockname
getsockopt setsockopt ioctlsocket WSAIoctl select __WSAFDIsSet
WSASend WSASendTo WSARecv WSARecvFrom WSAGetOverlappedResult
WSACreateEvent WSASetEvent WSAResetEvent WSACloseEvent
WSAEventSelect WSAEnumNetworkEvents WSAWaitForMultipleEvents
WSALookupServiceBeginW WSALookupServiceNextW WSALookupServiceEnd
htons htonl ntohs ntohl inet_addr inet_ntoa inet_ntop inet_pton
InetNtopW InetPtonW WSAAddressToStringW WSAStringToAddressW
getaddrinfo freeaddrinfo GetAddrInfoW FreeAddrInfoW
getnameinfo gethostbyaddr getservbyname getservbyport gethostbyname gethostname GetHostNameW
""".split()


def build(work, src, cc, run, thunks, dll):
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    # The shared endpoint lock uses one x86 PAUSE; the acquire and release
    # operations on each side compile directly to their native instructions.
    source = run(*(a for a in cc if a != '-c'), '-E', '-P', src / 'ws2_32.c')
    source = source.replace('__asm__ volatile("pause")', '__builtin_arm_yield()')
    source = source.replace('__builtin_ia32_pause()', '__builtin_arm_yield()')
    source = source.replace('L"wxegdi.dll"', 'L"kernel32.dll"')
    # GetComputerNameW lives in secur32 on Intel. Pull only the local-name
    # implementation into the DLL until that module is available on ARM64.
    source = source.replace('__declspec(dllimport) int GetComputerNameW(Unit *, unsigned *);',
                            '#include <stddef.h>\n#define EXPORT\n#include "identity.h"')
    (work / 'net.c').write_text(source)
    run(*cc, '-I', src, '-emit-llvm', work / 'net.c', '-o', work / 'net.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(EXPORTS),
        work / 'net.bc', '-o', work / 'net-selected.bc')
    run(*cc, work / 'net-selected.bc', '-o', work / 'net.obj')
    ordinals = dict(re.findall(r'^\s*(\w+)\s+@(\d+)', (src / 'ws2_32.def').read_text(), re.M))
    exports = ' '.join(f'{name},@{ordinals[name]}' if name in ordinals else name for name in EXPORTS)
    dll('ws2_32', 'net', exports, ['kernel32', 'ntdll'])


def build_adapters(work, src, cc, run, dll):
    # Keep IP Helper on the shared PE32+ data layouts and live guest
    # network service. No shell, dial-up or address-change dependencies.
    win = src / 'win32'
    adapters = (win / 'adapter.c').read_text()
    unit = work / 'adapters.c'
    unit.write_text(adapters[:adapters.index('// An interface has three names')] +
                    adapters[adapters.index('u32 WIN(GetAdaptersInfo,'):adapters.index('// FIXED_INFO.')])
    run(*cc, '-I', win, unit, '-o', work / 'adapters.obj')
    dll('iphlpapi', 'adapters', imports=['ntdll'])
