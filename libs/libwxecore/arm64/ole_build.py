# SPDX-License-Identifier: MIT
from kernel_build import shared
import activation_build

services = {'WxeCreateGuid': 0x29d}
APARTMENT = """CoInitialize CoInitializeEx CoUninitialize CoGetApartmentType
CoIncrementMTAUsage CoDecrementMTAUsage OleInitialize OleUninitialize
GetErrorInfo SetErrorInfo CoRegisterMessageFilter""".split()
GUID = 'StringFromGUID2 StringFromCLSID StringFromIID'.split()
STRINGS = """WindowsCreateString WindowsCreateStringReference WindowsDeleteString
WindowsDuplicateString WindowsConcatString WindowsGetStringLen WindowsGetStringRawBuffer
WindowsIsStringEmpty WindowsStringHasEmbeddedNull WindowsCompareStringOrdinal
RoInitialize RoUninitialize""".split()


def build(work, src, cc, run, thunks, dll):
    activation_build.build(work, src, cc, run)
    source = (src / 'com.c').read_text()
    start = source.index('enum { BAD_CLASS =')
    end = source.index('static const struct {', start)
    (work / 'parse_guid.h').write_text(source[start:end])
    run(*cc, '-I', work, src / 'arm64/ole.c', '-o', work / 'ole.obj')
    # In-process server references remain pinned across apartment teardown.
    apartment = (src / 'apartment.c').read_text().replace('movq %%gs:0x30, %0', 'mov %0, x18')
    unit = work / 'apartments.c'
    unit.write_text(apartment)
    shared(work, src, cc, run, 'ole_shared', ['strings', str(unit.with_suffix(''))], APARTMENT + GUID)
    streams = ['CreateStreamOnHGlobal', 'GetHGlobalFromStream']
    thunks(work, 'streams', streams, local='Stream_')
    dll('ole32', 'ole activation ole_shared streams',
        ' '.join(APARTMENT + GUID + [f'{name}=Stream_{name}' for name in streams]),
        ['kernel32', 'ntdll', 'ucrtbase'])
    classes = ('CoRegisterClassObject CoRevokeClassObject CoSuspendClassObjects CoResumeClassObjects '
               'CoAddRefServerProcess CoReleaseServerProcess').split()
    aliases = classes + APARTMENT + GUID + ["CoCreateInstance", "CoCreateInstanceEx", "CoGetClassObject"] + 'CoCreateGuid CoTaskMemAlloc CoTaskMemFree CoTaskMemRealloc CLSIDFromString IIDFromString'.split()
    thunks(work, 'ole_aliases', aliases, local='Ole_')
    shared(work, src, cc, run, 'winrt', ['win32/winrt'], STRINGS)
    dll('combase', 'winrt ole_aliases', ' '.join([f'{name}=Ole_{name}' for name in aliases] + STRINGS), ['ole32', 'kernel32', 'ntdll'])
