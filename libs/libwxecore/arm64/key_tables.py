# SPDX-License-Identifier: MIT
"""The tables of the keyboard layouts of anyOS, for user32 and kernel32."""


def generate(work, src, run):
    # The table generator of the Intel build, run on the host.
    generator = work / 'layouts.rs'
    generator.write_text(f'#[path = r"{src}/keyboard_tables.rs"] mod tables;\n'
                         'fn main() { tables::generate(); }\n')
    run('rustc', '--edition=2021', generator, '-o', work / 'layouts')
    run('env', f'OUT_DIR={work}', work / 'layouts')
