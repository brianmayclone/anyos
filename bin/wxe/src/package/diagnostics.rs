//! Translate the status printed by appxdeploy into an installer message.

pub(crate) fn reason(output: &str) -> &'static str {
    let code = output.split("Failed: 0x").nth(1).and_then(|rest| {
        u32::from_str_radix(rest.split(|c: char| !c.is_ascii_hexdigit()).next()?, 16).ok()
    });
    match code {
        Some(0x8009_6010 | 0x8008_0205 | 0x8008_0207) => {
            "The package was changed after it was signed."
        }
        Some(0x8009_200d) => "anyOS could not read the package signature.",
        Some(0x800b_0100 | 0x800b_0109 | 0x800b_010a | 0x8007_000b) => {
            "The package has no signature that anyOS trusts."
        }
        Some(0x8009_2012 | 0x8009_2013) => {
            "The signature could not be checked. Check the network connection and try again."
        }
        Some(0x8007_3d06) => "A newer version is already installed.",
        Some(0x8007_3d02) => "The program is running. Close it and try again.",
        Some(0x8007_3d10) => "This package is made for another type of processor.",
        Some(0x8007_0070) => "There is not enough free space.",
        Some(0x8007_0002 | 0x8007_0003 | 0x8007_0005) => "The package could not be read.",
        _ => "The package is damaged or of an unknown kind.",
    }
}

#[cfg(test)]
mod tests {
    use super::reason;

    #[test]
    fn unreadable_signature_message() {
        assert_eq!(
            reason("Failed: 0x8009200D\r\n"),
            "anyOS could not read the package signature."
        );
        assert_eq!(reason("Failed: 0x8009200d"), reason("Failed: 0x8009200D"));
    }

    #[test]
    fn trust_errors_remain_distinct_from_corruption_and_network_errors() {
        for status in ["800b0100", "800b0109", "800b010a", "8007000b"] {
            assert_eq!(
                reason(&format!("Failed: 0x{status}\r\n")),
                "The package has no signature that anyOS trusts."
            );
        }
        assert_eq!(
            reason("Failed: 0x80096010"),
            "The package was changed after it was signed."
        );
        assert_eq!(
            reason("Failed: 0x80092013"),
            "The signature could not be checked. Check the network connection and try again."
        );
        assert_eq!(
            reason("Failed: 0x"),
            "The package is damaged or of an unknown kind."
        );
    }
}
