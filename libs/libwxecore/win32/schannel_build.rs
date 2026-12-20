// SPDX-License-Identifier: MIT
use std::{env, path::Path, process::Command};
// Win64 outbound TLS uses the same BearSSL sources as libhttps.
// Reuse the hash, certificate and signature modules linked for WinTrust.
pub fn schannel(dir: &Path) -> Vec<String> {
    let source = Path::new("../../third_party/bearssl");
    let mut objects = Vec::new();
    for unit in [
        "aead/ccm",
        "ec/ec_all_m31",
        "ec/ec_c25519_m64",
        "ec/ec_p256_m64",
        "hash/ghash_ctmul64",
        "hash/sha1",
        "int/i62_modpow2",
        "mac/hmac",
        "mac/hmac_ct",
        "rand/hmac_drbg",
        "rand/sysrng",
        "rsa/rsa_default_pkcs1_vrfy",
        "rsa/rsa_default_pub",
        "rsa/rsa_i62_pkcs1_vrfy",
        "rsa/rsa_i62_pub",
        "ssl/prf",
        "ssl/prf_md5sha1",
        "ssl/prf_sha256",
        "ssl/prf_sha384",
        "ssl/ssl_client",
        "ssl/ssl_client_default_rsapub",
        "ssl/ssl_client_full",
        "ssl/ssl_engine",
        "ssl/ssl_engine_default_aescbc",
        "ssl/ssl_engine_default_aesccm",
        "ssl/ssl_engine_default_aesgcm",
        "ssl/ssl_engine_default_chapol",
        "ssl/ssl_engine_default_descbc",
        "ssl/ssl_engine_default_ecdsa",
        "ssl/ssl_engine_default_rsavrfy",
        "ssl/ssl_hs_client",
        "ssl/ssl_io",
        "ssl/ssl_rec_cbc",
        "ssl/ssl_rec_ccm",
        "ssl/ssl_rec_chapol",
        "ssl/ssl_rec_gcm",
        "symcipher/aes_ct64",
        "symcipher/aes_ct64_cbcdec",
        "symcipher/aes_ct64_cbcenc",
        "symcipher/aes_ct64_ctr",
        "symcipher/aes_ct64_ctrcbc",
        "symcipher/aes_ct64_dec",
        "symcipher/aes_ct64_enc",
        "symcipher/chacha20_ct",
        "symcipher/des_ct",
        "symcipher/des_ct_cbcdec",
        "symcipher/des_ct_cbcenc",
        "symcipher/des_support",
        "symcipher/poly1305_ctmul",
        "symcipher/poly1305_ctmulq",
    ] {
        let obj = format!("schannel_{}.obj", unit.replace('/', "_"));
        let status = Command::new(env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
            .args([
                "--target=x86_64-pc-windows-msvc",
                "-Os",
                "-ffreestanding",
                "-fno-builtin",
                "-fno-stack-protector",
                "-DBR_MSC=0",
                "-DBR_64=1",
                "-DBR_LE_UNALIGNED=1",
                "-DBR_USE_WIN32_RAND=0",
                "-DBR_USE_WIN32_TIME=0",
                "-DBR_AES_X86NI=0",
                "-DBR_SSE2=0",
                "-DBR_RDRAND=0",
                "-DBR_GHASH_PCLMUL=0",
                "-Dstrlen=wxe_verify_strlen",
                "-idirafter",
                "../libc64/include",
                "-I../../third_party/bearssl/inc",
                "-I../../third_party/bearssl/src",
                "-c",
            ])
            .arg(source.join("src").join(format!("{unit}.c")))
            .arg("-o")
            .arg(dir.join(&obj))
            .status()
            .expect("WXE requires clang");
        assert!(status.success(), "compiling Win64 TLS module {unit}");
        objects.push(obj);
    }
    objects
}
