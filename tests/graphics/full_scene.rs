//! Exercise the compositor's real card path with a RAM renderer.
//! python3 tests/host_rust.py tests/graphics/full_scene.rs

#[test]
fn card_composition() {
    // Layer.glass and its coverage logic are compiled only outside cfg(test).
    // Link the fixture as a regular program so these paths are not stubbed out.
    use std::{env, fs, path::Path, process::Command};
    let src = Path::new(file!()).with_extension("rs.in");
    let bin = env::current_exe()
        .unwrap()
        .with_file_name(format!("scene-{}", std::process::id()));
    assert!(Command::new("rustc")
        .args(["--crate-name", "full_scene", "--edition=2021"])
        .arg(src)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap()
        .success());
    let result = Command::new(&bin).status();
    fs::remove_file(bin).unwrap();
    assert!(result.unwrap().success());
}
