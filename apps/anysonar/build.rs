use std::{path::{Path,PathBuf},process::Command};
fn sources(dir:&Path,out:&mut Vec<PathBuf>){
    for entry in std::fs::read_dir(dir).unwrap(){let path=entry.unwrap().path();if path.is_dir(){sources(&path,out);}else if path.extension().is_some_and(|e|e=="c"){out.push(path);}}
}
fn compile(source:&Path,object:&Path,root:&Path,arch:&str){
    let target=match arch{"x86_64"=>"x86_64-unknown-none-elf","aarch64"=>"aarch64-unknown-none-elf",_=>panic!("unsupported certificate validator architecture {arch}")};
    let mut command=Command::new("clang");
    command.arg(format!("--target={target}")).args(["-c","-O2","-ffreestanding","-fno-builtin","-fno-stack-protector","-nostdinc","-DBR_AES_X86NI=0","-DBR_SSE2=0","-DBR_RDRAND=0","-DBR_POWER8=0","-DBR_64=1","-DBR_LE_UNALIGNED=1","-DBR_USE_URANDOM=0","-DBR_USE_UNIX_TIME=0","-DBR_USE_GETENTROPY=0"]);
    if arch=="x86_64"{command.arg("-mno-red-zone");}
    for include in ["libs/libc64/include","third_party/bearssl/inc","third_party/bearssl/src"]{command.arg("-I").arg(root.join(include));}
    assert!(command.arg(source).arg("-o").arg(object).status().expect("compile certificate verification dependency").success(),"C compilation failed for {}",source.display());
}
fn archive(path:&Path,objects:&[PathBuf]){
    let _=std::fs::remove_file(path);
    assert!(Command::new("ar").arg("crs").arg(path).args(objects).status().expect("archive certificate verification dependency").success());
}
fn main(){
    for name in ["CARGO_CFG_TARGET_OS","CARGO_CFG_TARGET_ARCH"]{println!("cargo:rerun-if-env-changed={name}");}
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default()!="none"{return;}
    let manifest=PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root=manifest.parent().unwrap().parent().unwrap();
    let out=PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let arch=std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let object=out.join("cert_validate.o");
    compile(&manifest.join("cert_validate.c"),&object,root,&arch);
    let strings=out.join("runtime_string.o");
    compile(&manifest.join("runtime_string.c"),&strings,root,&arch);
    archive(&out.join("libanysonar_cert.a"),&[object,strings]);
    println!("cargo:rustc-link-search=native={}",out.display());
    println!("cargo:rustc-link-lib=static=anysonar_cert");
    if arch=="x86_64"{
        let library=root.join("third_party/bearssl/build_x64/libbearssl_x64.a");
        println!("cargo:rerun-if-changed={}",library.display());
        println!("cargo:rustc-link-search=native={}",library.parent().unwrap().display());
        println!("cargo:rustc-link-lib=static=bearssl_x64");
    }else if arch=="aarch64"{
        // Build the established portable library for this target in Cargo's private output.
        // The app-specific/global TLS C wrapper is deliberately not included.
        let mut source=Vec::new();sources(&root.join("third_party/bearssl/src"),&mut source);source.sort();
        let mut objects=Vec::new();for (index,path) in source.iter().enumerate(){let object=out.join(format!("bearssl_{index}.o"));compile(path,&object,root,&arch);objects.push(object);}
        archive(&out.join("libanysonar_bearssl.a"),&objects);
        println!("cargo:rustc-link-lib=static=anysonar_bearssl");
        println!("cargo:rerun-if-changed={}",root.join("third_party/bearssl/src").display());
        println!("cargo:rerun-if-changed={}",root.join("third_party/bearssl/inc").display());
        println!("cargo:rerun-if-changed={}",root.join("libs/libc64/include").display());
    }else{panic!("unsupported certificate validator architecture {arch}");}
    println!("cargo:rerun-if-changed=cert_validate.c");
    println!("cargo:rerun-if-changed=runtime_string.c");
    let linker=root.join("libs/stdlib/link.ld");
    println!("cargo:rustc-link-arg=-T{}",linker.display());
    println!("cargo:rerun-if-changed={}",linker.display());
}
