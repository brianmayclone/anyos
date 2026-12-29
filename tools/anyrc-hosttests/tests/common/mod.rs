//! Compiles a small program with anyrc, links it with `cc` and runs it.
use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};
use std::process::Command;

/// What `pub extern "C" fn probe() -> u32` returns.
pub fn run(name: &str, source: &str) -> u32 {
    let done = execute(name, source);
    assert!(done.status.success(), "{name}: {:?}", done.status);
    String::from_utf8(done.stdout).unwrap().parse().unwrap()
}

/// Keep the process status for probes that must terminate abnormally.
pub fn execute(name: &str, source: &str) -> std::process::Output {
    let folder = std::env::temp_dir().join(format!("anyrc-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let opts = CompileOptions {
        input: "probe.rs".into(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let object = compile(source, &opts.input, &opts)
        .unwrap_or_else(|errors| panic!("{name}: {:?}", errors.iter().map(|e| &e.message).collect::<Vec<_>>()));
    let path = |file: &str| folder.join(file).to_str().unwrap().to_string();
    std::fs::write(path("probe.o"), object).unwrap();
    std::fs::write(path("main.c"), "#include <stdio.h>\n#include <stdlib.h>\nvoid *__anyrc_alloc(size_t n) { return malloc(n); }\nunsigned probe(void);\nint main(void) { printf(\"%u\", probe()); }").unwrap();
    let linked = Command::new("cc").args(["-no-pie", "-o", &path("probe"), &path("main.c"), &path("probe.o")]).output().unwrap();
    assert!(linked.status.success(), "{name}: {}", String::from_utf8_lossy(&linked.stderr));
    let done = Command::new(path("probe")).output().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    done
}

macro_rules! runs { ($($name:ident = $expected:expr, $source:expr;)*) => { $(
    #[test]
    fn $name() { assert_eq!(common::run(stringify!($name), $source), $expected); }
)* } }

pub(crate) use runs;
