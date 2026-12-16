use super::*;
use anyos_std::fs::Read;
use anyos_std::{fs, process, sys};

fn home() -> Result<String> {
    let mut buf = [0; 64];
    let len = process::getusername(process::getuid(), &mut buf) as usize;
    let user = buf
        .get(..len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .ok_or("Unknown user")?;
    if user.is_empty()
        || matches!(user, "." | "..")
        || user.contains('/')
        || user.chars().any(|c| c.is_control())
    {
        return Err("Invalid user home");
    }
    Ok(format!("/Users/{user}"))
}

/// Read the exact length once. Avoid geometric reallocations and large single
/// kernel transfers for weights. Do not retry unknown or changing file sizes.
fn bounded_read(path: &str, limit: usize) -> Result<Vec<u8>> {
    if path.len() > 255 || path.as_bytes().contains(&0) {
        return Err("Invalid file path");
    }
    let mut file = fs::File::open(path).map_err(|_| "File not found")?;
    let meta = file.metadata().map_err(|_| "File metadata unavailable")?;
    let len = meta[1] as usize;
    if meta[0] != 0 || len == 0 || len > limit {
        return Err("File size outside supported range");
    }
    let mut data = Vec::new();
    data.try_reserve_exact(len)
        .map_err(|_| "Insufficient memory for file")?;
    data.resize(len, 0u8);
    let mut start = 0;
    while start < len {
        let n = file
            .read(&mut data[start..len.min(start + 128 * 1024)])
            .map_err(|_| "File read failed")?;
        if n == 0 {
            return Err("Unexpected end of file");
        }
        start += n;
    }
    Ok(data)
}
pub fn load_model(path: &str) -> Result<Vec<u8>> {
    if !path.ends_with(".gguf") {
        return Err("Expected a GGUF model");
    }
    let mut mem = [0u8; 8];
    if process::get_capabilities() & (1 << 10) == 0 {
        // Keep local completions usable with just file and process access.
        return bounded_read(path, 64 * 1024 * 1024);
    }
    sys::sysinfo(0, &mut mem);
    let free = u32::from_le_bytes(mem[4..8].try_into().unwrap()) as usize * 4096;
    // Keep at least half the currently free pages for the kernel, KV
    // cache, upload scratch and other applications. A Q8 Qwen2.5-Coder
    // 1.5B file is larger than 1 GiB even before its first inference.
    bounded_read(path, (free / 2).min(2 * 1024 * 1024 * 1024))
}
fn write(path: &str, bytes: &[u8]) -> Result<()> {
    if path.len() > 240 {
        return Err("Output path too long");
    }
    let tmp = format!("{}.{}.tmp", path, process::getpid());
    if fs::write_bytes(&tmp, bytes).is_err() || fs::rename(&tmp, path) != 0 {
        fs::unlink(&tmp);
        return Err("Could not save in user home");
    }
    Ok(())
}
impl Profile {
    pub fn load() -> Result<Self> {
        let data = bounded_read(&format!("{}/.assistant.json", home()?), 4096)?;
        Self::decode(core::str::from_utf8(&data).map_err(|_| "Invalid assistant settings")?)
    }
    pub fn save(&self) -> Result<()> {
        let dir = home()?;
        fs::mkdir(&dir);
        write(&format!("{dir}/.assistant.json"), self.encode().as_bytes())
    }
    pub fn draft(&self, key: &str, d: Device) -> Result<String> {
        if self.provider == Provider::Native && self.model == DEMO {
            return Err("Select a coding model for driver drafts");
        }
        if !unmatched()?.contains(&d) {
            return Err("No such unmatched device");
        }
        if d.has_draft() {
            return Err("Review the existing draft first");
        }
        let out = if self.provider == Provider::Native {
            d.identity_document(&self.ask("", &d.identity_prompt(), 64)?)?
        } else {
            d.document(&self.ask(key, &d.prompt(), 2048)?)?
        };
        fs::mkdir(&home()?);
        let path = d.path()?;
        if d.has_draft() {
            return Err("Review the existing draft first");
        }
        write(&path, out.as_bytes())?;
        Ok(path)
    }
}
impl Device {
    pub fn path(&self) -> Result<String> {
        Ok(format!(
            "{}/Driver-{}-{:02x}{:02x}{:02x}-{:02x}.txt",
            home()?,
            self.id().replace(':', "-"),
            self.0[4],
            self.0[5],
            self.0[6],
            self.0[7]
        ))
    }
    pub fn has_draft(&self) -> bool {
        self.path().is_ok_and(|p| fs::stat(&p, &mut [0; 7]) == 0)
    }
}
pub fn unmatched() -> Result<Vec<Device>> {
    if process::get_capabilities() & (1 << 10) == 0 {
        return Err("Device inventory needs system permission");
    }
    let n = sys::sysinfo(8, &mut []) as usize;
    if n > 65536 || n % 8 != 0 {
        return Err("PCI report unavailable");
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut data = vec![0u8; n];
    if sys::sysinfo(8, &mut data) as usize != n {
        return Err("PCI report changed");
    }
    Ok(data
        .chunks_exact(8)
        .map(|d| Device(d.try_into().unwrap()))
        .collect())
}

pub fn system_info() -> String {
    let mut data = [0; 28];
    sys::sysinfo(0, &mut data);
    let pages = |offset| u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as i64;
    object([
        ("os", string("anyOS")),
        ("cpus", int(sys::cpu_count() as i64)),
        ("uptime_ms", int(sys::uptime_ms() as i64)),
        ("memory_bytes", int(pages(0) * 4096)),
        ("free_bytes", int(pages(4) * 4096)),
        ("swap_bytes", int(pages(16) * 4096)),
    ])
    .to_json_string()
}
