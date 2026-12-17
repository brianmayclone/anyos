use std::{env, path::PathBuf, process::Command};

pub fn build() {
    println!("cargo:rerun-if-changed=win32");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let run = |cmd: &mut Command| {
        let status = cmd.status().expect("running the PE32 runtime toolchain");
        assert!(status.success(), "failed to build WXE32 with {cmd:?}");
    };
    run(
        Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
            .args(["-f", "win32", "win32/gate.asm", "-o"])
            .arg(dir.join("gate32.obj")),
    );
    let zlib = "../../third_party/libgit2/deps/zlib";
    println!("cargo:rerun-if-changed={zlib}");
    for unit in ["inflate", "inftrees", "inffast", "zutil", "adler32", "crc32"] {
        run(
            Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
                .args([
                    "--target=i686-pc-windows-msvc",
                    "-Os",
                    "-ffreestanding",
                    "-fno-builtin",
                    "-fno-stack-protector",
                    "-DZ_SOLO",
                    "-DNO_GZIP",
                    "-DNO_DIVIDE",
                    "-c",
                ])
                .arg(format!("{zlib}/{unit}.c"))
                .arg("-o")
                .arg(dir.join(format!("{unit}32.obj"))),
        );
    }
    for unit in [
        "runtime",
        "exception",
        "profile",
        "nls",
        "process",
        "pipes",
        "children",
        "completion",
        "timer",
        "calendar",
        "strtod",
        "math",
        "gdi",
        "gdiplus",
        "png",
        "icons",
        "winrt",
        "packages",
        "version",
        "sync",
        "events",
        "token",
        "msi",
        "cabinet",
        "find",
        "format",
        "dialog",
        "messages",
        "http",
        "stream",
        "adapter",
        "urls",
        "crypt",
        "once",
        "apartment",
        "com",
        "automation",
        "xml_parser",
        "xml_dom",
        "strings",
        "services",
        "registry",
        "ws2_32",
    ] {
        run(
            Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
                .args([
                    "--target=i686-pc-windows-msvc",
                    "-Os",
                    "-ffreestanding",
                    "-fno-builtin",
                    "-fno-stack-protector",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-c",
                ])
                .arg("-I")
                .arg(&dir)
                .arg(
                    if matches!(
                        unit,
                        "com" | "apartment" | "once" | "strings" | "services" | "registry" | "msi" | "ws2_32"
                    ) {
                        format!("{unit}.c")
                    } else {
                        format!("win32/{unit}.c")
                    },
                )
                .arg("-o")
                .arg(dir.join(format!("{unit}32.obj"))),
        );
    }
    run(
        Command::new(env::var_os("LLD_LINK").unwrap_or_else(|| "lld-link".into()))
            .current_dir(dir)
            .args([
                "/dll",
                "/nodefaultlib",
                "/machine:x86",
                "/safeseh:no",
                "/fixed",
                "/base:0x61000000",
                "/entry:Wxe32Entry",
                "/export:Wxe32Missing",
                "/out:wxe32.dll",
                "/timestamp:0",
                "runtime32.obj",
                "exception32.obj",
                "/export:RaiseException=_RaiseException@16",
                "/export:RtlUnwind=_RtlUnwind@16",
                "profile32.obj",
                "nls32.obj",
                "process32.obj",
                "pipes32.obj",
                "children32.obj",
                "completion32.obj",
                "timer32.obj",
                "calendar32.obj",
                "strtod32.obj",
                "math32.obj",
                "/export:_libm_sse2_pow_precise",
                "/export:_libm_sse2_exp_precise",
                "/export:_libm_sse2_log_precise",
                "/export:_libm_sse2_log10_precise",
                "gdi32.obj",
                "gdiplus32.obj",
                "png32.obj",
                "icons32.obj",
                "winrt32.obj",
                "packages32.obj",
                "version32.obj",
                "sync32.obj",
                "events32.obj",
                "token32.obj",
                "msi32.obj",
                "/export:MsiEnumComponentQualifiersW=_MsiEnumComponentQualifiersW@24,@39",
                "/export:MsiEnumProductsW=_MsiEnumProductsW@8,@45",
                "/export:MsiGetComponentPathW=_MsiGetComponentPathW@16,@173",
                "/export:MsiProvideQualifiedComponentExW=_MsiProvideQualifiedComponentExW@32,@203",
                "cabinet32.obj",
                "inflate32.obj",
                "inftrees32.obj",
                "inffast32.obj",
                "zutil32.obj",
                "adler3232.obj",
                "crc3232.obj",
                "/export:FDICreate,@20",
                "/export:FDICopy,@22",
                "/export:FDIDestroy,@23",
                "find32.obj",
                "format32.obj",
                "dialog32.obj",
                "messages32.obj",
                "http32.obj",
                "stream32.obj",
                "adapter32.obj",
                "urls32.obj",
                "crypt32.obj",
                "once32.obj",
                "/export:InitOnceBeginInitialize=_InitOnceBeginInitialize@16",
                "/export:InitOnceComplete=_InitOnceComplete@12",
                "/export:InitOnceExecuteOnce=_InitOnceExecuteOnce@16",
                "ws2_3232.obj",
                "/export:WSAGetLastError=_WSAGetLastError@0,@111",
                "/export:WSASetLastError=_WSASetLastError@4,@112",
                "/export:WSAStartup=_WSAStartup@8,@115",
                "/export:WSACleanup=_WSACleanup@0,@116",
                "/export:InetNtopW=_InetNtopW@16",
                "/export:GetAddrInfoW=_GetAddrInfoW@16",
                "/export:FreeAddrInfoW=_FreeAddrInfoW@4",
                "apartment32.obj",
                "com32.obj",
                "automation32.obj",
                "/export:SysAllocString=_SysAllocString@4,@2",
                "/export:SysAllocStringLen=_SysAllocStringLen@8,@4",
                "/export:SysFreeString=_SysFreeString@4,@6",
                "/export:SysStringLen=_SysStringLen@4,@7",
                "/export:VariantInit=_VariantInit@4,@8",
                "/export:VariantClear=_VariantClear@4,@9",
                "/export:SysStringByteLen=_SysStringByteLen@4,@149",
                "/export:GetErrorInfo=_GetErrorInfo@8,@200",
                "/export:SetErrorInfo=_SetErrorInfo@8,@201",
                "xml_parser32.obj",
                "xml_dom32.obj",
                "strings32.obj",
                "services32.obj",
                "registry32.obj",
                "gate32.obj",
            ]),
    );
}
