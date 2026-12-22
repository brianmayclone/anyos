//! rustc --edition 2021 --test tests/compat/windows_api_set.rs
#[path = "../../kernel/src/task/loader/windows/api_set.rs"]
mod api_set;
use api_set::host;

#[test]
fn contracts_name_the_library_of_their_family() {
    for (name, dll) in [
        ("api-ms-win-core-namedpipe-l1-2-1.dll", "kernel32.dll"),
        ("api-ms-win-core-kernel32-legacy-l1-1-1.dll", "kernel32.dll"),
        ("api-ms-win-core-com-private-l1-1-0.dll", "combase.dll"),
        ("api-ms-win-core-winrt-string-l1-1-0.dll", "combase.dll"),
        ("api-ms-win-core-registry-l1-1-2.dll", "advapi32.dll"),
        ("api-ms-win-crt-stdio-l1-1-0.dll", "ucrtbase.dll"),
        ("api-ms-win-eventing-provider-l1-1-0.dll", "advapi32.dll"),
        ("api-ms-win-shcore-scaling-l1-1-2.dll", "shcore.dll"),
        ("api-ms-win-mm-time-l1-1-0.dll", "winmm.dll"),
    ] {
        assert_eq!(host(name), Some(dll), "{name}");
    }
}

#[test]
fn everything_else_stays_a_file_name() {
    for name in [
        "kernel32.dll", "api-ms-win-core-file.dll", "api-ms-win-core-file-l1-1.dll",
        "api-ms-win-core-file-l1-1-0-0.dll", "api-ms-win-core-file-l1-x-0.dll",
        "api-ms-win-core-file-l1-1-0", "api-ms-win-corefoo-l1-1-0.dll",
        "api-ms-win-unknown-l1-1-0.dll", "ext-ms-win-core-file-l1-1-0.dll", "../api-ms-win-core-file-l1-1-0.dll",
    ] {
        assert_eq!(host(name), None, "{name}");
    }
}
