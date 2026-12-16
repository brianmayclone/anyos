//! Official installer presets shared by AVM Manager and its download worker.
//! Keep the UI size check, destination name, URL and integrity check in sync.
#[derive(Clone, Copy)]
pub struct Medium {
    pub url: &'static str,
    pub size: u64,
    pub label: &'static str,
    pub path: &'static str,
    pub argument: &'static str,
    pub digest: &'static str,
}
/// Canonical release checksums at https://releases.ubuntu.com/26.04/SHA256SUMS
pub const UBUNTU: Medium = Medium {
    label: "Ubuntu Desktop 26.04.1 LTS · x64",
    path: "Ubuntu-Desktop-26.04.1.iso",
    argument: "linux",
    url: "https://releases.ubuntu.com/26.04/ubuntu-26.04.1-desktop-amd64.iso",
    size: 6_482_409_472,
    digest: "601e30fbf5d97759367c632e2c33630665039b7e2158fd068403da3ccf1bda1f",
};
/// Digest of the x64 ISO obtained via the Microsoft Evaluation Center (de-DE).
pub const WINDOWS: Medium = Medium {
    label: "Windows Server 2022 Evaluation · de-DE",
    path: "Windows-Server-2022.iso",
    argument: "windows",
    url: "https://software-static.download.prss.microsoft.com/sg/download/888969d5-f34g-4e03-ac9d-1f9786c66749/SERVER_EVAL_x64FRE_de-de.iso",
    size: 5_091_317_760,
    digest: "02d8367ced8381869d2c49d8cbf2d81376d60f9ce385c1843a152089673779a7",
};

pub fn by_argument(kind: &str) -> Option<&'static Medium> {
    [&UBUNTU, &WINDOWS]
        .into_iter()
        .find(|medium| medium.argument == kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_has_valid_iso_metadata() {
        for arg in ["linux", "windows"] {
            let item = by_argument(arg).unwrap();
            assert!(item.url.starts_with("https://") && item.url.ends_with(".iso"));
            assert!(item.path.ends_with(".iso") && !item.path.contains('/'));
            assert_eq!(item.size % 2048, 0);
            assert_eq!(item.digest.len(), 64);
            assert!(item
                .digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        }
        assert!(by_argument("linux")
            .unwrap()
            .label
            .starts_with("Ubuntu Desktop"));
        assert!(by_argument("other").is_none());
    }
}
