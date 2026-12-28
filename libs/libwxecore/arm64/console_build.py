# SPDX-License-Identifier: MIT
"""Compile the shared PE32+ terminal implementation into kernel32."""
from kernel_build import shared
from key_tables import generate

EXPORTS = """
GetConsoleCP GetConsoleOutputCP SetConsoleCP SetConsoleOutputCP
GetConsoleScreenBufferInfo SetConsoleScreenBufferSize GetLargestConsoleWindowSize
SetConsoleTextAttribute SetConsoleCursorPosition SetConsoleCursorInfo GetConsoleCursorInfo
FillConsoleOutputCharacterA FillConsoleOutputCharacterW
SetConsoleTitleA SetConsoleTitleW GetConsoleTitleA GetConsoleTitleW
GetNumberOfConsoleInputEvents FlushConsoleInputBuffer
PeekConsoleInputA PeekConsoleInputW ReadConsoleInputA ReadConsoleInputW
ReadConsoleA ReadConsoleW GetConsoleProcessList GetCurrentConsoleFontEx
AllocConsole FreeConsole SetConsoleCtrlHandler GenerateConsoleCtrlEvent
""".split()


def build(work, src, cc, run):
    # shared() removes all other entry points, including user32 key queries
    # and operations without a corresponding terminal backend.
    (work / 'console_exports.h').write_text(''.join(
        f'#pragma comment(linker, "/export:{name}")\n' for name in EXPORTS))
    generate(work, src, run)
    shared(work, src, cc, run, 'console', [
        'arm64/console', 'win32/console', 'win32/console_line',
        'win32/console_input', 'win32/console_window', 'win32/console_events',
        'win32/key_map',
    ], EXPORTS)
    return work / 'console.obj'
