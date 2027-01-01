//! OpenGL for macOS programs: Mesa in this process. It draws with the graphics
//! card through Vulkan, like Metal, and with the processor if there is none.
//! `scripts/build_mxe_mesa.py` builds the library. Without it no context exists.
use std::ffi::{c_char, c_int, c_void};

#[cfg(mxe_gl)]
mod mesa {
    use super::*;
    extern "C" {
        pub fn OSMesaCreateContextAttribs(attributes: *const c_int, share: *mut c_void) -> *mut c_void;
        pub fn OSMesaDestroyContext(context: *mut c_void);
        pub fn OSMesaMakeCurrent(context: *mut c_void, pixels: *mut c_void, kind: u32, width: c_int, height: c_int) -> u8;
        pub fn OSMesaPixelStore(name: c_int, value: c_int);
        pub fn OSMesaGetProcAddress(name: *const c_char) -> Option<extern "C" fn()>;
        #[cfg(mxe_metal)]
        static mut mxe_gl_vulkan: *const ();
        #[cfg(mxe_metal)]
        fn mxe_venus_proc(instance: *mut c_void, name: *const c_char) -> Option<extern "C" fn()>;
        #[cfg(mxe_metal)]
        fn vk_icdGetInstanceProcAddr(instance: *mut c_void, name: *const c_char) -> Option<extern "C" fn()>;
        fn LLVMAddSymbol(name: *const c_char, value: *mut c_void);
    }

    /// Tells Mesa which driver of Vulkan to draw with. Mesa looks at it once,
    /// before the first context. MXE_GL_CARD=0 leaves the card out, and
    /// MXE_GL_CARD=test takes the same way without a card.
    pub fn name_driver() {
        #[cfg(mxe_metal)]
        {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                let driver = match std::env::var("MXE_GL_CARD").as_deref() {
                    Ok("0") => std::ptr::null(),
                    Ok("test") => {
                        // Mesa takes the processor for a card only then.
                        std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
                        vk_icdGetInstanceProcAddr as *const ()
                    }
                    _ => mxe_venus_proc as *const (),
                };
                unsafe { mxe_gl_vulkan = driver }
            });
        }
    }

    macro_rules! known {
        ($($name:ident)*) => {
            mod raw { extern "C" { $(pub fn $name();)* } }
            /// Compiled shaders may call these. LLVM cannot look them up in a static program.
            pub fn name_functions() {
                static ONCE: std::sync::Once = std::sync::Once::new();
                ONCE.call_once(|| unsafe {
                    LLVMAddSymbol(c"memcpy".as_ptr(), libc::memcpy as *const () as *mut c_void);
                    LLVMAddSymbol(c"memmove".as_ptr(), libc::memmove as *const () as *mut c_void);
                    LLVMAddSymbol(c"memset".as_ptr(), libc::memset as *const () as *mut c_void);
                    $( LLVMAddSymbol(concat!(stringify!($name), "\0").as_ptr().cast(), raw::$name as *const () as *mut c_void); )*
                });
            }
        };
    }
    known! {
        sinf cosf tanf asinf acosf atanf atan2f sinhf coshf tanhf expf exp2f logf log2f log10f powf fmodf
        sqrtf cbrtf floorf ceilf truncf roundf rintf nearbyintf fmaf fminf fmaxf ldexpf frexpf
        sin cos tan asin acos atan atan2 exp exp2 log log2 log10 pow fmod
        sqrt floor ceil trunc round rint nearbyint fma fmin fmax ldexp frexp
    }
}

/// The address of `glSomething`, also under the names of extensions that became
/// a part of OpenGL since.
pub fn find(name: &str) -> Option<usize> {
    if !name.strip_prefix("gl")?.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    #[cfg(mxe_gl)]
    {
        let get = |name: &str| {
            let name = std::ffi::CString::new(name).ok()?;
            unsafe { mesa::OSMesaGetProcAddress(name.as_ptr()) }.map(|f| f as usize)
        };
        get(name).or_else(|| ["APPLE", "EXT", "ARB"].iter().find_map(|end| get(name.strip_suffix(end)?)))
    }
    #[cfg(not(mxe_gl))]
    None
}

pub unsafe extern "C" fn create(core: c_int, share: *mut c_void) -> *mut c_void {
    #[cfg(mxe_gl)]
    {
        mesa::name_functions();
        mesa::name_driver();
        if crate::debug() {
            // Mesa then says which calls it refuses.
            std::env::set_var("MESA_DEBUG", "incomplete_tex,incomplete_fbo");
        }
        // Mesa keeps to these if they are not set by the user.
        const BGRA: c_int = 1;
        let mut attributes = vec![0x22, BGRA, 0x30, 24, 0x31, 8];
        if core != 0 {
            attributes.extend([0x33, 0x34, 0x36, 4, 0x37, 1]);
        } else {
            attributes.extend([0x33, 0x35]);
        }
        attributes.push(0);
        mesa::OSMesaCreateContextAttribs(attributes.as_ptr(), share)
    }
    #[cfg(not(mxe_gl))]
    {
        let _ = (core, share);
        std::ptr::null_mut()
    }
}

pub unsafe extern "C" fn destroy(context: *mut c_void) {
    #[cfg(mxe_gl)]
    mesa::OSMesaDestroyContext(context);
    #[cfg(not(mxe_gl))]
    let _ = context;
}

/// Draw into `pixels` from now on, the upper row first. NULL ends that.
pub unsafe extern "C" fn current(context: *mut c_void, pixels: *mut u32, width: c_int, height: c_int) -> c_int {
    #[cfg(mxe_gl)]
    {
        if context.is_null() {
            return mesa::OSMesaMakeCurrent(context, std::ptr::null_mut(), 0, 0, 0) as c_int;
        }
        let done = mesa::OSMesaMakeCurrent(context, pixels.cast(), 0x1401, width, height) as c_int;
        if done != 0 {
            mesa::OSMesaPixelStore(0x11, 0);
        }
        done
    }
    #[cfg(not(mxe_gl))]
    {
        let _ = (context, pixels, width, height);
        0
    }
}

/// Call a function whose arguments do not fit into the registers of ARM64.
pub unsafe extern "C" fn many(name: *const c_char, values: *const [u64; 16]) -> u64 {
    type Many = extern "C" fn(u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64, u64) -> u64;
    let Some(function) = std::ffi::CStr::from_ptr(name).to_str().ok().and_then(find) else { return 0 };
    let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = *values;
    std::mem::transmute::<usize, Many>(function)(a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p)
}

/// Everything that Metal.framework asks for, see system/mxe/metal/metal.h. Zero without a graphics library.
pub unsafe extern "C" fn metal(call: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> u64 {
    #[cfg(mxe_metal)]
    {
        extern "C" {
            fn mxe_metal(call: u64, a: u64, b: u64, c: u64, d: u64, e: u64) -> u64;
        }
        mesa::name_functions();
        mxe_metal(call, a, b, c, d, e)
    }
    #[cfg(not(mxe_metal))]
    {
        let _ = (call, a, b, c, d, e);
        0
    }
}

/// Everything that VideoToolbox.framework asks for, see system/mxe/video/video.h. Zero without the decoders.
pub unsafe extern "C" fn video(call: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    #[cfg(mxe_video)]
    {
        extern "C" {
            fn mxe_video(call: u64, a: u64, b: u64, c: u64, d: u64) -> u64;
        }
        mxe_video(call, a, b, c, d)
    }
    #[cfg(not(mxe_video))]
    {
        let _ = (call, a, b, c, d);
        0
    }
}
