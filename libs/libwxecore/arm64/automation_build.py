# SPDX-License-Identifier: MIT
"""OLE Automation on ARM64 uses the PE32+ layouts and public import ordinals."""
import re

from kernel_build import shared


def build(work, src, cc, run, dll):
    # The x64 build forwards the extended conversions through wxegdi.
    # Here both halves of VariantChangeType live in oleaut32, so the
    # locale-independent WxeVariantChange stays private to this DLL.
    exports = []
    roots = ['_fltused']
    for line in (src / 'oleaut32.def').read_text().splitlines():
        match = re.fullmatch(r'\s*(\w+)(?:=wxegdi\.(\w+))?\s+@(\d+)', line)
        if not match:
            continue
        name, implementation, ordinal = match.groups()
        if 'Dec' in name:
            # DECIMAL is already compiled separately by build-wxe-user.
            exports.append(f'{name},@{ordinal}')
            continue
        if not (name.startswith(('Sys', 'Var', 'SafeArray')) or name in {
                'DispGetParam', 'DispGetIDsOfNames', 'DispInvoke', 'CreateErrorInfo'}):
            continue
        symbol = implementation or name
        roots.append(symbol)
        alias = f'{name}={symbol}' if symbol != name else name
        exports.append(f'{alias},@{ordinal}')
    shared(work, src, cc, run, 'automation',
           ['win32/automation', 'win32/automation64', 'win32/automation_strings64',
            'win32/strtod'], roots)
    dll('oleaut32', 'decimal64 automation', ' '.join(exports), ['kernel32', 'ucrtbase'])
