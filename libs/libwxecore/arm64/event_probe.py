# SPDX-License-Identifier: MIT
"""Build the Ctrl+C test that PE32 and PE32+ share, with its library."""

LIBRARY = r'C:\\Users\\Public\\events64.dll'


def build(work, tests, cc, link, run):
    text = (tests / 'windows_console_events.c').read_text()
    if text.count(LIBRARY) != 1:
        raise ValueError('Unexpected library path in windows_console_events.c')
    # The guest test keeps all programs in one folder.
    (work / 'events.c').write_text(text.replace(LIBRARY, r'C:\\test\\wxe-events.dll'))
    # Restricted tokens are not there yet. The test leaves them out for x86.
    run(*cc, '-D_M_IX86', work / 'events.c', '-o', work / 'events.obj')
    run(*cc, tests / 'windows_console_events_dll.c', '-o', work / 'events_dll.obj')
    program, library = work / 'wxe-events.exe', work / 'wxe-events.dll'
    run(*link, '/entry:start', '/out:' + str(program), work / 'events.obj', work / 'kernel32.lib')
    run(*link, '/dll', '/noimplib', '/entry:start', '/base:0x1d0000000', '/out:' + str(library),
        work / 'events_dll.obj', work / 'kernel32.lib')
    return {'events-program': program, 'events-library': library}
