# SPDX-License-Identifier: MIT
"""Native GUI DLLs. Service IDs come from the compositor's shared ABI."""
import key_tables
import re
from gdi_build import build_gdi
import gdiplus_build
import dialog_build
from kernel_build import shared

# Wxe-prefixed import names and corresponding libwxeui constants.
UI = {
    'SetWindowTextA': 'SET_TEXT_A', 'SetWindowTextW': 'SET_TEXT_W',
    'GetWindowTextA': 'GET_TEXT_A', 'GetWindowTextW': 'GET_TEXT_W',
    'GetWindowTextLengthA': 'TEXT_LENGTH_A', 'GetWindowTextLengthW': 'TEXT_LENGTH_W',
    'SetFocus': 'SET_FOCUS', 'GetFocus': 'GET_FOCUS',
    'RaiseWindow': 'BRING_TO_TOP', 'OpenFileNameW': 'OPEN_FILE_W',
    'SaveFileNameW': 'SAVE_FILE_W', 'DialogError': 'DIALOG_ERROR',
    'WindowRelation': 'WINDOW_RELATION', 'EnableWindow': 'ENABLE_WINDOW',
    'SetWindowPos': 'SET_POS', 'WindowStyle': 'WINDOW_STYLE', 'ClientFrame': 'CLIENT_FRAME',
    'RelatedWindow': 'RELATED_WINDOW', 'IsWindowEnabled': 'IS_ENABLED',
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
    'GetNextDlgTabItem': 'NEXT_DLG_TAB', 'GetKeyState': 'KEY_STATE',
    'GetForegroundWindow': 'GET_FOREGROUND', 'GetTopWindow': 'TOP_WINDOW',
    'UnregisterClassW': 'UNREGISTER_W', 'UnregisterClassA': 'UNREGISTER_A',
    'GetWindowRect': 'GET_WINDOW_RECT', 'GetSystemMetrics': 'METRICS',
    'GetParent': 'GET_PARENT', 'IsWindowVisible': 'IS_VISIBLE',
    'GetDlgItem': 'GET_DLG_ITEM',
    'GetDpiForWindow': 'WINDOW_DPI', 'GetDpiForSystem': 'SYSTEM_DPI',
    'ClientToScreen': 'CLIENT_TO_SCREEN', 'ScreenToClient': 'SCREEN_TO_CLIENT',
    'GetCursorPos': 'CURSOR_POS', 'GetSysColor': 'SYSTEM_COLOR',
}
GDI = 'GetDC GetWindowDC ReleaseDC FillRect FrameRect InvertRect GetSysColorBrush DrawTextA DrawTextW DrawTextExW'
SUBCLASS = 'SetWindowSubclass GetWindowSubclass RemoveWindowSubclass DefSubclassProc'
CLASSES = 'GetClassNameA GetClassNameW RegisterClassExW RegisterClassExA RegisterClassW RegisterClassA'


def ui_services(repo):
    source = (repo / 'libs/libwxeui/src/lib.rs').read_text()
    ids = dict(re.findall(r'^pub const (\w+): u32 = (0x[\da-f]+);', source, re.M))
    numbers = {'Wxe' + k: int(ids[v], 16) for k, v in (UI | FORWARD).items()}
    numbers.update(WxeMessageBoxW=0x10c, WxePeers=0x317, WxeKeyboardLayout=0x2a5, WxeWaitNews=0x333, WxeTell=0x334, WxeMapViewOfFile=0x26e,
                   WxeUnmapViewOfFile=0x26f)
    return numbers


def build_ui(work, src, cc, run, thunks, dll):
    window_queries(work, src)
    dialog_build.dialogs(work, src)
    exports = build_gdi(work, src, cc)
    dll('gdi32', 'gdi', exports, ['kernel32', 'ntdll'])
    plus = gdiplus_build.build(work, src, cc, run)
    dll('gdiplus', 'gdiplus', plus, ['gdi32', 'kernel32', 'ntdll', 'ucrtbase', 'wxe_jpeg'])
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
    for unit in ('window', 'messages', 'controls', 'list_box'):
        run(*cc, '-I', work, src / 'arm64' / (unit + '.c'), '-o', work / (unit + '.obj'))
    # InvalidateRect lives in this DLL. Keep the shared menu tree and
    # MENUITEMINFO implementation, using the ARM spin-loop instruction.
    menu = (src / 'win32/menu.c').read_text().replace('"pause"', '"yield"')
    menu = menu.replace('DISPATCH_IMPORT int __stdcall InvalidateRect', 'extern int __stdcall InvalidateRect')
    (work / 'menu.c').write_text(menu)
    run(*cc, '-I', src / 'win32', work / 'menu.c', '-o', work / 'menu.obj')
    run(*cc, src / 'win32/edit_lines.c', '-o', work / 'edit_lines.obj')
    run(*cc, src / 'win32/window_text.c', '-o', work / 'window_text.obj')
    thunks(work, 'ui-forward', [*FORWARD, 'MessageBoxW'], prefix='Wxe')
    # Distinct internal names keep references from binding to the same DLL.
    def aliases(unit, names):
        thunks(work, unit, names.split(), local='UI_')
        return ' '.join(f'{name}=UI_{name}' for name in names.split())
    icons = 'LoadIconW LoadIconA LoadBitmapW LoadBitmapA DestroyIcon GetIconInfo LoadCursorW'
    zlib = ['../../third_party/libgit2/deps/zlib/' + name
            for name in ('inflate', 'inftrees', 'inffast', 'crc32', 'adler32', 'zutil')]
    source = (src / 'win32/icons.c').read_text().replace('"pause"', '"yield"')
    (work / 'icon_source.c').write_text(source)
    shared(work, src, [*cc, '-DZ_SOLO='], run, 'icons',
           [str(work / 'icon_source'), 'win32/png', *zlib], icons.split() + ['wxe_present_icon'])
    dll('user32', 'class icons window list_box window_text edit_lines menu messages ui-forward paint keyboard key_map',
        ' '.join([CLASSES, icons, 'MessageBoxW', keyboard(work, src, cc, run, version), *FORWARD, aliases('paint', GDI)]),
        ['gdi32', 'kernel32', 'ntdll', 'ucrtbase'])
    common = ('ChooseColorA ChooseColorW ChooseFontA ChooseFontW CommDlgExtendedError '
              'GetOpenFileNameA GetOpenFileNameW GetSaveFileNameA GetSaveFileNameW')
    # The shared dialog headers guard their pointer-sized slots with _M_X64.
    shared(work, src, [*cc, '-D_M_X64=100'], run, 'common_dialog',
           ['win32/dialog_owner', 'win32/ansi_dialogs64', 'win32/color_dialog', 'arm64/font_dialog'],
           common.split())
    dll('comdlg32', 'common_dialog', common, ['user32', 'gdi32', 'kernel32', 'ntdll', 'ucrtbase'])
    dll('comctl32', 'controls subclass', aliases('subclass', SUBCLASS),
        ['user32', 'kernel32'])


def keyboard(work, src, cc, run, version):
    key_tables.generate(work, src, run)
    names = ('GetKeyboardLayout GetKeyboardLayoutList GetKeyboardLayoutNameW GetKeyboardLayoutNameA '
             'ToUnicode ToUnicodeEx VkKeyScanW VkKeyScanExW')
    key_map = ('MapVirtualKeyW MapVirtualKeyA MapVirtualKeyExW MapVirtualKeyExA '
               'GetKeyNameTextA GetKeyNameTextW')
    # Drop GetKeyState, which depends on the message queue and async input.
    run(*cc, '-I', work, '-emit-llvm', src / 'arm64/keyboard.c', '-o', work / 'keys.bc')
    run('opt-' + version, '-passes=internalize,globaldce',
        '-internalize-public-api-list=' + ','.join(names.split()),
        work / 'keys.bc', '-o', work / 'keyboard.bc')
    run(*cc, work / 'keyboard.bc', '-o', work / 'keyboard.obj')
    run(*cc, '-I', work, '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=',
        '-DWXE_dllimport=__attribute__((dllimport))', src / 'win32/key_map.c', '-o', work / 'key_map.obj')
    return names + ' ' + key_map


def build_layouts(work, src, cc, run, dll):
    # Each DLL has a single public descriptor, independent of the active HKL.
    run(*cc, '-ffunction-sections', '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=',
        '-DWXE_dllimport=__attribute__((dllimport))', src / 'win32/keyboard_dll.c',
        '-o', work / 'layout.obj')
    for name, language in [('kbdus', 'Us'), ('kbdgr', 'German'), ('kbdsg', 'Swiss'),
                           ('kbdfr', 'French'), ('kbdpl1', 'Polish')]:
        dll(name, 'layout', 'KbdLayerDescriptor=WxeKeyboard' + language, ['user32', 'kernel32', 'ntdll'])


def window_queries(work, src):
    """Reuse the PE32+ class store and the window table owned by ARM64 USER32."""
    shared = src / 'win32'

    def part(file, first, after):
        text = (shared / file).read_text()
        start = text.index(first)
        return text[start:text.index(after, start)]

    # ARM64 does not expose CBT hooks. Keep the shared focus state machine
    # and its reentrancy checks around application callbacks.
    focus = (shared / 'focus64.h').read_text()
    focus = focus.replace('    if (h != old && run_hook(CBT_HOOK, CBT_FOCUS, h, old)) return 0;', '')
    (work / 'focus.h').write_text(focus)

    # Only the read-only peer metadata query is needed for class and owner
    # lookups. The kernel checks the caller and resolves the window handle.
    messages = 'messages.c'
    ancestor = part(messages, 'uintptr_t WIN(GetAncestor,', '// DragAcceptFiles')
    ancestor = ancestor.replace('#ifdef _M_X64', '#ifdef _WIN64')
    # No cross-process embedding on ARM64. Local WS_CHILD links live in
    # Window64.parent throughout the lifetime of the window.
    ancestor = ancestor.replace('    sync_container(hwnd);', '')
    ancestor = ancestor.replace('window->style | (window->child_of ? 0x40000000u : 0)', 'window->style')
    queries = [
        part('controls64.h', 'enum { CONTROL_NAMES', '// Document windows of an MDI client'),
        part('peers.h', 'typedef struct {', '// Requests to the thread'),
        part('peers.h', 'DISPATCH_IMPORT uint64_t WxePeers', 'static int peer_submit('),
        part('peers.h', 'static int peer_info(', 'static size_t text_bytes('),
        part('window64.h', 'int WIN(IsIconic,', 'int WIN(IsWindow,'),
        part('dialog64.h', 'int WIN(IsWindowEnabled,', 'int WIN(EnableWindow,'),
        part('window_info64.h', 'DISPATCH_IMPORT uintptr_t WxeRelatedWindow', '// The most recently created'),
        part(messages, 'static int child_locked(', '#ifdef _M_IX86\nu32 __stdcall GetForegroundWindow'),
        ancestor,
    ]
    (work / 'window_queries.h').write_text('\n'.join(queries))

    # Keep the shared placement algorithm and Win64 WINDOWPOS layout.
    # ARM64 currently supports local windows on the calling thread.
    place = part('controls64.h', 'static u32 child_serial(uintptr_t h) {', '// A batch is owned')
    place = place.replace('b->child_of != 0', 'child_parent(b) != 0')
    place = place.replace('    int done;\n    if (!serial && by_owner(h, PLACE_WINDOW, 0, &p, &done)) return done;',
                          '    if (!serial && wxe_owner(h) != me()) return fail(1400);')
    style = (shared / 'window_style64.h').read_text()
    position = [
        part('peers.h', 'typedef struct {\n    uint64_t hwnd, after;', 'static uintptr_t control_message('),
        'typedef Window64 SizedWindow;\n#define SIZED(h) binding(h)',
        part('size_report.h', 'static int note_size(', '#undef SIZED'),
        '#undef SIZED',
        style[style.index('static void apply_style('):].replace('b->extended', 'b->ex'),
        part('window64.h', 'static void client_frame(uintptr_t h,', 'static void first_show('),
        place,
        part('controls64.h', '// A batch is owned', 'int WIN(GetAutoRotationState,')
        .replace('ensure_queue()', 'wxe_queue_init()'),
    ]
    (work / 'window_position.h').write_text('\n'.join(position))
