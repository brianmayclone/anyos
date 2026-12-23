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
    let argv = leak(args);
    // The kernel passes the executable path to the program this way.
    let apple = leak(vec![CString::new(format!("executable_path={path}")).unwrap_or_default()]);
    *vectors() = Vectors { argc: argc as c_int, argv: argv.as_ptr(), apple: apple.as_ptr() };

    dyld::run_initializers();
    match program {
        dyld::Start::Main(main) => {
            let main: unsafe extern "C" fn(c_int, *const *const c_char, *const *const c_char, *const *const c_char) -> c_int =
                std::mem::transmute(main);
            libc::exit(main(argc as c_int, argv.as_ptr(), environ, apple.as_ptr()))
        }
        dyld::Start::Raw(start) => {
            // argc, argv, NULL, envp, NULL, apple, NULL
            let mut stack = vec![argc as usize];
            stack.extend(argv.iter().map(|p| *p as usize));
            let mut env = environ;
            while !(*env).is_null() {
                stack.push(*env as usize);
                env = env.add(1);
            }
            stack.push(0);
            stack.extend(apple.iter().map(|p| *p as usize));
            // Keep the vector at the top of the real stack, 16-byte aligned.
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
