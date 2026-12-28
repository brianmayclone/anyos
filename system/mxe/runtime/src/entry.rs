//! Hands control to the program.
use crate::dyld;
use std::ffi::{c_char, c_int, CString};

pub struct Vectors {
    pub argc: c_int,
    pub argv: *const *const c_char,
    pub apple: *const *const c_char,
}

static mut VECTORS: Vectors =
    Vectors { argc: 0, argv: std::ptr::null(), apple: std::ptr::null() };

pub fn vectors() -> *mut Vectors {
    &raw mut VECTORS
}

extern "C" {
    static mut environ: *const *const c_char;
}

pub unsafe fn run(program: dyld::Start, path: &str, args: Vec<CString>) -> ! {
    let leak = |list: Vec<CString>| {
        let mut v: Vec<*const c_char> = list.into_iter().map(|s| s.into_raw() as *const _).collect();
        v.push(std::ptr::null());
        &*v.leak()
    };
    let argc = args.len();
    // Without a graphics card Qt Quick is faster without the detour over Metal. A
    // program that uses Metal itself expects that Qt does so as well.
    let chosen = ["MXE_METAL", "QT_QUICK_BACKEND"].iter().any(|n| std::env::var_os(n).is_some());
    if !chosen && !dyld::program_uses("/System/Library/Frameworks/Metal.framework/") {
        std::env::set_var("QT_QUICK_BACKEND", "software");
    }
    // The kernel passes the executable path to the program this way.
    let apple = leak(vec![CString::new(format!("executable_path={path}")).unwrap_or_default()]);
    // Arguments, environment and the rest lie behind each other, each list with a
    // null at its end. Go looks for the later ones behind the arguments.
    let mut block = leak(args).to_vec();
    let mut env = environ;
    while !(*env).is_null() {
        block.push(*env);
        env = env.add(1);
    }
    block.push(std::ptr::null());
    let after = block.len();
    block.extend_from_slice(apple);
    let block: &'static [*const c_char] = block.leak();
    let (argv, envp, apple) = (&block[..], &block[argc + 1..], &block[after..]);
    *vectors() = Vectors { argc: argc as c_int, argv: argv.as_ptr(), apple: apple.as_ptr() };

    crate::sys::misc::PROGNAME = crate::sys::misc::getprogname();
    dyld::run_initializers();
    match program {
        dyld::Start::Main(main) => {
            let r = crate::arm64::call(main, &[argc, argv.as_ptr() as usize, envp.as_ptr() as usize, apple.as_ptr() as usize]);
            libc::exit(r as c_int)
        }
        dyld::Start::Raw(_) if crate::arm64::active() => crate::fail(format_args!("this kind of program is not supported")),
        dyld::Start::Raw(start) => {
            // argc, argv, NULL, envp, NULL, apple, NULL
            let mut stack = vec![argc as usize];
            stack.extend(block.iter().map(|p| *p as usize));
            // Keep the vector at the top of the real stack, 16-byte aligned.
            #[cfg(target_arch = "aarch64")]
            std::arch::asm!(
                "sub sp, sp, x9",
                "mov x10, sp",
                "2:",
                "ldr x13, [x11], #8", "str x13, [x10], #8",
                "subs x12, x12, #1", "b.ne 2b",
                "mov x29, xzr", "mov x30, xzr",
                "mov x0, xzr", "mov x1, xzr", "mov x2, xzr", "mov x3, xzr",
                "br x16",
                in("x9") std::mem::size_of_val(stack.as_slice()).next_multiple_of(16),
                in("x11") stack.as_ptr(), in("x12") stack.len(), in("x16") start,
                options(noreturn)
            );
            #[cfg(target_arch = "x86_64")]
            std::arch::asm!(
                "lea rax, [rcx * 8 + 15]", "and rax, -16", "sub rsp, rax", "and rsp, -16",
                "mov rdi, rsp", "rep movsq",
                "xor ebp, ebp", "xor eax, eax", "xor ecx, ecx", "xor edx, edx",
                "xor esi, esi", "xor edi, edi", "jmp r12",
                in("rcx") stack.len(), in("rsi") stack.as_ptr(), in("r12") start,
                options(noreturn)
            )
        }
    }
}
