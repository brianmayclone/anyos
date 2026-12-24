//! Validation shared by the network drive UI and host tests.
extern crate alloc;
use alloc::string::String;
/// Accept a single SMB server/share without embedding credentials or folders.
pub fn source(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    let rest = value.strip_prefix("//").ok_or("Enter the SMB address as //server/share")?;
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or("");
    let share = parts.next().unwrap_or("");
    if host.is_empty() || share.is_empty() || parts.next().is_some()
        || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        || share.len()>255 || share.chars().any(|c|c.is_control()||"\\/:*?\"<>|".contains(c)) || share.ends_with(['.',' '])
        || share == "." || share == ".." {
        return Err("Check server and share; sign-in data does not belong in the address");
    }
    Ok(String::from(value))
}
pub fn mountpoint(input: &str) -> Result<String, &'static str> {
    let value = input.trim();
    let name = value.strip_prefix("/mnt/").ok_or("The mount point must be below /mnt")?;
    if name.is_empty() || name.len()>80 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)) {
        return Err("Enter the mount point as /mnt/name");
    }
    Ok(String::from(value))
}
pub fn used_percent(total:u64, used:u64)->u32 {
    if total == 0 { 0 } else { ((used as u128 * 100 / total as u128).min(100)) as u32 }
}

/// Hex-encode account bytes to avoid separators and account collisions.
pub fn keyring_name(host:&str,share:&str,account:&str)->String {
    use alloc::format;
    let mut key=format!("shares/{}/{}/",host,share);
    for byte in account.as_bytes(){key.push_str(&format!("{:02x}",byte));}
    key
}
