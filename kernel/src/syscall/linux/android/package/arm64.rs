// Populate only after reviewing the signed releases and the arm64-v8a
// members with tests/axe/arm64/package_pins.py. No Intel fallback.
const APKS: [&Spec; 0] = [];
static LIBRARIES: &[(&Spec, &[&Spec])] = &[];

// An unresolved Store path must not fall through to ordinary system files.
// The unnumbered AXEStore.apk is a separate, non-executable data slot.
pub(super) fn requires_pin(path: &str) -> bool {
    if matches!(path, "/system/lib64/libgdx.so" | "/system/lib64/libgdx-freetype.so") {
        return true;
    }
    let Some((number, _)) = path.strip_prefix("/system/app/AXEStore")
        .and_then(|tail| tail.split_once('/')) else {
        return false;
    };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}
