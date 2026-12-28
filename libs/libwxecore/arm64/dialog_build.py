# SPDX-License-Identifier: MIT
"""Use the shared dialog manager with the native ARM64 window table."""
from security_build import section


def dialogs(work, src):
    win = src / 'win32'
    dialog = (win / 'dialog64.h').read_text()
    modeless = (win / 'modeless64.h').read_text()
    metrics = (src / 'system_parameters.h').read_text()
    frame = section(metrics, 'static int adjust_frame(', 'int PARAMETERS(AdjustWindowRectExForDpi,')
    frame = frame.replace('frame_metric(dpi, ', 'GetSystemMetrics(').replace('PARAMETERS(', 'WIN(')
    enable = section(dialog, 'int WIN(EnableWindow,', 'static int disabled_target(')
    enable = enable.replace('        if (wxe_elsewhere(h)) return (int)SendMessageW(h, ENABLE_CONTROL, (uintptr_t)enable, 0);', '')
    # No message filter hook chain in the ARM64 queue.
    keys = dialog[dialog.index('static int dialog_contains('):]
    keys = keys.replace(section(keys, '    WinMessage offered =', '    if (!process_dialog_key'), '')
    modeless = modeless.replace('WxeHeapSize', 'WxeRawSize').replace('"pause"', '"yield"')
    modeless = modeless.replace('frame->size', 'frame->bytes')
    modeless = modeless.replace('DISPATCH_IMPORT u32 GetDpiForSystem', 'u32 GetDpiForSystem')
    modeless = modeless.replace('DISPATCH_IMPORT int GetSystemMetrics', 'int GetSystemMetrics')
    modeless = modeless.replace('i->title,\n', '(uintptr_t)i->title,\n').replace('f->title, f->style', '(uintptr_t)f->title, f->style')
    modeless = modeless.replace('instance, NULL)', 'instance, 0)')
    classic = (win / 'classic64.h').read_text()
    (work / 'list_helpers.h').write_text(section(classic, 'static int legacy_scale(', 'static void legacy_box('))
    windows = (win / 'window64.h').read_text()
    enumeration = section(windows, 'static int enumerate_windows(', '// Another process can take')
    enumeration = enumeration.replace('&bindings[i]', '&windows[i]')
    controls = (win / 'controls64.h').read_text()
    (work / 'static_image_message.h').write_text(section(
        controls, '        if (b && !b->proc && m >= 0x170', '        if (b && b->proc && b->ending'))
    modeless = modeless.replace('#include "dialog_template.h"', '')
    messages = (src / 'arm64/messages.c').read_text()
    (work / 'dialog_shared.h').write_text('\n'.join((
        section(messages, 'typedef struct {\n    uintptr_t h;', 'typedef struct { u32 tid, category'),
        'int TranslateMessage(const WinMessage *); H DispatchMessageW(const WinMessage *); H DispatchMessageA(const WinMessage *);',
        (win / 'dialog_template.h').read_text().replace('#ifdef _M_X64', '#ifdef _WIN64'),
        frame, enable,
        section(dialog, 'uintptr_t WIN(SendDlgItemMessageW,', '// The native bridge owns built-in widgets.'),
        keys, modeless,
        'H GetWindow(H, u32); H GetForegroundWindow(void); int GetWindowLongW(H, int);',
        (win / 'window_order.h').read_text(),
        'typedef int (*EnumProc64)(uintptr_t, intptr_t);', enumeration,
        section(controls, 'DISPATCH_IMPORT int WxeRaiseWindow', '// Called with the queue lock held.'),
        section((win / 'dialog_items.h').read_text(), 'int WIN(SetDlgItemInt,', 'int WIN(CheckRadioButton,'),
    )))
