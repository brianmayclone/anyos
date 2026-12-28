# SPDX-License-Identifier: MIT
"""Compile the shared CRT math sources, replacing x87/SSE operations on ARM64."""
from pathlib import Path
import re
from security_build import section


def primitives(work, run):
    # The same rust-src installation used for -Zbuild-std includes libm.
    # Only the primitives that the shared implementation asks x87 to compute
    # are linked. The public ABI, argument checks and errno remain in C.
    root = Path(run('rustc', '--print', 'sysroot').strip())
    libm = root / 'lib/rustlib/src/rust/library/compiler-builtins/libm'
    if not (libm / 'Cargo.toml').is_file():
        raise RuntimeError(f'Expected libm in the ARM64 rust-src toolchain at {libm}')
    folder = work / 'math'
    folder.mkdir(exist_ok=True)
    manifest = folder / 'Cargo.toml'
    manifest.write_text(f'''[package]
name = "wxe_math"
version = "0.1.0"
edition = "2021"
[lib]
path = "primitives.rs"
crate-type = ["staticlib"]
[dependencies]
libm = {{ path = "{libm.as_posix()}" }}
[profile.release]
panic = "abort"
lto = true
codegen-units = 1
[workspace]
''')
    rust = ['#![no_std]', '#[panic_handler]',
            'fn panic(_: &core::panic::PanicInfo) -> ! { unsafe { core::arch::asm!("brk #0", options(noreturn)) } }']
    declarations = []
    for name in 'exp log log2 log10 sin cos pow atan2 fmod'.split():
        args = ['x', 'y'] if name in ('pow', 'atan2', 'fmod') else ['x']
        params = ', '.join(a + ': f64' for a in args)
        rust.append(f'#[no_mangle] pub extern "C" fn arm_{name}({params}) -> f64 {{ libm::{name}({", ".join(args)}) }}')
        declarations.append(f'double arm_{name}({", ".join(["double"] * len(args))});')
    (folder / 'primitives.rs').write_text('\n'.join(rust))
    target = 'aarch64-pc-windows-msvc'
    run('cargo', 'build', '--offline', '--quiet', '-j1', '--manifest-path', manifest,
        '--target-dir', folder, '--target', target, '-Zbuild-std=core', '--release')
    (folder / target / 'release/wxe_math.lib').replace(work / 'wxe_math.lib')
    return '\n'.join(declarations)


def sources(work, src, run):
    win = src / 'win32'
    math = (win / 'math.c').read_text()
    hyper = (win / 'math_hyperbolic.c').read_text()

    def change(first, after, replacement):
        nonlocal math
        math = math.replace(section(math, first, after), replacement + '\n')

    change('// FLT_ROUNDS', 'static double range(', '''
CRT int __fpe_flt_rounds(void) {
    static const int modes[] = {1, 2, 3, 0};
    uint64_t fpcr;
    __asm__ volatile("mrs %0, fpcr" : "=r"(fpcr));
    return modes[(fpcr >> 22) & 3];
}
static u32 fp_status(int clear) {
    uint64_t f;
    __asm__ volatile("mrs %0, fpsr" : "=r"(f));
    if (clear) __asm__ volatile("msr fpsr, %0" :: "r"(f & ~0x9full));
    // IOC, DZC, OFC, UFC, IXC and IDC in Windows _SW_* order.
    return (f & 1) << 4 | (f & 2) << 2 | (f & 4) | (f & 8) >> 2 |
           (f & 16) >> 4 | (f & 128) << 12;
}''')
    strings = (src / 'strings.c').read_text()
    status = section(strings, 'EXPORT uint32_t _clearfp(', '#endif').replace('EXPORT ', 'CRT ')
    change('// Split the binary exponent', '    if (out == 0 || out ==', '''
static double exponential(double x, double y, int natural) {
    double out = natural ? arm_exp(y) : arm_pow(x, y);''')
    change('CRT double ldexp(', 'CRT double scalbn(', 'double ldexp(double, int);')
    change('    double out;\n    if (base == 2)', 'CRT double log2(', '''
    return base == 2 ? arm_log2(x) : base == 10 ? arm_log10(x) : arm_log(x);
}''')
    change('// Keep the x87 control-word', 'CRT double ceil(', '''
static double integral(double x, u16 mode) {
    return mode == 0x800 ? __builtin_ceil(x) : mode == 0x400 ? __builtin_floor(x) : __builtin_trunc(x);
}''')
    change('    double out;\n    __asm__ volatile("fldl %1; fsqrt', 'CRT float floorf(', '    return __builtin_sqrt(x);\n}')
    change('    double s, c;\n    __asm__', '    if (q & 1)', '    double s = arm_sin(magnitude.x), c = arm_cos(magnitude.x);')
    change('    double out;\n    __asm__ volatile("fldl %1; fldl %2; fpatan', 'CRT double atan(', '    return arm_atan2(y, x);\n}')
    change('    double out;\n    __asm__ volatile("fldl %2; fldl %1; 1: fprem', 'CRT float sinf(', '    return arm_fmod(x, y);\n}')
    hyper = hyper.replace(section(hyper, 'static double root(', 'static double domain('),
                          'static double root(double x) { return __builtin_sqrt(x); }\n')
    hyper = hyper.replace(section(hyper, 'static int fused(', 'CRT double log1p('), '''
CRT double fma(double x, double y, double z) { return __builtin_fma(x, y, z); }
CRT float fmaf(float x, float y, float z) { return __builtin_fmaf(x, y, z); }
''')
    # ceilf is a single instruction in the Intel leaf table.
    math += '\nCRT float ceilf(float x) { return __builtin_ceilf(x); }\n'
    (work / 'math.c').write_text(primitives(work, run) + '\n' + math + '\n' + status)
    (work / 'math_hyperbolic.c').write_text(hyper)


def exports(src):
    names = {'_statusfp', '_clearfp', 'ceilf'}
    for unit in ('math', 'math_hyperbolic'):
        text = (src / 'win32' / (unit + '.c')).read_text()
        names.update(re.findall(r'^CRT \w+ (\w+)\(', text, re.M))
    return ' '.join(sorted(names))


def aliases(manifest, crt):
    names = set(crt.split())
    result = ['_hypot=hypot', 'log2l=log2', 'log1pl=log1p', 'expm1l=expm1']
    for dll, name, route in manifest:
        if dll == 'api-ms-win-crt-private-l1-1-0' and name.startswith('_o_'):
            target = route.partition('!')[2]
            if target in names:
                result.append(f'{name}={target}')
    return ' '.join(result)


def probe(work, tests, run):
    for family, names in [('math', 'sin powf log10'), ('private', '_o__aligned_malloc _o__aligned_free _o_ceilf _o_wcscat_s')]:
        definition = work / (family + '.def')
        definition.write_text(f'LIBRARY api-ms-win-crt-{family}-l1-1-0.dll\nEXPORTS\n' +
                              '\n'.join(names.split()) + '\n')
        run('llvm-dlltool', '-m', 'arm64', '-d', definition, '-l', work / (family + '.lib'))
    paths = (tests.parent / 'windows_ucrt_strings.h').read_text()
    shared = (tests.parent / 'windows_ucrt_numbers.h').read_text()
    (work / 'math_probe.h').write_text('\n'.join((
        section(paths, '__declspec(dllimport) int _wmakepath_s(', 'static int test_crt_strings('),
        section(shared, 'IMPORT double sin(double);', 'IMPORT int _strnicmp_l'),
        'static int shared_math(void) { union { double x; uint64_t bits; } value;',
        section(shared, '    *_errno() = 0;\n    if (pow(-2, 3)', '    unsigned draws[4];'),
        '    return 0;\n}',
    )))
