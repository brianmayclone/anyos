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
    # Reject application bitmap/icon controls before creating any windows.
    modeless = modeless.replace('    if (parse(data, t)) return t;', '''    if (parse(data, t)) {
        for (u32 j = 0; j < t->count; ++j)
            if (t->items[j].image) { free(t); return fail(50), NULL; }
        return t;
    }''')
    modeless = modeless.replace(section(modeless, '        if (i->image)', '        if (!focus'), '')
    modeless = modeless.replace('#include "dialog_template.h"', '')
    messages = (src / 'arm64/messages.c').read_text()
    (work / 'dialog_shared.h').write_text('\n'.join((
        section(messages, 'typedef struct {\n    uintptr_t h;', 'typedef struct { u32 tid, category'),
        'int TranslateMessage(const WinMessage *); H DispatchMessageW(const WinMessage *); H DispatchMessageA(const WinMessage *);',
        (win / 'dialog_template.h').read_text().replace('#ifdef _M_X64', '#ifdef _WIN64'),
        frame, enable,
        section(dialog, 'uintptr_t WIN(SendDlgItemMessageW,', 'u32 WIN(IsDlgButtonChecked,'),
        keys, modeless,
    )))
