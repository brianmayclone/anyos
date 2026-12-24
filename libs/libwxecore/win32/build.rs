use std::{env, path::{Path, PathBuf}, process::Command};

// Both PE variants use the freestanding zlib codec for PNG images.
pub fn inflater(dir: &Path, target: &str, suffix: &str) -> Vec<String> {
    let zlib = "../../third_party/libgit2/deps/zlib";
    println!("cargo:rerun-if-changed={zlib}");
    let mut objects = Vec::new();
    for unit in ["inflate", "inftrees", "inffast", "deflate", "trees", "zutil", "adler32", "crc32"] {
        let name = format!("{unit}{suffix}.obj");
        let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .arg(format!("--target={target}"))
            .args([
                "-Os", "-ffreestanding", "-fno-builtin", "-fno-stack-protector",
                "-DZ_SOLO", "-DNO_GZIP", "-DNO_DIVIDE", "-c",
            ])
            .arg(format!("{zlib}/{unit}.c"))
            .arg("-o")
            .arg(dir.join(&name))
            .status()
            .expect("WXE requires clang");
        assert!(status.success(), "compiling {unit} for {target}");
        objects.push(name);
    }
    objects
}

pub fn verification(dir: &Path, target: &str, suffix: &str) -> Vec<String> {
    // Compile the existing BearSSL verification primitives for the PE's
    // own ABI. No host library and no TLS transport.
    let bear = "../../third_party/bearssl";
    println!("cargo:rerun-if-changed={bear}/inc");
    println!("cargo:rerun-if-changed={bear}/src");
    println!("cargo:rerun-if-changed=win32/bcrypt_aes.h");
    println!("cargo:rerun-if-changed=win32/http_headers.h");
    println!("cargo:rerun-if-changed=win32/http_transfer.h");
    println!("cargo:rerun-if-changed=win32/http_cookies.h");
    println!("cargo:rerun-if-changed=win32/http_internet.h");
    let mut verification = Vec::new();
    for unit in [
        "symcipher/aes_ct", "symcipher/aes_ct_dec", "symcipher/aes_ct_cbcdec",
        "symcipher/aes_ct_enc", "symcipher/aes_ct_cbcenc", "symcipher/des_ct", "symcipher/des_support",
        "symcipher/des_ct_cbcenc", "symcipher/des_ct_cbcdec", "rsa/rsa_i31_priv", "rsa/rsa_i31_keygen",
        "rsa/rsa_i31_keygen_inner", "rsa/rsa_i31_privexp", "rsa/rsa_i31_oaep_encrypt", "rsa/rsa_i31_oaep_decrypt",
        "rsa/rsa_oaep_pad", "rsa/rsa_oaep_unpad", "hash/mgf1", "int/i31_mulacc",
        "hash/md5", "hash/sha1", "codec/dec32le", "codec/enc32le",
        "hash/sha2small", "codec/ccopy", "codec/dec32be", "codec/enc32be",
        "rsa/rsa_i31_pkcs1_vrfy", "rsa/rsa_i31_pub", "rsa/rsa_pkcs1_sig_unpad",
        "rsa/rsa_i31_pss_vrfy", "rsa/rsa_pss_sig_unpad",
        "int/i31_decode", "int/i31_decmod", "int/i31_encode", "int/i31_ninv31",
        "int/i31_modpow2", "int/i31_montmul", "int/i31_tmont", "int/i31_fmont",
        "int/i31_muladd", "int/i31_bitlen", "int/i31_sub", "int/i31_add",
        "int/i32_div32", "x509/x509_decoder",
        "x509/x509_minimal", "hash/sha2big", "hash/multihash",
        "codec/dec64be", "codec/enc64be", "codec/dec64le", "codec/enc64le",
        "ec/ec_prime_i31", "ec/ecdsa_i31_vrfy_asn1", "ec/ecdsa_i31_vrfy_raw",
        "ec/ecdsa_atr", "ec/ecdsa_i31_bits", "ec/ec_secp256r1", "ec/ec_secp384r1",
        "ec/ec_secp521r1", "int/i31_reduce", "int/i31_decred", "int/i31_iszero",
        "int/i31_rshift", "int/i31_modpow", "int/i31_moddiv",
    ] {
        // PE32+ already links SHA-1 and DES for its TLS client.
        if suffix == "64" && (unit == "hash/sha1" || unit.starts_with("symcipher/des_")) { continue; }
        let name = format!("bear_{}{suffix}.obj", unit.replace('/', "_"));
        let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args([
                "-Os", "-ffreestanding", "-fno-builtin", "-DBR_USE_WIN32_TIME=0", "-Dstrlen=wxe_verify_strlen",
                "-fno-stack-protector", "-ffunction-sections", "-fdata-sections",
                "-idirafter", "../libc64/include", "-c",
            ])
            .arg(format!("--target={target}"))
            .arg(format!("-I{bear}/inc"))
            .arg(format!("-I{bear}/src"))
            .arg(format!("{bear}/src/{unit}.c"))
            .arg("-o")
            .arg(dir.join(&name))
            .status()
            .expect("WXE requires clang");
        assert!(status.success(), "compiling {unit} for {target}");
        verification.push(name);
    }
    verification
}

pub fn build() {
    println!("cargo:rerun-if-changed=win32");
    println!("cargo:rerun-if-changed=../../third_party/minimp3");
    println!("cargo:rerun-if-changed=threadpool.c");
    println!("cargo:rerun-if-changed=threadpool_timer.h");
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
    run(
        Command::new(env::var_os("NASM").unwrap_or_else(|| "nasm".into()))
            .args(["-f", "win32", "win32/proxy32.asm", "-o"])
            .arg(dir.join("proxy32.obj")),
    );
    let inflate = inflater(&dir, "i686-pc-windows-msvc", "32");
    let bear = "../../third_party/bearssl";
    let verification = verification(&dir, "i686-pc-windows-msvc", "32");
    println!("cargo:rerun-if-changed=oleaut32.def");
    let definitions = std::fs::read_to_string("oleaut32.def").expect("oleaut32.def");
    let cases: String = definitions.lines().filter_map(|line| line.split_once('@'))
        .map(|(name, number)| {
            let name = name.split('=').next().unwrap().trim();
            format!("    case {}: return \"{name}\";\n", number.trim())
        })
        .collect();
    std::fs::write(dir.join("oleaut32_ordinals.h"), cases).unwrap();
    for unit in [
        "runtime",
        "exception",
        "profile",
        "codepages",
        "shlwapi",
        "nls",
        "process",
        "async32",
        "ansi32",
        "classic32",
        "xinput32",
        "media32",
        "pipes",
        "children",
        "completion",
        "timer",
        "timer_queue",
        "wer",
        "scrollbar",
        "sax",
        "sax_attributes",
        "sax_reader",
        "sax_writer",
        "threadpool",
        "calendar",
        "strtod",
        "math",
        "random",
        "menu",
        "hls",
        "licensing",
        "memory_status",
        "heap_size",
        "rpc",
        "ndr",
        "nt_string",
        "nt_avl",
        "ndr_explicit",
        "ndr_proxy",
        "ndr_register",
        "user_marshal",
        "dispatch_rpc",
        "ndr_explicit_types",
        "gdi",
        "d3d9_32",
        "dwrite32",
        "wic",
        "ddraw",
        "dsound32",
        "winspool32",
        "typelib32",
        "quartz",
        "dinput32",
        "dxgi32",
        "venus32",
        "gdiplus",
        "png",
        "icons",
        "winrt",
        "ro_metadata",
        "lsa",
        "url_cache",
        "power",
        "appmodel",
        "trust_store",
        "msix_archive",
        "msix_deploy",
        "package_menu",
        "xml_query",
        "package_identity",
        "package_inventory",
        "packages",
        "version",
        "msi_version",
        "resource",
        "actctx",
        "sync",
        "events",
        "token",
        "file_security",
        "sddl",
        "msi",
        "cabinet",
        "setup_inf",
        "find",
        "format",
        "dialog",
        "messages",
        "accprop",
        "departing",
        "protected_memory",
        "clr_runtime",
        "processors",
        "winrt_iid",
        "http",
        "stream",
        "adapter",
        "netlist",
        "shell_link",
        "link_properties",
        "urls",
        "crypt",
        "authenticode",
        "wintrust",
        "rstrtmgr",
        "msdelta",
        "bcrypt",
        "once",
        "rtl_bitmap",
        "apartment",
        "com",
        "automation",
        "xml_parser",
        "xml_dom",
        "strings",
        "aligned",
        "stdio",
        "crt_printf",
        "legacy_crt",
        "legacy_kernel",
        "system_info",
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
                // COM methods and client callbacks are __stdcall throughout.
                .args(matches!(unit, "dwrite32" | "wic").then_some("-mrtd"))
                .arg("-I")
                .arg(&dir)
                .arg(format!("-I{bear}/inc"))
                .args(["-idirafter", "../libc64/include"])
                .arg(
                    if matches!(
                        unit,
                        "com" | "threadpool" | "wic" | "apartment" | "once" | "rtl_bitmap" | "strings" | "aligned" | "services" | "registry" | "msi" | "ws2_32"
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
        Command::new(env::var_os("LLVM_RC").unwrap_or_else(|| "llvm-rc".into()))
            .arg("/fo")
            .arg(dir.join("profile32.res"))
            .arg("win32/profile.rc"),
    );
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
                "/export:Wxe32AccessViolation",
                "/out:wxe32.dll",
                "/timestamp:0",
                "profile32.res",
                "runtime32.obj",
                "exception32.obj",
                "/export:RaiseException=_RaiseException@16",
                "/export:_CxxThrowException=__CxxThrowException@8",
                "/export:RtlUnwind=_RtlUnwind@16",
                "profile32.obj",
                "codepages32.obj",
                "/export:_lopen=__lopen@8",
                "/export:_lcreat=__lcreat@8",
                "/export:_lread=__lread@12",
                "/export:_lwrite=__lwrite@12",
                "/export:_llseek=__llseek@12",
                "/export:_lclose=__lclose@4",
                "/export:SHCloneSpecialIDList=_SHCloneSpecialIDList@12,@89",
                "/export:SHCreateDirectory=_SHCreateDirectory@8,@165",
                // SHELL32 gives the first ANSI names no suffix.
                "/export:SHBrowseForFolder=_SHBrowseForFolderA@4",
                "/export:SHGetPathFromIDList=_SHGetPathFromIDListA@8",
                "/export:LoadIconWithScaleDown=_LoadIconWithScaleDown@20,@381",
                "shlwapi32.obj",
                "/export:QISearch=_QISearch@16,@219",
                "nls32.obj",
                "process32.obj",
                "async3232.obj",
                "ansi3232.obj",
                "classic3232.obj",
                "xinput3232.obj",
                "media3232.obj",
                "pipes32.obj",
                "children32.obj",
                "completion32.obj",
                "timer32.obj",
                "timer_queue32.obj",
                "wer32.obj",
                "scrollbar32.obj",
                "sax32.obj",
                "sax_attributes32.obj",
                "sax_reader32.obj",
                "sax_writer32.obj",
                "threadpool32.obj",
                "calendar32.obj",
                "strtod32.obj",
                "math32.obj",
                "random32.obj",
                "menu32.obj",
                "hls32.obj",
                "licensing32.obj",
                "memory_status32.obj",
                "heap_size32.obj",
                "rpc32.obj",
                "ndr32.obj",
                "proxy32.obj",
                "ndr_explicit32.obj",
                "ndr_proxy32.obj",
                "ndr_register32.obj",
                "user_marshal32.obj",
                "dispatch_rpc32.obj",
                "ndr_explicit_types32.obj",
                "/export:_libm_sse2_pow_precise",
                "/export:_libm_sse2_exp_precise",
                "/export:_libm_sse2_log_precise",
                "/export:_libm_sse2_log10_precise",
                "gdi32.obj",
                "d3d9_3232.obj",
                "dwrite3232.obj",
                "wic32.obj",
                "ddraw32.obj",
                "dsound3232.obj",
                "winspool3232.obj",
                "typelib3232.obj",
                "quartz32.obj",
                "dinput3232.obj",
                "dxgi3232.obj",
                "venus3232.obj",
                "gdiplus32.obj",
                "png32.obj",
                "icons32.obj",
                "winrt32.obj",
                "ro_metadata32.obj",
                "lsa32.obj",
                "url_cache32.obj",
                "power32.obj",
                "winrt_iid32.obj",
                "appmodel32.obj",
                "trust_store32.obj",
                "msix_archive32.obj",
                "msix_deploy32.obj",
                "package_menu32.obj",
                "xml_query32.obj",
                "package_identity32.obj",
                "package_inventory32.obj",
                "packages32.obj",
                "version32.obj",
                "msi_version32.obj",
                "/export:MsiGetFileVersionW=_MsiGetFileVersionW@20,@195",
                "resource32.obj",
                "actctx32.obj",
                "sync32.obj",
                "events32.obj",
                "token32.obj",
                "file_security32.obj",
                "sddl32.obj",
                "msi32.obj",
                "/export:MsiInstallProductA=_MsiInstallProductA@8,@87",
                "/export:MsiInstallProductW=_MsiInstallProductW@8,@88",
                "/export:MsiSetInternalUI=_MsiSetInternalUI@8,@141",
                "/export:WxeMsiActionHost=_WxeMsiActionHost@0",
                "/export:MsiSetPropertyW=_MsiSetPropertyW@12,@145",
                "/export:MsiSetTargetPathA=_MsiSetTargetPathA@12,@146",
                // Ordinal 147 in the shared PE32 dispatcher belongs to VariantChangeTypeEx.
                "/export:MsiSetTargetPathW=_MsiSetTargetPathW@12",
                "/export:MsiOpenProductA=_MsiOpenProductA@8,@95",
                "/export:MsiOpenProductW=_MsiOpenProductW@8,@96",
                "/export:MsiConfigureProductExW=_MsiConfigureProductExW@16",
                "/export:MsiDatabaseApplyTransformA=_MsiDatabaseApplyTransformA@12",
                "/export:MsiGetLastErrorRecord=_MsiGetLastErrorRecord@0",
                "/export:MsiGetComponentStateA=_MsiGetComponentStateA@16",
                "/export:MsiEnumProductsA=_MsiEnumProductsA@8",
                "/export:MsiGetComponentPathA=_MsiGetComponentPathA@16",
                "/export:MsiGetFeatureCostA=_MsiGetFeatureCostA@20",
                "/export:MsiGetFeatureStateA=_MsiGetFeatureStateA@16",
                "/export:MsiGetFeatureValidStatesA=_MsiGetFeatureValidStatesA@12",
                "/export:MsiGetLanguage=_MsiGetLanguage@4",
                "/export:MsiGetSourcePathA=_MsiGetSourcePathA@16",
                "/export:MsiGetSummaryInformationA=_MsiGetSummaryInformationA@16",
                "/export:MsiRecordDataSize=_MsiRecordDataSize@8",
                "/export:MsiRecordIsNull=_MsiRecordIsNull@8",
                "/export:MsiRecordSetStreamA=_MsiRecordSetStreamA@12",
                "/export:MsiSetComponentStateA=_MsiSetComponentStateA@12",
                "/export:MsiSetFeatureStateA=_MsiSetFeatureStateA@12",
                "/export:MsiSetInstallLevel=_MsiSetInstallLevel@8",
                "/export:MsiVerifyDiskSpace=_MsiVerifyDiskSpace@4",
                "/export:MsiSetMode=_MsiSetMode@12",
                "/export:MsiSummaryInfoGetPropertyA=_MsiSummaryInfoGetPropertyA@28",
                "/export:MsiSummaryInfoGetPropertyCount=_MsiSummaryInfoGetPropertyCount@8",
                "/export:MsiViewClose=_MsiViewClose@4",
                "/export:MsiViewGetErrorA=_MsiViewGetErrorA@12",
                "/export:MsiViewModify=_MsiViewModify@12",
                "/export:MsiViewGetColumnInfo=_MsiViewGetColumnInfo@12",
                "/export:MsiRecordClearData=_MsiRecordClearData@4",
                "/export:MsiEnableLogA=_MsiEnableLogA@12",
                "/export:MsiEnableLogW=_MsiEnableLogW@12",
                "/export:MsiEnumProductsExW=_MsiEnumProductsExW@32",
                "/export:MsiGetProductInfoExW=_MsiGetProductInfoExW@24",
                "/export:MsiSourceListAddSourceExW=_MsiSourceListAddSourceExW@24",
                "/export:MsiFormatRecordW=_MsiFormatRecordW@16",
                "/export:MsiLocateComponentW=_MsiLocateComponentW@12",
                "/export:MsiQueryFeatureStateW=_MsiQueryFeatureStateW@8",
                "/export:MsiFormatRecordA=_MsiFormatRecordA@16",
                "/export:MsiConfigureProductExA=_MsiConfigureProductExA@16",
                "/export:MsiSetFeatureAttributesA=_MsiSetFeatureAttributesA@12",
                "/export:MsiOpenPackageW=_MsiOpenPackageW@8,@94",
                "/export:MsiGetProductInfoA=_MsiGetProductInfoA@16,@67",
                "/export:MsiGetProductInfoW=_MsiGetProductInfoW@16,@70",
                "/export:MsiQueryProductStateA=_MsiQueryProductStateA@4",
                "/export:MsiQueryProductStateW=_MsiQueryProductStateW@4,@113",
                "/export:MsiGetPropertyW=_MsiGetPropertyW@16,@74",
                "/export:MsiGetTargetPathA=_MsiGetTargetPathA@16,@79",
                "/export:MsiGetTargetPathW=_MsiGetTargetPathW@16,@80",
                "/export:MsiGetActiveDatabase=_MsiGetActiveDatabase@4,@49",
                "/export:MsiGetMode=_MsiGetMode@8,@64",
                "/export:MsiCloseAllHandles=_MsiCloseAllHandles@0",
                "/export:MsiCloseHandle=_MsiCloseHandle@4",
                "/export:MsiEnumClientsW=_MsiEnumClientsW@12,@37",
                "/export:MsiEnumComponentQualifiersW=_MsiEnumComponentQualifiersW@24,@39",
                "/export:MsiEnumProductsW=_MsiEnumProductsW@8,@45",
                "/export:MsiGetProductCodeW=_MsiGetProductCodeW@8,@66",
                "/export:MsiCreateRecord=_MsiCreateRecord@4",
                "/export:MsiRecordGetInteger=_MsiRecordGetInteger@8",
                "/export:MsiRecordSetInteger=_MsiRecordSetInteger@12",
                "/export:MsiProcessMessage=_MsiProcessMessage@12",
                "/export:MsiSetExternalUIRecord=_MsiSetExternalUIRecord@16",
                "/export:MsiGetPropertyA=_MsiGetPropertyA@16,@73",
                "/export:MsiRecordSetStringA=_MsiRecordSetStringA@12,@124",
                "/export:MsiSetExternalUIA=_MsiSetExternalUIA@12,@136",
                "/export:MsiViewExecute=_MsiViewExecute@8,@159",
                "/export:MsiViewFetch=_MsiViewFetch@8,@160",
                "/export:MsiDatabaseOpenViewA=_MsiDatabaseOpenViewA@12,@31",
                "/export:MsiDatabaseOpenViewW=_MsiDatabaseOpenViewW@12",
                "/export:MsiOpenDatabaseW=_MsiOpenDatabaseW@12",
                "/export:MsiRecordGetFieldCount=_MsiRecordGetFieldCount@4",
                "/export:MsiRecordGetStringW=_MsiRecordGetStringW@16",
                "/export:MsiRecordSetStringW=_MsiRecordSetStringW@12",
                "/export:MsiDoActionA=_MsiDoActionA@8,@33",
                "/export:MsiDoActionW=_MsiDoActionW@8,@34",
                "/export:MsiEvaluateConditionA=_MsiEvaluateConditionA@8,@46",
                "/export:MsiEvaluateConditionW=_MsiEvaluateConditionW@8,@47",
                "/export:MsiOpenDatabaseA=_MsiOpenDatabaseA@12,@91",
                "/export:MsiOpenPackageA=_MsiOpenPackageA@8,@93",
                "/export:MsiRecordGetStringA=_MsiRecordGetStringA@16,@117",
                "/export:MsiRecordReadStream=_MsiRecordReadStream@16,@120",
                "/export:MsiSetPropertyA=_MsiSetPropertyA@12,@144",
                "/export:MsiSetExternalUIW=_MsiSetExternalUIW@12,@137",
                "/export:MsiGetComponentPathW=_MsiGetComponentPathW@16,@173",
                "/export:MsiGetPatchInfoW=_MsiGetPatchInfoW@16,@179",
                "/export:MsiProvideQualifiedComponentExW=_MsiProvideQualifiedComponentExW@32,@203",
                "/export:MsiEnumRelatedProductsW=_MsiEnumRelatedProductsW@16,@205",
                "cabinet32.obj",
                "setup_inf32.obj",
                "/export:FDICreate,@20",
                "/export:FDIIsCabinet,@21",
                "/export:FDICopy,@22",
                "/export:FDIDestroy,@23",
                "find32.obj",
                "format32.obj",
                "dialog32.obj",
                "messages32.obj",
                "accprop32.obj",
                "departing32.obj",
                "protected_memory32.obj",
                "clr_runtime32.obj",
                "processors32.obj",
                "http32.obj",
                "stream32.obj",
                "/export:SHCreateMemStream=_SHCreateMemStream@8",
                "adapter32.obj",
                "netlist32.obj",
                "shell_link32.obj",
                "link_properties32.obj",
                "urls32.obj",
                "crypt32.obj",
                "authenticode32.obj",
                "wintrust32.obj",
                "rstrtmgr32.obj",
                "msdelta32.obj",
                "bcrypt32.obj",
                "once32.obj",
                "nt_string32.obj",
                "nt_avl32.obj",
                "rtl_bitmap32.obj",
                "/export:RtlInitializeBitMap=_RtlInitializeBitMap@12",
                "/export:RtlSetBits=_RtlSetBits@12",
                "/export:RtlClearBits=_RtlClearBits@12",
                "/export:RtlSetAllBits=_RtlSetAllBits@4",
                "/export:RtlClearAllBits=_RtlClearAllBits@4",
                "/export:RtlFindClearBits=_RtlFindClearBits@12",
                "/export:RtlFindClearBitsAndSet=_RtlFindClearBitsAndSet@12",
                "/export:RtlNumberOfSetBits=_RtlNumberOfSetBits@4",
                "/export:RtlFindNextForwardRunClear=_RtlFindNextForwardRunClear@12",
                "/export:InitOnceBeginInitialize=_InitOnceBeginInitialize@16",
                "/export:InitOnceComplete=_InitOnceComplete@12",
                "/export:InitOnceExecuteOnce=_InitOnceExecuteOnce@16",
                "ws2_3232.obj",
                "/export:accept=_accept@12",
                "/export:bind=_bind@12",
                "/export:closesocket=_closesocket@4",
                "/export:connect=_connect@12",
                "/export:getpeername=_getpeername@12",
                "/export:getsockname=_getsockname@12",
                "/export:getsockopt=_getsockopt@20",
                "/export:setsockopt=_setsockopt@20",
                "/export:htonl=_htonl@4",
                "/export:htons=_htons@4",
                "/export:inet_addr=_inet_addr@4",
                "/export:ioctlsocket=_ioctlsocket@12",
                "/export:listen=_listen@8",
                "/export:ntohl=_ntohl@4",
                "/export:ntohs=_ntohs@4",
                "/export:recv=_recv@16",
                "/export:recvfrom=_recvfrom@24",
                "/export:select=_select@20",
                "/export:__WSAFDIsSet=___WSAFDIsSet@8",
                "/export:send=_send@16",
                "/export:sendto=_sendto@24",
                "/export:WSASend=_WSASend@28",
                "/export:WSASendTo=_WSASendTo@36",
                "/export:WSARecv=_WSARecv@28",
                "/export:WSARecvFrom=_WSARecvFrom@36",
                "/export:shutdown=_shutdown@8",
                "/export:socket=_socket@12",
                "/export:WSASocketA=_WSASocketA@24",
                "/export:WSASocketW=_WSASocketW@24",
                "/export:WSAIoctl=_WSAIoctl@36",
                "/export:WSAConnect=_WSAConnect@28",
                "/export:WSACreateEvent=_WSACreateEvent@0",
                "/export:WSASetEvent=_WSASetEvent@4",
                "/export:WSAResetEvent=_WSAResetEvent@4",
                "/export:WSACloseEvent=_WSACloseEvent@4",
                "/export:WSAEventSelect=_WSAEventSelect@12",
                "/export:WSAEnumNetworkEvents=_WSAEnumNetworkEvents@12",
                "/export:WSAWaitForMultipleEvents=_WSAWaitForMultipleEvents@20",
                "/export:WSAGetLastError=_WSAGetLastError@0,@111",
                "/export:WSASetLastError=_WSASetLastError@4,@112",
                "/export:WSAStartup=_WSAStartup@8,@115",
                "/export:WSACleanup=_WSACleanup@0,@116",
                "/export:InetNtopW=_InetNtopW@16",
                "/export:GetAddrInfoW=_GetAddrInfoW@16",
                "/export:getaddrinfo=_getaddrinfo@16",
                "/export:inet_ntoa=_inet_ntoa@4",
                "/export:gethostbyname=_gethostbyname@4",
                "/export:gethostbyaddr=_gethostbyaddr@12",
                "/export:getservbyname=_getservbyname@8",
                "/export:getservbyport=_getservbyport@8",
                "/export:gethostname=_gethostname@8",
                "/export:freeaddrinfo=_freeaddrinfo@4",
                "/export:FreeAddrInfoW=_FreeAddrInfoW@4",
                "apartment32.obj",
                "com32.obj",
                "automation32.obj",
                "/export:SysAllocString=_SysAllocString@4,@2",
                "/export:SysAllocStringLen=_SysAllocStringLen@8,@4",
                "/export:SysReAllocStringLen=_SysReAllocStringLen@12,@5",
                "/export:SysFreeString=_SysFreeString@4,@6",
                "/export:SysStringLen=_SysStringLen@4,@7",
                "/export:VariantInit=_VariantInit@4,@8",
                "/export:VariantClear=_VariantClear@4,@9",
                "/export:VariantCopy=_VariantCopy@8,@10",
                "/export:VariantCopyInd=_VariantCopyInd@8,@11",
                "/export:VariantChangeType=_VariantChangeType@16,@12",
                "/export:SafeArrayCreate=_SafeArrayCreate@12,@15",
                "/export:SafeArrayDestroy=_SafeArrayDestroy@4,@16",
                "/export:SafeArrayGetDim=_SafeArrayGetDim@4,@17",
                "/export:SafeArrayGetUBound=_SafeArrayGetUBound@12,@19",
                // Ordinal 20 belongs to cabinet in the shared image. The PE loader
                // resolves OLEAUT32 imports by DLL and public name.
                "/export:SafeArrayGetLBound=_SafeArrayGetLBound@12",
                "/export:SafeArrayGetElement=_SafeArrayGetElement@12,@25",
                "/export:SafeArrayPutElement=_SafeArrayPutElement@12,@26",
                "/export:SafeArrayCopy=_SafeArrayCopy@8,@27",
                "/export:DispGetParam=_DispGetParam@20,@28",
                "/export:SafeArrayRedim=_SafeArrayRedim@8,@40",
                "/export:VariantChangeTypeEx=_VariantChangeTypeEx@20,@147",
                "/export:SysStringByteLen=_SysStringByteLen@4,@149",
                "/export:SysAllocStringByteLen=_SysAllocStringByteLen@8,@150",
                "/export:LoadRegTypeLib=_LoadRegTypeLib@20,@162",
                "/export:GetErrorInfo=_GetErrorInfo@8,@200",
                "/export:SetErrorInfo=_SetErrorInfo@8,@201",
                "/export:CreateErrorInfo=_CreateErrorInfo@4,@202",
                "xml_parser32.obj",
                "xml_dom32.obj",
                "strings32.obj",
                "aligned32.obj",
                "stdio32.obj",
                "crt_printf32.obj",
                "legacy_crt32.obj",
                "legacy_kernel32.obj",
                "/export:_adjust_fdiv,DATA",
                "system_info32.obj",
                "/export:_setjmp3",
                "/export:longjmp",
                "services32.obj",
                "registry32.obj",
                "gate32.obj",
            ])
            .args(inflate)
            .args(verification),
    );
}
