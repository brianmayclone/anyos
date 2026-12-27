use super::*;

// Intel-only applications have no translation path on a native ARM host.
#[cfg(target_arch = "aarch64")]
pub fn made_for(app: &App) -> &'static str {
    match (app.intel, app.arm) {
        (true, true) => "Intel and Apple Silicon",
        (false, true) => "Apple Silicon",
        (true, false) => "Intel only, cannot run on this system",
        _ => "an unknown processor, cannot run",
    }
}

#[cfg(target_arch = "aarch64")]
pub fn unsuitable(apps: &[(App, Signature)]) -> Option<String> {
    if let Some((app, _)) = apps.iter().find(|(a, _)| !a.arm) {
        return Some(format!("{} has no version for the processor of this computer", app.name));
    }
    for file in ["/System/mxe/bin/mxe-host", "/System/mxe/root-arm64/usr/lib/system/libmxe_quick.dylib"] {
        if fs::stat(file, &mut [0u32; 7]) != 0 {
            return Some(format!("The ARM64 runtime is incomplete, missing {}", file));
        }
    }
    None
}

#[cfg(not(target_arch = "aarch64"))]
pub fn made_for(app: &App) -> &'static str {
    match (app.intel, app.arm) {
        (true, true) => "Intel and Apple Silicon",
        (true, false) => "Intel",
        (false, true) if translator() => "Apple Silicon",
        (false, true) => "Apple Silicon only, cannot run on this system",
        _ => "an unknown processor, cannot run",
    }
}

/// Whether this system has what programs for Apple processors need.
#[cfg(not(target_arch = "aarch64"))]
fn translator() -> bool {
    fs::stat("/System/mxe/root-arm64", &mut [0u32; 7]) == 0
}

/// The first program that has no code for this system, as a message.
#[cfg(not(target_arch = "aarch64"))]
pub fn unsuitable(apps: &[(App, Signature)]) -> Option<String> {
    let arm = translator();
    let (app, _) = apps.iter().find(|(a, _)| !a.intel && !(a.arm && arm))?;
    Some(format!("{} has no version for the processor of this computer", app.name))
}
