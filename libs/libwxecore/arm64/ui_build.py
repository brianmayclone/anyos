# SPDX-License-Identifier: MIT
"""Native GUI DLLs. Service IDs come from the compositor's shared ABI."""
import re
from gdi_build import build_gdi

# Wxe-prefixed import names and corresponding libwxeui constants.
UI = {
    'ClipboardSequenceNumber': 'CLIPBOARD_SEQUENCE', 'ClipboardText': 'CLIPBOARD_TEXT',
    'RegisterClassA': 'REGISTER', 'RegisterClassW': 'REGISTER_W',
    'CreateWindowExA': 'CREATE_A', 'CreateWindowExW': 'CREATE_W',
    'CreateProc': 'CREATE_PROC', 'DestroyWindow': 'DESTROY',
    'WindowProc': 'GET_WINDOW', 'WindowClassAtom': 'WINDOW_CLASS_ATOM',
    'WindowOwner': 'WINDOW_OWNER', 'SendA': 'SEND_A', 'SendW': 'SEND_W',
    'TryMessage': 'TRY_MESSAGE', 'PostQuit': 'QUIT', 'TranslateMessage': 'TRANSLATE',
    'InvalidateRect': 'INVALIDATE', 'ValidateRect': 'VALIDATE_RECT',
    'UpdateRegion': 'UPDATE_REGION', 'ShowWindow': 'SHOW',
    'GetSurface': 'GET_DC', 'GetClientRect': 'GET_RECT', 'GetDisplayCaps': 'DISPLAY_CAPS',
    'SetDIBitsToDevice': 'BLIT', 'ControlPixels': 'CONTROL_PIXELS',
    'GetSysColor': 'SYSTEM_COLOR', 'DrawTextMask': 'DRAW_TEXT',
}
FORWARD = {
    'UnregisterClassW': 'UNREGISTER_W', 'UnregisterClassA': 'UNREGISTER_A',
    'GetWindowRect': 'GET_WINDOW_RECT', 'GetSystemMetrics': 'METRICS',
    'GetParent': 'GET_PARENT', 'IsWindowVisible': 'IS_VISIBLE',
    'GetDlgItem': 'GET_DLG_ITEM', 'SetFocus': 'SET_FOCUS', 'GetFocus': 'GET_FOCUS',
    'GetDpiForWindow': 'WINDOW_DPI', 'GetDpiForSystem': 'SYSTEM_DPI',
    'SetWindowTextA': 'SET_TEXT_A', 'SetWindowTextW': 'SET_TEXT_W',
    'GetWindowTextA': 'GET_TEXT_A', 'GetWindowTextW': 'GET_TEXT_W',
    'GetWindowTextLengthA': 'TEXT_LENGTH_A', 'GetWindowTextLengthW': 'TEXT_LENGTH_W',
    'ClientToScreen': 'CLIENT_TO_SCREEN', 'ScreenToClient': 'SCREEN_TO_CLIENT',
    'GetCursorPos': 'CURSOR_POS', 'GetSysColor': 'SYSTEM_COLOR',
}
GDI = 'GetDC GetWindowDC ReleaseDC FillRect FrameRect InvertRect GetSysColorBrush DrawTextA DrawTextW DrawTextExW'
SUBCLASS = 'SetWindowSubclass GetWindowSubclass RemoveWindowSubclass DefSubclassProc'
CLASSES = 'RegisterClassExW RegisterClassExA RegisterClassW RegisterClassA'


def ui_services(repo):
    source = (repo / 'libs/libwxeui/src/lib.rs').read_text()
    ids = dict(re.findall(r'^pub const (\w+): u32 = (0x[\da-f]+);', source, re.M))
    numbers = {'Wxe' + k: int(ids[v], 16) for k, v in (UI | FORWARD).items()}
    numbers.update(WxeKeyboardLayout=0x2a5, WxeWaitNews=0x333, WxeTell=0x334, WxeMapViewOfFile=0x26e,
                   WxeUnmapViewOfFile=0x26f)
    return numbers


def build_ui(work, src, cc, run, thunks, dll):
    exports = build_gdi(work, src, cc)
    dll('gdi32', 'gdi', exports, ['kernel32', 'ntdll'])
    # Select registration and class storage from the shared PE32+ unit.
    # This excludes derived x86 controls and their desktop dependencies.
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]
    run(*cc, '-emit-llvm', '-Wno-excess-initializers', '-D__declspec(x)=WXE_##x',
        '-DWXE_dllexport=', '-DWXE_dllimport=__attribute__((dllimport))',
        '-DWXE_noreturn=__attribute__((noreturn))', src / 'win32/window_class.c',
        '-o', work / 'wc.bc')
    names = CLASSES + ' wxe_class_info wxe_class_background'
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(names.split()),
        work / 'wc.bc', '-o', work / 'class.bc')
    run(*cc, work / 'class.bc', '-o', work / 'class.obj')
    for unit in ('window', 'messages', 'controls'):
        run(*cc, src / 'arm64' / (unit + '.c'), '-o', work / (unit + '.obj'))
    thunks(work, 'ui-forward', FORWARD, prefix='Wxe')
    # Distinct internal names keep references from binding to the same DLL.
    def aliases(unit, names):
        thunks(work, unit, names.split(), local='UI_')
        return ' '.join(f'{name}=UI_{name}' for name in names.split())
    dll('user32', 'class window messages ui-forward paint keyboard',
        ' '.join([CLASSES, keyboard(work, src, cc, run, version), *FORWARD, aliases('paint', GDI)]),
        ['gdi32', 'kernel32', 'ntdll', 'ucrtbase'])
    dll('comctl32', 'controls subclass', aliases('subclass', SUBCLASS),
        ['user32', 'kernel32'])


def keyboard(work, src, cc, run, version):
    # Run the same table generator as the Intel build on the host.
    generator = work / 'layouts.rs'
    generator.write_text(f'#[path = r"{src}/keyboard_tables.rs"] mod tables;\n'
                         'fn main() { tables::generate(); }\n')
    run('rustc', '--edition=2021', generator, '-o', work / 'layouts')
    run('env', f'OUT_DIR={work}', work / 'layouts')
    names = ('GetKeyboardLayout GetKeyboardLayoutList GetKeyboardLayoutNameW GetKeyboardLayoutNameA '
             'MapVirtualKeyW MapVirtualKeyA GetKeyNameTextA GetKeyNameTextW '
             'ToUnicode ToUnicodeEx VkKeyScanW VkKeyScanExW')
    # Drop GetKeyState, which depends on the message queue and async input.
    run(*cc, '-I', work, '-emit-llvm', src / 'arm64/keyboard.c', '-o', work / 'keys.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(names.split()),
        work / 'keys.bc', '-o', work / 'keyboard.bc')
    run(*cc, work / 'keyboard.bc', '-o', work / 'keyboard.obj')
    return names


def build_layouts(work, src, cc, run, dll):
    # Each DLL has a single public descriptor, independent of the active HKL.
    run(*cc, '-ffunction-sections', '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=',
        '-DWXE_dllimport=__attribute__((dllimport))', src / 'win32/keyboard_dll.c',
        '-o', work / 'layout.obj')
    for name, language in [('kbdus', 'Us'), ('kbdgr', 'German'), ('kbdsg', 'Swiss'),
                           ('kbdfr', 'French'), ('kbdpl1', 'Polish')]:
        dll(name, 'layout', 'KbdLayerDescriptor=WxeKeyboard' + language, ['user32', 'kernel32', 'ntdll'])
