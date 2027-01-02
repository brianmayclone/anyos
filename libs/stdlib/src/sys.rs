//! System information — time, uptime, sysinfo, dmesg.

use crate::raw::*;

/// Get current time in UTC. Writes [year_lo, year_hi, month, day, hour, min, sec, ahead] to buf.
/// `ahead` (i8) is how many quarters of an hour the hardware clock is ahead of UTC.
pub fn time(buf: &mut [u8; 8]) -> u32 {
    syscall1(SYS_TIME, buf.as_mut_ptr() as u64)
}

/// Set system date/time via RTC.
/// buf: as `time` writes it
/// Returns 0 on success, u32::MAX on error.
pub fn set_time(buf: &[u8; 8]) -> u32 {
    syscall1(SYS_SET_TIME, buf.as_ptr() as u64)
}

/// Get uptime in PIT ticks.
pub fn uptime() -> u32 {
    syscall0(SYS_UPTIME)
}

/// Get the PIT tick rate in Hz (e.g. 100 = 100 ticks/second).
pub fn tick_hz() -> u32 {
    syscall0(SYS_TICK_HZ)
}

/// Get uptime in milliseconds (TSC-based, sub-ms precision).
/// Wraps at ~49 days — use wrapping_sub for deltas.
pub fn uptime_ms() -> u32 {
    syscall0(SYS_UPTIME_MS)
}

/// Get system info. cmd: 0=memory, 1=threads, 2=cpus, 3=cpu_load,
/// 4=hardware, 5=cpu_power, 6=cpu_frequency, 7=numa, 8=unmatched PCI device types.
/// cmd 0 writes u32 words: total_frames, free_frames, heap_used,
/// heap_total, swap_total_pages, swap_free_pages, swap_areas.
/// cmd 1 returns the total thread count and writes as many 80-byte entries as fit.
/// cmd 2 returns the CPU count directly and leaves the buffer untouched.
/// cmd 4 writes a hardware record of at least 96 bytes and returns its length.
/// cmd 7 (x86) writes node count N and online CPU count as little-endian
/// u32s followed by N u64 CPU masks and an N-by-N row-major distance matrix
/// of bytes. Returns the byte count, or u32::MAX for an insufficient buffer.
/// cmd 8 (x86) returns the byte count for an empty buffer. Records are
/// vendor/device (LE u16), class/subclass/interface/revision (u8 each).
pub fn sysinfo(cmd: u32, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_SYSINFO,
        cmd as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Size of one record of [`threads`].
pub const THREAD_RECORD: usize = 80;

/// The records of all threads, `THREAD_RECORD` bytes each. The kernel reports
/// their number even when the buffer was too small. One large program alone
/// can have hundreds, so never use a buffer of fixed size.
pub fn threads() -> Option<alloc::vec::Vec<u8>> {
    let mut records = alloc::vec![0; THREAD_RECORD * 128];
    for _ in 0..8 {
        let count = sysinfo(1, &mut records);
        if count == u32::MAX {
            return None;
        }
        let bytes = count as usize * THREAD_RECORD;
        if bytes <= records.len() {
            records.truncate(bytes);
            return Some(records);
        }
        records.resize(bytes + 64 * THREAD_RECORD, 0);
    }
    None
}

/// Online logical CPUs. Use one worker if the kernel cannot report a count.
pub fn cpu_count() -> u32 {
    match syscall3(SYS_SYSINFO, 2, 0, 0) {
        0 | u32::MAX => 1,
        n => n,
    }
}

/// Enable a regular file as swap backing store.
pub fn swapon(path: &str, flags: u32) -> u32 {
    let mut path_buf = [0u8; crate::fs::PATH_MAX + 1];
    crate::fs::prepare_path(path, &mut path_buf);
    syscall2(SYS_SWAPON, path_buf.as_ptr() as u64, flags as u64)
}

/// Disable a swap backing file if no slots are currently in use.
pub fn swapoff(path: &str) -> u32 {
    let mut path_buf = [0u8; crate::fs::PATH_MAX + 1];
    crate::fs::prepare_path(path, &mut path_buf);
    syscall1(SYS_SWAPOFF, path_buf.as_ptr() as u64)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CpuPowerInfo {
    pub profile: u32,
    pub driver: u32,
    pub features: u32,
    pub current_mhz: u32,
    pub max_mhz: u32,
}

pub const MAX_CPU_FREQ_CORES: usize = 64;

#[derive(Clone, Copy, Debug)]
pub struct CpuFrequencyInfo {
    pub num_cpus: u32,
    pub average_mhz: u32,
    pub total_mhz: u32,
    pub max_mhz: u32,
    pub driver: u32,
    pub profile: u32,
    pub features: u32,
    pub per_core_mhz: [u32; MAX_CPU_FREQ_CORES],
}

impl Default for CpuFrequencyInfo {
    fn default() -> Self {
        Self {
            num_cpus: 0,
            average_mhz: 0,
            total_mhz: 0,
            max_mhz: 0,
            driver: 0,
            profile: 1,
            features: 0,
            per_core_mhz: [0; MAX_CPU_FREQ_CORES],
        }
    }
}

/// Query CPU power policy and driver state.
///
/// profile: 0=power saver, 1=balanced, 2=performance.
/// driver: 0=none, 1=Intel HWP, 2=Intel legacy, 3=AMD P-state, 4=KVM/host.
pub fn cpu_power_info() -> Option<CpuPowerInfo> {
    let mut words = [0u32; 5];
    let ret = syscall3(
        SYS_SYSINFO,
        5,
        words.as_mut_ptr() as u64,
        (words.len() * core::mem::size_of::<u32>()) as u64,
    );
    if ret < 20 {
        return None;
    }
    Some(CpuPowerInfo {
        profile: words[0],
        driver: words[1],
        features: words[2],
        current_mhz: words[3],
        max_mhz: words[4],
    })
}

/// Set the CPU power profile.
///
/// profile: 0=power saver, 1=balanced, 2=performance.
pub fn set_cpu_power_profile(profile: u32) -> bool {
    syscall3(SYS_SYSINFO, 5, profile as u64, 0) == 0
}

/// Query aggregate and per-core CPU frequencies.
pub fn cpu_frequency_info() -> Option<CpuFrequencyInfo> {
    let mut words = [0u32; 8 + MAX_CPU_FREQ_CORES];
    let ret = syscall3(
        SYS_SYSINFO,
        6,
        words.as_mut_ptr() as u64,
        (words.len() * core::mem::size_of::<u32>()) as u64,
    );
    if ret < 32 {
        return None;
    }
    let mut per_core_mhz = [0u32; MAX_CPU_FREQ_CORES];
    let ncpu = (words[0] as usize).min(MAX_CPU_FREQ_CORES);
    for i in 0..ncpu {
        per_core_mhz[i] = words[8 + i];
    }
    Some(CpuFrequencyInfo {
        num_cpus: words[0],
        average_mhz: words[1],
        total_mhz: words[2],
        max_mhz: words[3],
        driver: words[4],
        profile: words[5],
        features: words[6],
        per_core_mhz,
    })
}

/// Read kernel log (dmesg). Returns bytes written to buf.
pub fn dmesg(buf: &mut [u8]) -> u32 {
    syscall2(SYS_DMESG, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// Signal to the kernel that the boot/init phase is complete.
/// The compositor transitions from boot splash to full desktop.
pub fn boot_ready() {
    syscall0(SYS_BOOT_READY);
}

/// Capture the current screen contents into a pixel buffer.
/// The buffer must be large enough for width*height u32 pixels.
/// info layout: [width, height, pitch_bytes].
/// Only Screenshot and the servers for VNC and RDP get a picture. Others use
/// `screen_record`, which asks the user, and only get `info` here.
pub fn capture_screen(buf: &mut [u32], info: &mut [u32; 3]) -> bool {
    let ret = syscall3(
        SYS_CAPTURE_SCREEN,
        buf.as_mut_ptr() as u64,
        (buf.len() * 4) as u64,
        info.as_mut_ptr() as u64,
    );
    ret == 0
}

/// Mark the calling thread as critical (won't be killed by kernel RSP recovery).
/// Only system services (compositor) should use this.
pub fn set_critical() {
    syscall0(SYS_SET_CRITICAL);
}

/// Fill a buffer with random bytes from the kernel RNG.
/// Returns number of bytes written.
pub fn random(buf: &mut [u8]) -> u32 {
    if buf.is_empty() {
        return 0;
    }
    let len = buf.len().min(256);
    syscall2(SYS_RANDOM, buf.as_mut_ptr() as u64, len as u64)
}

/// Obtain at most 256 bytes without the legacy timer fallback.
pub fn random_strong(buf: &mut [u8]) -> bool {
    !buf.is_empty() && buf.len() <= 256
        && syscall2(SYS_RANDOM_STRONG, buf.as_mut_ptr() as u64, buf.len() as u64) as usize == buf.len()
}

/// Whether driver and subsystem messages appear on the serial console, not only
/// those of the core kernel.
pub fn serial_verbose() -> bool {
    syscall1(SYS_SET_SERIAL_VERBOSE, 2) == 1
}

/// Enable or disable verbose serial output (see [`serial_verbose`]).
pub fn set_serial_verbose(enable: bool) -> u32 {
    syscall1(SYS_SET_SERIAL_VERBOSE, if enable { 1 } else { 0 })
}

/// List devices. Each 64-byte entry:
///   [0..32]  path (null-terminated)
///   [32..56] driver name (null-terminated)
///   [56]     driver_type (0=Block,1=Char,2=Network,3=Display,4=Input,5=Audio,6=Output,7=Sensor,8=Monitor,9=Bus,10=Unknown)
///   [57..64] padding
/// Returns total device count.
pub fn devlist(buf: &mut [u8]) -> u32 {
    syscall2(SYS_DEVLIST, buf.as_mut_ptr() as u64, buf.len() as u64)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BluetoothStatus {
    Detached,
    Resetting,
    ReadingAddress,
    Ready,
    StartingInquiry,
    Inquiring,
    Cancelling,
    Failed,
    InquiryFailed,
}

/// Read the USB Bluetooth controller state without starting discovery.
/// Returns None if the kernel or process does not support this query.
pub fn bluetooth_status() -> Option<BluetoothStatus> {
    const BUS: u64 = 9;
    const IOCTL_BT_STATUS: u64 = 0x0700;
    Some(match syscall3(SYS_DEVIOCTL, BUS, IOCTL_BT_STATUS, 0) {
        0 => BluetoothStatus::Detached,
        1 => BluetoothStatus::Resetting,
        2 => BluetoothStatus::ReadingAddress,
        3 => BluetoothStatus::Ready,
        4 => BluetoothStatus::StartingInquiry,
        5 => BluetoothStatus::Inquiring,
        6 => BluetoothStatus::Cancelling,
        7 => BluetoothStatus::Failed,
        8 => BluetoothStatus::InquiryFailed,
        _ => return None,
    })
}

/// Start or cancel an explicitly requested classic Bluetooth inquiry.
pub fn bluetooth_inquiry(cancel: bool) -> bool {
    syscall3(SYS_DEVIOCTL, 9, if cancel { 0x0702 } else { 0x0701 }, 0) == 0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothDevice {
    /// HCI byte order. Display the most significant octet first.
    pub address: [u8; 6],
    pub class_of_device: u32,
    pub rssi: i8,
    pub name: alloc::string::String,
}

/// Query up to four entries and the total size of the latest discovery list.
pub fn bluetooth_devices(first: usize) -> Option<(usize, alloc::vec::Vec<BluetoothDevice>)> {
    let mut page = [0u8; 4 * 260];
    page[..4].copy_from_slice(&u32::try_from(first).ok()?.to_le_bytes());
    let total = syscall3(SYS_DEVIOCTL, 9, 0x0703, page.as_mut_ptr() as u64) as usize;
    if total > 256 { return None; }
    let mut devices = alloc::vec::Vec::new();
    for row in page.chunks_exact(260).take(total.saturating_sub(first)) {
        let n = (row[7] as usize).min(248);
        devices.push(BluetoothDevice {
            address: row[..6].try_into().ok()?,
            class_of_device: u32::from_le_bytes(row[8..12].try_into().ok()?),
            rssi: row[6] as i8,
            name: alloc::string::String::from_utf8_lossy(&row[12..12 + n]).into_owned(),
        });
    }
    Some((total, devices))
}

impl BluetoothDevice {
    pub fn kind(&self) -> &'static str {
        match (self.class_of_device >> 8) & 31 {
            1 => "Computer",
            2 => "Phone",
            3 => "Network",
            4 => match (self.class_of_device >> 2) & 63 {
                5 => "Speaker",
                6 => "Headphones",
                _ => "Headset",
            },
            5 => match (self.class_of_device >> 6) & 3 {
                1 => "Keyboard",
                2 => "Mouse",
                3 => "Keyboard and mouse",
                _ => "Peripheral",
            },
            6 => "Imaging",
            7 => "Wearable",
            _ => "Bluetooth device",
        }
    }

    pub fn display_name(&self) -> alloc::string::String {
        let clean: alloc::string::String = self
            .name
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .take(64)
            .collect();
        let name = clean.trim();
        if name.is_empty()
            || (name.len() == 17
                && name.bytes().enumerate().all(|(i, b)| {
                    if i % 3 == 2 {
                        matches!(b, b':' | b'-')
                    } else {
                        b.is_ascii_hexdigit()
                    }
                }))
        {
            self.kind().into()
        } else {
            name.into()
        }
    }
}

/// Non-secret inventory exchanged by the tray and Settings for this login.
#[derive(Clone, PartialEq, Eq)]
pub struct BluetoothSaved {
    pub device: BluetoothDevice,
    pub automatic: bool,
    pub trusted: bool,
    pub favorite: bool,
    pub phase: u8,
}

impl BluetoothSaved {
    pub fn entries() -> Option<alloc::vec::Vec<Self>> {
        let mut rows = [0; 640];
        if syscall3(SYS_DEVIOCTL, 9, 0x70c, rows.as_mut_ptr() as u64) != 0 {
            return None;
        }
        Some(
            rows.chunks_exact(80)
                .filter(|r| r[6] & 1 != 0)
                .map(|r| Self {
                    device: BluetoothDevice {
                        address: r[..6].try_into().unwrap(),
                        class_of_device: u32::from_le_bytes(r[8..12].try_into().unwrap()),
                        rssi: 0,
                        name: alloc::string::String::from_utf8_lossy(
                            &r[12..12 + r[12..].iter().position(|&b| b == 0).unwrap_or(68)],
                        )
                        .into_owned(),
                    },
                    automatic: r[6] & 2 != 0,
                    trusted: r[6] & 4 != 0,
                    favorite: r[6] & 8 != 0,
                    phase: r[7],
                })
                .collect(),
        )
    }

    pub fn publish(entries: &[Self]) -> bool {
        let mut rows = [0; 640];
        for (r, entry) in rows.chunks_exact_mut(80).zip(entries) {
            let d = &entry.device;
            r[..6].copy_from_slice(&d.address);
            r[6] = 1
                | (entry.automatic as u8) << 1
                | (entry.trusted as u8) << 2
                | (entry.favorite as u8) << 3;
            r[7] = entry.phase;
            r[8..12].copy_from_slice(&d.class_of_device.to_le_bytes());
            let mut n = d.name.len().min(68);
            while !d.name.is_char_boundary(n) {
                n -= 1
            }
            r[12..12 + n].copy_from_slice(&d.name.as_bytes()[..n]);
        }
        syscall3(SYS_DEVIOCTL, 9, 0x70b, rows.as_ptr() as u64) == 0
    }

    pub fn request(&self, action: u8) -> bool {
        let mut msg = [0u8; 7];
        msg[0] = action;
        msg[1..].copy_from_slice(&self.device.address);
        syscall3(SYS_DEVIOCTL, 9, 0x70d, msg.as_ptr() as u64) == 0
    }
    pub fn take_request() -> Option<(u8, [u8; 6])> {
        let mut msg = [0u8; 7];
        (syscall3(SYS_DEVIOCTL, 9, 0x70e, msg.as_mut_ptr() as u64) == 0)
            .then(|| (msg[0], msg[1..].try_into().unwrap()))
    }
}

/// Classic Bluetooth pairing. Only the initiating task can read
/// the controller prompt. Preserve the full snapshot when answering it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BluetoothPairing([u8; 12]);

impl BluetoothPairing {
    /// Restricted to the desktop Bluetooth agent. Pass these opaque records
    /// only to the per-user keyring and clear them after use.
    pub fn save_bond(record: &mut [u8; 30]) -> bool {
        syscall3(SYS_DEVIOCTL, 9, 0x709, record.as_mut_ptr() as u64) == 0
    }
    pub fn reconnect(record: &[u8; 30]) -> bool {
        syscall3(SYS_DEVIOCTL, 9, 0x70a, record.as_ptr() as u64) == 0
    }
    pub fn begin(address: [u8; 6]) -> bool {
        let mut msg = [0u8; 12];
        msg[1..7].copy_from_slice(&address);
        syscall3(SYS_DEVIOCTL, 9, 0x704, msg.as_ptr() as u64) == 0
    }

    pub fn current() -> Option<Self> {
        let mut msg = [0u8; 12];
        (syscall3(SYS_DEVIOCTL, 9, 0x705, msg.as_mut_ptr() as u64) == 0).then_some(Self(msg))
    }

    pub fn input_kind(self) -> u8 { self.0[7] }
    pub fn phase(self) -> u8 {
        self.0[0]
    }
    pub fn address(self) -> [u8; 6] {
        self.0[1..7].try_into().unwrap()
    }
    pub fn number(self) -> u32 {
        u32::from_le_bytes(self.0[8..].try_into().unwrap())
    }
    pub fn answer(self, accept: bool) -> bool {
        let op = if accept {
            0x706
        } else if matches!(self.phase(), 2 | 3) {
            0x707
        } else {
            0x708
        };
        syscall3(SYS_DEVIOCTL, 9, op, self.0.as_ptr() as u64) == 0
    }
}

/// Retrieve crash report for a terminated thread.
/// Returns bytes written to buf, or 0 if no crash report exists for that TID.
/// Buffer must be large enough for the kernel's CrashReport struct.
pub fn get_crash_info(tid: u32, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_GET_CRASH_INFO,
        tid as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

// =========================================================================
// Disk / Partition management
// =========================================================================

/// List all block devices. Use a 64-byte buffer per device. A smaller
/// buffer selects the legacy 32-byte stride without labels.
///   [0]      id (u8)
///   [1]      disk_id (u8)
///   [2]      partition (0xFF = whole disk, else partition index)
///   [3]      flags, bit 0 = removable (x86-64)
///   [4]      transport (0 unspecified, 1 ATA, 2 SATA, 3 USB, 4 SD)
///   [5..8]   reserved
///   [8..16]  start_lba (u64 LE)
///   [16..24] size_sectors (u64 LE)
///   [24..64] device label (NUL padded, 64-byte stride only)
/// Returns number of devices.
pub fn disk_list(buf: &mut [u8]) -> u32 {
    syscall2(SYS_DISK_LIST, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// List partitions for a specific disk. Each 32-byte entry:
///   [0]      index (u8)
///   [1]      part_type (see `partition::partition_type_name`)
///   [2]      bootable (0 or 1)
///   [3]      scheme (0=MBR, 1=GPT, 2=None)
///   [4..8]   padding
///   [8..16]  start_lba (u64 LE)
///   [16..24] size_sectors (u64 LE)
///   [24..32] padding
/// Returns number of partitions found, or u32::MAX on error.
pub fn disk_partitions(disk_id: u32, buf: &mut [u8]) -> u32 {
    syscall3(
        SYS_DISK_PARTITIONS,
        disk_id as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Read raw sectors from a block device.
/// Returns number of sectors read, or u32::MAX on error.
pub fn disk_read(device_id: u32, lba: u64, count: u32, buf: &mut [u8]) -> u32 {
    syscall5(
        SYS_DISK_READ,
        device_id as u64,
        lba,
        count as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    )
}

/// Write raw sectors to a block device.
/// Returns number of sectors written, or u32::MAX on error.
pub fn disk_write(device_id: u32, lba: u64, count: u32, buf: &[u8]) -> u32 {
    syscall5(
        SYS_DISK_WRITE,
        device_id as u64,
        lba,
        count as u64,
        buf.as_ptr() as u64,
        buf.len() as u64,
    )
}

/// Create/update an MBR partition entry.
/// `entry` is a 16-byte buffer:
///   [0]      partition index (0-3)
///   [1]      type byte (0x07, 0x0B, 0x0C, etc.)
///   [2]      bootable (0 or 0x80)
///   [3]      padding
///   [4..8]   start_lba (u32 LE)
///   [8..12]  size_sectors (u32 LE)
///   [12..16] padding
/// Returns 0 on success, u32::MAX on error.
pub fn partition_create(disk_id: u32, entry: &[u8; 16]) -> u32 {
    syscall3(
        SYS_PARTITION_CREATE,
        disk_id as u64,
        entry.as_ptr() as u64,
        16,
    )
}

/// Delete an MBR partition entry (zero it out).
/// Returns 0 on success, u32::MAX on error.
pub fn partition_delete(disk_id: u32, index: u32) -> u32 {
    syscall2(SYS_PARTITION_DELETE, disk_id as u64, index as u64)
}

/// Re-scan partition table and re-register block devices.
/// Returns number of partitions found.
pub fn partition_rescan(disk_id: u32) -> u32 {
    syscall1(SYS_PARTITION_RESCAN, disk_id as u64)
}

/// In place of a disk number: the disc in the CD, DVD or Blu-ray drive.
/// Ejecting it opens the tray.
pub const DISC: u32 = 255;

/// Safely eject a removable disk. Flushes data, unmounts all partitions,
/// and removes the block device. Returns 0 on success.
pub fn disk_eject(disk_id: u32) -> u32 {
    syscall1(SYS_DISK_EJECT, disk_id as u64)
}

/// Get the system hostname. Copies hostname into `buf`.
/// Returns the number of bytes written, or `u32::MAX` on error.
pub fn get_hostname(buf: &mut [u8]) -> u32 {
    syscall2(SYS_GET_HOSTNAME, buf.as_mut_ptr() as u64, buf.len() as u64)
}

/// Set the system hostname.
/// Returns 0 on success, `u32::MAX` on error. Max 63 bytes.
pub fn set_hostname(name: &str) -> u32 {
    syscall2(SYS_SET_HOSTNAME, name.as_ptr() as u64, name.len() as u64)
}

/// List all open pipes. Each 80-byte entry:
///   [0..4]   pipe_id (u32 LE)
///   [4..8]   buffered_bytes (u32 LE)
///   [8..72]  name (64 bytes, null-terminated)
///   [72..80] padding
/// Returns total pipe count.
pub fn pipe_list(buf: &mut [u8]) -> u32 {
    syscall2(SYS_PIPE_LIST, buf.as_mut_ptr() as u64, buf.len() as u64)
}

// =========================================================================
// Text-mode console I/O (nogui mode only)
// =========================================================================

/// Write a string to the kernel framebuffer text console.
/// Only functional when the kernel was booted with `nogui`.
/// Returns number of bytes written.
pub fn con_write(s: &str) -> u32 {
    syscall2(SYS_CON_WRITE, s.as_ptr() as u64, s.len() as u64)
}

/// 0 bytes if the text console is not in use.
fn con_read(buf: &mut [u8], len: u32) -> usize {
    match syscall2(SYS_CON_READ, buf.as_mut_ptr() as u64, len as u64) {
        u32::MAX => 0,
        n => n as usize,
    }
}

/// Read a line from the keyboard (with echo) into `buf`. For the text console
/// itself only: programs read their standard input.
/// Blocks until Enter is pressed.
/// Returns number of bytes read (not including null terminator).
pub fn con_read_line(buf: &mut [u8]) -> usize {
    let len = buf.len().min(4095) as u32;
    con_read(buf, len)
}

/// Read a password line (no echo, shows `*` instead) into `buf`.
/// Blocks until Enter is pressed.
/// Returns number of bytes read.
pub fn con_read_password(buf: &mut [u8]) -> usize {
    let len = (buf.len().min(4095) as u32) | 0x8000_0000;
    con_read(buf, len)
}

/// Non-blocking keyboard poll for the text console itself. Programs use
/// [`crate::keys::Keys`]. Always 0 on the desktop.
/// Returns the Unicode codepoint of the next key press, or 0 if none pending.
/// Special values: 0x03 = Ctrl+C, 0x04 = Ctrl+D.
/// Bit 29 set = Ctrl modifier held.
pub fn con_poll_key() -> u32 {
    match syscall0(SYS_CON_POLL_KEY) {
        u32::MAX => 0,
        key => key,
    }
}

/// Return the current text console size as `(columns, rows)`.
/// Values are derived from the framebuffer resolution and the kernel font size (8×16).
/// Returns (0, 0) if not in nogui mode or console not yet initialised.
pub fn con_get_size() -> (u32, u32) {
    let packed = syscall0(SYS_CON_GET_SIZE);
    (packed >> 16, packed & 0xFFFF)
}

/// Resize the text console to exactly `cols` columns and `rows` rows.
/// Recomputes cell dimensions from the framebuffer, clears the screen, homes cursor.
/// Returns new `(cols, rows)` on success, `(0, 0)` on failure.
pub fn con_resize(cols: u32, rows: u32) -> (u32, u32) {
    let packed = syscall1(SYS_CON_RESIZE, ((cols << 16) | rows) as u64);
    (packed >> 16, packed & 0xFFFF)
}

/// Set console mode flags. Returns the previous flags value.
///
/// Flags bitmask:
/// - `CON_MODE_HIDE_CURSOR`   (0x01): hide the blinking cursor block
/// - `CON_MODE_NO_AUTOSCROLL` (0x02): disable automatic scrolling on newline at bottom
///
/// Example — enter fullscreen TUI mode:
/// ```no_run
/// con_set_mode(CON_MODE_HIDE_CURSOR | CON_MODE_NO_AUTOSCROLL);
/// ```
/// Example — restore on exit:
/// ```no_run
/// con_set_mode(0);
/// ```
pub fn con_set_mode(flags: u32) -> u32 {
    syscall1(SYS_CON_SET_MODE, flags as u64)
}

/// Cursor-hide flag for [`con_set_mode`].
pub const CON_MODE_HIDE_CURSOR: u32 = 0x01;
/// Disable-auto-scroll flag for [`con_set_mode`].
pub const CON_MODE_NO_AUTOSCROLL: u32 = 0x02;

pub use crate::keys::*;

// =========================================================================
// Thermal sensors
// =========================================================================

/// Raw entry returned by [`thermal_read`].
///
/// Layout matches the kernel ABI (8 bytes per entry):
/// - `src_type`: 0=IntelCpu, 1=AmdCpu, 2=Lm75, 3=Smbus, 4=IntelPch, 5=IntelProcessor, 6=Nvme, 7=AcpiZone, 8=GraphicsCard
/// - `src_id`:   core index, SMBus address or NVMe disk number
/// - `temp_x10`: temperature in 0.1 °C units (signed)
#[derive(Debug, Clone, Copy)]
pub struct ThermalEntry {
    pub src_type: u8,
    pub src_id: u8,
    pub temp_x10: i32,
}

impl ThermalEntry {
    /// Name to translate, and the number of the sensor if there can be several
    pub fn label(&self) -> (&'static str, Option<u8>) {
        match self.src_type {
            0 | 1 | 5 => ("Processor", None),
            2 | 3 => ("Board sensor", Some(self.src_id)),
            4 => ("Chipset", None),
            6 => ("NVMe disk", Some(self.src_id)),
            7 => ("Firmware sensor", Some(self.src_id.saturating_add(1))),
            8 => ("Graphics card", Some(self.src_id.saturating_add(1))),
            _ => ("Other sensor", Some(self.src_id)),
        }
    }
}

/// Read all registered thermal sensors.
///
/// Returns a `Vec` of up to `max` entries.  Pass a large value (e.g. 32)
/// to retrieve every available sensor.
pub fn thermal_read(max: u32) -> alloc::vec::Vec<ThermalEntry> {
    use alloc::vec;
    if max == 0 {
        return vec![];
    }
    let entry_size = 8usize;
    let mut buf = vec![0u8; max as usize * entry_size];
    let count = syscall2(SYS_THERMAL_READ, buf.as_mut_ptr() as u64, max as u64) as usize;
    let count = count.min(max as usize);
    let mut out = alloc::vec::Vec::with_capacity(count);
    for i in 0..count {
        let off = i * entry_size;
        let src_type = buf[off];
        let src_id = buf[off + 1];
        let temp_x10 = i32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
        out.push(ThermalEntry {
            src_type,
            src_id,
            temp_x10,
        });
    }
    out
}

/// Read the primary CPU temperature in 0.1 °C units.
///
/// Returns `None` if no CPU thermal sensor is available on this hardware.
pub fn thermal_cpu() -> Option<i32> {
    let v = syscall0(SYS_THERMAL_CPU);
    if v == u32::MAX {
        None
    } else {
        Some(v as i32)
    }
}

// =========================================================================
// ACPI power management
// =========================================================================

/// Request an ACPI sleep / power state.
///
/// | `state` | Meaning           |
/// |---------|-------------------|
/// | 0       | S0 — no-op        |
/// | 3       | Sleep             |
/// | 5       | S5 — power off    |
///
/// Returns `Ok(())` on success, `Err(())` for an unrecognised state.
pub fn acpi_sleep(state: u32) -> Result<(), ()> {
    if syscall1(SYS_ACPI_SLEEP, state as u64) == u32::MAX {
        Err(())
    } else {
        Ok(())
    }
}

/// Get the current CPU P-state frequency ratio byte.
///
/// On Intel this is `IA32_PERF_CTL[15:8]`; on AMD `PERF_CTL[7:0]`.
/// Returns `None` if the kernel call fails.
pub fn acpi_perf_get() -> Option<u8> {
    let v = syscall2(SYS_ACPI_PERF, 0, 0);
    if v == u32::MAX {
        None
    } else {
        Some(v as u8)
    }
}

/// Set the CPU P-state frequency ratio.
///
/// Returns `Ok(())` on success, `Err(())` on failure.
pub fn acpi_perf_set(ratio: u8) -> Result<(), ()> {
    if syscall2(SYS_ACPI_PERF, 1, ratio as u64) == u32::MAX {
        Err(())
    } else {
        Ok(())
    }
}

// =========================================================================
// I²C / SMBus
// =========================================================================

/// Read a byte from I²C device at 7-bit address `addr`, register `reg`.
///
/// Returns `None` if the device does not ACK or the address/register is out of range.
pub fn i2c_read_byte(addr: u8, reg: u8) -> Option<u8> {
    let v = syscall2(SYS_I2C_READ, addr as u64, reg as u64);
    if v == u32::MAX {
        None
    } else {
        Some(v as u8)
    }
}

/// Write `value` to register `reg` of I²C device at 7-bit address `addr`.
///
/// Returns `Ok(())` on success, `Err(())` on error.
pub fn i2c_write_byte(addr: u8, reg: u8, value: u8) -> Result<(), ()> {
    let v = syscall3(SYS_I2C_WRITE, addr as u64, reg as u64, value as u64);
    if v == u32::MAX {
        Err(())
    } else {
        Ok(())
    }
}

/// Probe whether an I²C device is present at 7-bit address `addr`.
///
/// Returns `true` if the device ACKed the quick-write probe.
pub fn i2c_detect(addr: u8) -> bool {
    syscall1(SYS_I2C_DETECT, addr as u64) == 1
}

// =========================================================================
// Monitor detection
// =========================================================================

/// Returns the number of detected monitors.
pub fn monitor_count() -> u32 {
    syscall0(SYS_MONITOR_COUNT)
}

/// Packed monitor info returned by `monitor_info()`.
///
/// This matches the kernel's `MonitorInfoFlat` layout (92 bytes, `repr(C, packed)`).
#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct MonitorInfoFlat {
    pub id: u32,
    pub gpu_output: u32,
    pub manufacturer: [u8; 4],
    pub model_name: [u8; 14],
    pub serial_string: [u8; 14],
    pub serial_number: u32,
    pub product_code: u16,
    pub manufacture_year: u16,
    pub manufacture_week: u8,
    pub _pad0: u8,
    pub width_mm: u16,
    pub height_mm: u16,
    pub gamma: u16,
    pub native_width: u32,
    pub native_height: u32,
    pub native_refresh_100: u32,
    pub color_depth: u8,
    pub is_digital: u8,
    pub has_edid: u8,
    pub _pad1: u8,
    pub mode_count: u32,
    pub red_x: u16,
    pub red_y: u16,
    pub green_x: u16,
    pub green_y: u16,
    pub blue_x: u16,
    pub blue_y: u16,
    pub white_x: u16,
    pub white_y: u16,
}

/// Get monitor info for monitor `id`. Returns `None` if the monitor does not exist.
pub fn monitor_info(id: u32) -> Option<MonitorInfoFlat> {
    let mut buf = [0u8; 128];
    let ret = syscall2(SYS_MONITOR_INFO, id as u64, buf.as_mut_ptr() as u64);
    if ret == u32::MAX {
        return None;
    }
    Some(unsafe { core::ptr::read_unaligned(buf.as_ptr() as *const MonitorInfoFlat) })
}

/// Supported display mode from a monitor.
#[derive(Clone, Copy, Default)]
pub struct MonitorMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz_100: u32,
    pub is_preferred: bool,
    pub is_interlaced: bool,
}

/// Get supported modes for monitor `id`. Returns up to 32 modes.
pub fn monitor_modes(id: u32) -> crate::Vec<MonitorMode> {
    let mut buf = [0u32; 128]; // 32 modes × 4 u32
    let count = syscall3(
        SYS_MONITOR_MODES,
        id as u64,
        buf.as_mut_ptr() as u64,
        (buf.len() * 4) as u64,
    );
    let mut modes = crate::Vec::new();
    for i in 0..count as usize {
        if i * 4 + 3 < buf.len() {
            let flags = buf[i * 4 + 3];
            modes.push(MonitorMode {
                width: buf[i * 4],
                height: buf[i * 4 + 1],
                refresh_hz_100: buf[i * 4 + 2],
                is_preferred: flags & 1 != 0,
                is_interlaced: flags & 2 != 0,
            });
        }
    }
    modes
}

/// Get raw EDID bytes for monitor `id`. Returns the EDID block (up to 256 bytes).
pub fn monitor_edid(id: u32) -> crate::Vec<u8> {
    let mut buf = [0u8; 256];
    let n = syscall3(SYS_MONITOR_EDID, id as u64, buf.as_mut_ptr() as u64, 256);
    let len = (n as usize).min(256);
    let mut v = crate::Vec::new();
    v.extend_from_slice(&buf[..len]);
    v
}

/// Passive USB stream inventory. Discovery never starts a transfer or grants
/// recording permission. Addresses may change or be reused after hotplug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbMediaFormat {
    Mjpeg,
    Yuy2,
    PcmInput,
    PcmOutput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbMediaMode {
    pub format: UsbMediaFormat,
    pub interface: u8,
    pub alternate: u8,
    pub endpoint: u8,
    pub isochronous: bool,
    pub format_index: u8,
    pub frame_index: u8,
    pub width_or_channels: u16,
    pub height_or_bits: u16,
    /// UVC interval in 100 ns units or UAC sample rate in Hz.
    pub interval_or_hz: u32,
    pub vendor_id: u16,
    pub product_id: u16,
    pub address: u8,
    pub port: u8,
    pub packet_size: u16,
}

/// Read up to 32 representative video and audio modes. Requires device access.
pub fn usb_media_modes() -> Option<alloc::vec::Vec<UsbMediaMode>> {
    let mut buf = [0; 32 * 24];
    let count = sysinfo(11, &mut buf) as usize;
    if count > 32 { return None; }
    let mut rows = alloc::vec::Vec::with_capacity(count);
    for b in buf.chunks_exact(24).take(count) {
        let word = |p: usize| u16::from_le_bytes([b[p], b[p + 1]]);
        rows.push(UsbMediaMode {
            format: match (b[0], b[5]) {
                (1, 1) => UsbMediaFormat::Mjpeg,
                (1, 2) => UsbMediaFormat::Yuy2,
                (2, 3) => UsbMediaFormat::PcmInput,
                (3, 3) => UsbMediaFormat::PcmOutput,
                _ => continue,
            },
            interface: b[1],
            alternate: b[2],
            endpoint: b[3],
            isochronous: b[4] == 1,
            format_index: b[6],
            frame_index: b[7],
            width_or_channels: word(8),
            height_or_bits: word(10),
            interval_or_hz: u32::from_le_bytes(b[12..16].try_into().unwrap()),
            vendor_id: word(16),
            product_id: word(18),
            address: b[20],
            port: b[21],
            packet_size: word(22),
        });
    }
    Some(rows)
}

/// ACPI power sources. Unknown telemetry is distinct from a missing battery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerSources {
    pub slots: u32,
    pub present: Option<u32>,
    pub plugged_in: Option<bool>,
    /// ACPI _BST flags. 1 discharging, 2 charging, 4 critical.
    pub state: Option<u32>,
    pub percent: Option<u32>,
}

pub fn power_sources() -> Option<PowerSources> {
    let mut data = [u32::MAX; 5];
    if syscall3(SYS_SYSINFO, 12, data.as_mut_ptr() as u64, 20) != 20 {
        return None;
    }
    Some(PowerSources {
        slots: data[0],
        present: (data[1] <= data[0]).then_some(data[1]),
        plugged_in: (data[2] <= 1).then_some(data[2] == 1),
        state: (data[3] <= 7).then_some(data[3]),
        percent: (data[4] <= 100).then_some(data[4]),
    })
}

/// What programs ask to keep awake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeepAwake {
    pub display: bool,
    pub system: bool,
}

/// For the one session that decides about rest: requests that count only once
/// end with this call. Nothing is kept awake on kernels without the call.
pub fn keep_awake() -> KeepAwake {
    let kinds = syscall3(SYS_SYSINFO, 23, 0, 0);
    if kinds > 3 {
        return KeepAwake::default();
    }
    KeepAwake { display: kinds & 1 != 0, system: kinds & 2 != 0 }
}

/// Count as activity now. Repeat it at least once per minute as long as the
/// display or the computer has to stay awake. Nothing happens on older kernels.
pub fn stay_awake(display: bool, system: bool) {
    syscall3(SYS_SYSINFO, 24, display as u64 | (system as u64) << 1, 0);
}

/// Default USB interfaces, including unsupported ones. A class name describes
/// the descriptor and does not imply an operational driver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsbInterfaceInfo {
    pub vendor: u16,
    pub product: u16,
    pub address: u8,
    pub port: u8,
    pub interface: u8,
    pub class: [u8; 3],
    pub controller: u8,
    /// 0 unknown or on demand, 1 bound, 2 unbound, 3 probe failed.
    pub binding: u8,
    pub name: alloc::string::String,
    /// Cached descriptor details, unavailable on kernels with the original inventory ABI.
    pub details: Option<UsbInterfaceDetails>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsbEndpointInfo {
    pub address: u8,
    pub attributes: u8,
    /// Raw wMaxPacketSize, including additional transaction bits where applicable.
    pub max_packet_size: u16,
    pub interval: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsbInterfaceDetails {
    /// USB specification and device release numbers in binary-coded decimal.
    pub usb_version: u16,
    pub device_revision: u16,
    /// Raw device descriptor class, subclass and protocol.
    pub device_class: [u8; 3],
    /// 1 low, 2 full, 3 high, 4 SuperSpeed.
    pub speed: u8,
    pub configurations: u8,
    pub configuration: u8,
    /// Advertised endpoint-zero packet size in bytes.
    pub ep0_packet_size: u16,
    /// Number of parsed default interfaces in the selected configuration.
    pub interfaces: u8,
    /// Number of parsed settings for this interface, including the default.
    pub alternate_settings: u8,
    /// Number of endpoints in the default alternate setting.
    pub endpoints: u8,
    /// Up to 30 descriptors from the default alternate setting.
    pub endpoint_descriptors: alloc::vec::Vec<UsbEndpointInfo>,
}

const USB_EXTENDED_ROW: usize = 200;

/// Lightweight USB class inventory, used by frequently refreshed device views.
pub fn usb_interfaces() -> Option<alloc::vec::Vec<UsbInterfaceInfo>> {
    let mut buf = [0; 64 * 32];
    let count = sysinfo(13, &mut buf) as usize;
    parse_usb_interfaces(&buf, count, 32)
}

/// Request descriptor details, falling back to class inventory on older kernels.
pub fn usb_interfaces_with_details() -> Option<alloc::vec::Vec<UsbInterfaceInfo>> {
    let mut buf = alloc::vec![0; 256 * USB_EXTENDED_ROW];
    let count = sysinfo(18, &mut buf) as usize;
    if count == u32::MAX as usize {
        return usb_interfaces();
    }
    parse_usb_interfaces(&buf, count, USB_EXTENDED_ROW)
}

fn parse_usb_interfaces(buf: &[u8], count: usize, stride: usize) -> Option<alloc::vec::Vec<UsbInterfaceInfo>> {
    if count > buf.len() / stride { return None; }
    let mut entries = alloc::vec::Vec::with_capacity(count);
    for row in buf.chunks_exact(stride).take(count) {
        let name = row[12..32].split(|b| *b == 0).next()?;
        entries.push(UsbInterfaceInfo {
            vendor: u16::from_le_bytes([row[0], row[1]]),
            product: u16::from_le_bytes([row[2], row[3]]),
            address: row[4],
            port: row[5],
            interface: row[6],
            class: [row[7], row[8], row[9]],
            controller: row[10], binding: row[11],
            name: core::str::from_utf8(name).ok()?.into(),
            details: (stride == USB_EXTENDED_ROW).then(|| UsbInterfaceDetails {
                usb_version: u16::from_le_bytes([row[32], row[33]]),
                device_revision: u16::from_le_bytes([row[34], row[35]]),
                device_class: [row[36], row[37], row[38]],
                speed: row[39],
                configurations: row[40],
                configuration: row[41],
                ep0_packet_size: u16::from_le_bytes([row[42], row[43]]),
                interfaces: row[44],
                alternate_settings: row[45],
                endpoints: row[46],
                endpoint_descriptors: row[48..].chunks_exact(5)
                    .take(row[47].min(30) as usize)
                    .map(|ep| UsbEndpointInfo {
                        address: ep[0],
                        attributes: ep[1],
                        max_packet_size: u16::from_le_bytes([ep[2], ep[3]]),
                        interval: ep[4],
                    }).collect(),
            }),
        });
    }
    Some(entries)
}

/// One enumerated PCI function. Binding is independent of the PCI class:
/// 0 platform-managed, 1 registered, 2 unbound, 3 initialization failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PciDeviceInfo {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor: u16,
    pub product: u16,
    pub revision: u8,
    pub class: [u8; 3],
    /// Subsystem vendor and device IDs, when the header supplies them.
    pub subsystem: Option<[u16; 2]>,
    /// PCI header type including the multifunction bit.
    pub header_type: Option<u8>,
    /// Legacy INTx pin (1=A through 4=D) and firmware interrupt line.
    /// These describe configuration space, not the current interrupt routing.
    pub interrupt_pin: Option<u8>,
    pub interrupt_line: Option<u8>,
    pub binding: u8,
    /// The desktop used this graphics card until it failed. The processor
    /// draws until the next start.
    pub acceleration_lost: bool,
    pub driver: alloc::string::String,
    pub path: alloc::string::String,
}

impl PciDeviceInfo {
    /// The graphics driver that this start asked for gave up.
    pub fn graphics_stopped(&self) -> bool {
        self.binding == 3 && self.driver == "Driver module"
    }
    /// A graphics card that only shows the picture of the firmware
    pub fn basic_picture(&self) -> bool {
        self.binding == 1 && self.class[0] == 3 && self.driver.ends_with(" firmware display")
    }
}

/// Activate an installed managed PCI driver. Requires UID 0 and CAP_DEVICE.
/// Supply the exact signed catalog, or None for a locally approved folder.
/// Returns zero for immediate activation, one for partial activation or
/// a negative errno. No path or executable is supplied to the kernel.
pub fn activate_pci_driver(id: [u16; 2], proof: Option<(&[u8], &[u8])>) -> i32 {
    let mut request = [0u8; 24];
    request[..2].copy_from_slice(&id[0].to_le_bytes());
    request[2..4].copy_from_slice(&id[1].to_le_bytes());
    if let Some((index, signature)) = proof {
        if index.is_empty() || index.len() > 1024 * 1024 || signature.len() != 384 {
            return -22;
        }
        request[4..8].copy_from_slice(&(index.len() as u32).to_le_bytes());
        request[8..16].copy_from_slice(&(index.as_ptr() as u64).to_le_bytes());
        request[16..].copy_from_slice(&(signature.as_ptr() as u64).to_le_bytes());
    }
    syscall3(SYS_DEVIOCTL, 9, 0x0710, request.as_ptr() as u64) as i32
}

/// Driver development, only in a virtual machine whose host allows it, else
/// -38. These need UID 0 and CAP_DEVICE.
fn driver_module(command: u64, name: &str, text: &mut [u8]) -> i32 {
    let mut request = [0u8; 24];
    request[..4].copy_from_slice(&(name.len() as u32).to_le_bytes());
    request[4..8].copy_from_slice(&(text.len() as u32).to_le_bytes());
    request[8..16].copy_from_slice(&(name.as_ptr() as u64).to_le_bytes());
    request[16..].copy_from_slice(&(text.as_mut_ptr() as u64).to_le_bytes());
    syscall3(SYS_DEVIOCTL, 9, command, request.as_ptr() as u64) as i32
}
/// Load `/System/Drivers/modules/NAME.mod`. It starts in the background.
pub fn load_driver_module(name: &str) -> i32 {
    driver_module(0x0714, name, &mut [])
}
/// Begin to unload it. -16 while programs use its files.
pub fn unload_driver_module(name: &str) -> i32 {
    driver_module(0x0715, name, &mut [])
}
/// State and details: starting, running, failed, stopping, defective, rejected
/// or unloaded.
pub fn driver_module_status(name: &str) -> Option<[alloc::string::String; 2]> {
    let mut text = [0u8; 1024];
    let n = driver_module(0x0716, name, &mut text);
    let text = text.get(..usize::try_from(n).ok()?).filter(|t| !t.is_empty())?;
    let text = alloc::string::String::from_utf8_lossy(text);
    let (state, detail) = text.split_once('\n')?;
    Some([state.into(), detail.into()])
}

fn own_driver(command: u64, name: &str, file: &[u8], text: &mut [u8]) -> i32 {
    let mut request = [0u8; 40];
    request[..4].copy_from_slice(&(name.len() as u32).to_le_bytes());
    request[4..8].copy_from_slice(&(file.len() as u32).to_le_bytes());
    request[8..12].copy_from_slice(&(text.len() as u32).to_le_bytes());
    request[16..24].copy_from_slice(&(name.as_ptr() as u64).to_le_bytes());
    request[24..32].copy_from_slice(&(file.as_ptr() as u64).to_le_bytes());
    request[32..].copy_from_slice(&(text.as_mut_ptr() as u64).to_le_bytes());
    syscall3(SYS_DEVIOCTL, 9, command, request.as_ptr() as u64) as i32
}
/// Install a driver that was built for this very kernel. It starts with the
/// next start of the system. Only driverctl may, with CAP_DEVICE
/// and an approval of `Action::InstallDriver` for this name.
pub fn install_own_driver(name: &str, file: &[u8]) -> Result<(), (i32, alloc::string::String)> {
    let mut text = [0u8; 512];
    match own_driver(0x0717, name, file, &mut text) {
        0 => Ok(()),
        code => {
            let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
            Err((code, alloc::string::String::from_utf8_lossy(&text[..end]).into_owned()))
        }
    }
}
/// Remove an installed one. If it runs, it stays until the next start.
pub fn remove_own_driver(name: &str) -> i32 {
    own_driver(0x0718, name, &[], &mut [])
}
/// A line for each: name, state and reason, separated by tabs. The state is a
/// state of `driver_module_status`, or waiting, skipped or blocked.
pub fn own_drivers() -> Result<alloc::string::String, i32> {
    let mut text = alloc::vec![0u8; 16 * 1024];
    let n = own_driver(0x0719, "", &[], &mut text);
    let text = text.get(..usize::try_from(n).map_err(|_| n)?).unwrap_or(&[]);
    Ok(alloc::string::String::from_utf8_lossy(text).into_owned())
}
/// The last lines that a driver of the owner printed: milliseconds since the
/// start of the system, a tab and the text.
pub fn own_driver_log(name: &str) -> alloc::string::String {
    let mut text = alloc::vec![0u8; 64 * 1024];
    let n = own_driver(0x071a, name, &[], &mut text);
    let text = usize::try_from(n).ok().and_then(|n| text.get(..n)).unwrap_or(&[]);
    alloc::string::String::from_utf8_lossy(text).into_owned()
}

/// Start the Windows driver package that was installed for a PCI function.
/// Requires UID 0 and CAP_DEVICE. Zero: started. -95: the device keeps its
/// driver until the next start. -19: no package or device.
pub fn start_windows_driver(at: [u8; 3]) -> i32 {
    syscall3(SYS_DEVIOCTL, 9, 0x0711, at.as_ptr() as u64) as i32
}
/// Whether anyOS can use a Windows display driver on this card in this start.
/// Requires CAP_DEVICE.
pub fn windows_display_usable(at: [u8; 3]) -> bool {
    windows_display(at, 0) == 0
}
/// Stop the Windows display driver of a card. The desktop returns to the driver
/// of anyOS first. False if that is only possible at the next start. Requires UID 0 and
/// CAP_DEVICE.
pub fn stop_windows_display(at: [u8; 3]) -> bool {
    windows_display(at, 1) == 0
}
/// True if the desktop is on this PCI function.
pub fn windows_display_owner(at: [u8; 3]) -> bool {
    windows_display(at, 2) == 1
}
/// The firmware handoff has left no confirmed picture.
pub fn windows_display_dark() -> bool {
    windows_display([0; 3], 3) == 1
}
/// Boot only. Same privilege and package checks as start_windows_driver.
pub fn start_boot_display(at: [u8; 3]) -> i32 {
    windows_display(at, 4) as i32
}
/// Whether init should wait for a package on the desktop card.
pub fn boot_display_package() -> bool {
    windows_display([0; 3], 6) == 1
}
/// Called once by init before sign-in. True requests recovery on the next boot.
pub fn finish_boot_display() -> bool {
    windows_display([0; 3], 5) == 1
}
fn windows_display([bus, slot, function]: [u8; 3], what: u8) -> u32 {
    let request = [bus, slot, function, what];
    syscall3(SYS_DEVIOCTL, 9, 0x071d, request.as_ptr() as u64) as u32
}
/// Changes whenever a Windows driver changes its state. Requires CAP_DEVICE.
pub fn windows_driver_revision() -> u32 {
    syscall3(SYS_DEVIOCTL, 9, 0x0713, 0) as u32
}
/// Name of the device in its Windows driver package, which may be empty, and
/// what became of the driver of this PCI function. Requires CAP_DEVICE.
pub fn windows_driver_status(at: [u8; 3]) -> Option<[alloc::string::String; 2]> {
    let mut text = [0u8; 512];
    let mut request = [0u8; 16];
    request[..3].copy_from_slice(&at);
    request[4..8].copy_from_slice(&(text.len() as u32).to_le_bytes());
    request[8..].copy_from_slice(&(text.as_mut_ptr() as u64).to_le_bytes());
    let n = syscall3(SYS_DEVIOCTL, 9, 0x0712, request.as_ptr() as u64) as usize;
    let text = text.get(..n).filter(|t| !t.is_empty())?;
    let text = alloc::string::String::from_utf8_lossy(text);
    let (name, status) = text.split_once('\n')?;
    Some([name.into(), status.into()])
}

/// A device that a Windows driver package can serve: a PCI function, or a
/// Bluetooth adapter on USB
#[derive(Clone, Debug)]
pub struct DriverTarget {
    pub usb: bool,
    /// Bus, device and function. USB devices are on bus 255 with their address.
    pub place: [u8; 3],
    pub id: [u16; 2],
    pub class: [u8; 3],
    pub subsystem: Option<[u16; 2]>,
    pub revision: u16,
    /// No driver serves it fully. A Bluetooth adapter needs firmware, which
    /// only the package of its vendor has.
    pub missing: bool,
    /// The graphics driver that this start asked for gave up. There is no
    /// package for it, and the screen works without.
    pub graphics_stopped: bool,
    /// A graphics card with the picture of the firmware: it works, without 3D.
    pub basic_picture: bool,
}
pub fn driver_targets() -> alloc::vec::Vec<DriverTarget> {
    let pci = pci_devices().unwrap_or_default();
    // Bridges belong to the kernel.
    let own = pci.into_iter().filter(|p| p.class[0] != 6);
    let mut all: alloc::vec::Vec<_> = own
        .map(|p| DriverTarget {
            usb: false,
            place: [p.bus, p.device, p.function],
            id: [p.vendor, p.product],
            class: p.class,
            subsystem: p.subsystem,
            revision: p.revision.into(),
            missing: matches!(p.binding, 2 | 3),
            graphics_stopped: p.graphics_stopped(),
            basic_picture: p.basic_picture(),
        })
        .collect();
    let usb = usb_interfaces_with_details().unwrap_or_default();
    all.extend(usb.iter().filter_map(UsbInterfaceInfo::driver_target));
    all
}

impl DriverTarget {
    pub fn accepts_windows_update(&self) -> bool {
        self.usb || crate::pci_roles::windows_update(self.id[0], self.id[1], self.class)
    }
}

/// Only offer packages to devices that can use them. Keep manual package
/// operations and driver status queries on the full list.
pub fn driver_update_targets() -> alloc::vec::Vec<DriverTarget> {
    let mut targets = driver_targets();
    targets.retain(DriverTarget::accepts_windows_update);
    targets
}

impl UsbInterfaceInfo {
    pub fn driver_target(&self) -> Option<DriverTarget> {
        if (self.class, self.interface, self.controller) != ([0xe0, 1, 1], 0, 3) {
            return None;
        }
        let place = [0xff, self.address, 0];
        let state = windows_driver_status(place);
        Some(DriverTarget {
            usb: true,
            place,
            id: [self.vendor, self.product],
            class: self.class,
            subsystem: None,
            revision: self.details.as_ref().map_or(0, |d| d.device_revision),
            missing: !state.is_some_and(|[_, s]| s == "running" || s == "starting"),
            graphics_stopped: false,
            basic_picture: false,
        })
    }
}

/// Query the kernel snapshot without touching PCI configuration space.
pub fn pci_devices() -> Option<alloc::vec::Vec<PciDeviceInfo>> {
    let extended_count = sysinfo(17, &mut []);
    let (cmd, stride, count) = if extended_count != u32::MAX {
        (17, 88, extended_count as usize)
    } else {
        (14, 80, sysinfo(14, &mut []) as usize)
    };
    if count > 65536 { return None; }
    let mut buf = alloc::vec![0; count * stride];
    if count != 0 && sysinfo(cmd, &mut buf) as usize != count { return None; }
    let mut devices = alloc::vec::Vec::with_capacity(count);
    for row in buf.chunks_exact(stride) {
        let field = |s: &[u8]| {
            alloc::string::String::from_utf8_lossy(s.split(|b| *b == 0).next().unwrap_or(&[])).into_owned()
        };
        devices.push(PciDeviceInfo {
            bus: row[0], device: row[1], function: row[2], binding: row[3],
            vendor: u16::from_le_bytes([row[4], row[5]]),
            product: u16::from_le_bytes([row[6], row[7]]),
            class: [row[8], row[9], row[10]], revision: row[11],
            subsystem: (cmd == 17 && row[83] & 1 != 0).then(|| [
                u16::from_le_bytes([row[84], row[85]]),
                u16::from_le_bytes([row[86], row[87]]),
            ]),
            header_type: (cmd == 17).then(|| row[80]),
            interrupt_pin: (cmd == 17 && (1..=4).contains(&row[81])).then(|| row[81]),
            interrupt_line: (cmd == 17 && (1..=4).contains(&row[81]) && row[82] != 0xff).then(|| row[82]),
            acceleration_lost: cmd == 17 && row[83] & 2 != 0,
            driver: field(&row[12..48]), path: field(&row[48..80]),
        });
    }
    Some(devices)
}

/// Firmware-reported TPM2 start method. Presence does not imply a bound driver.
pub fn tpm2_start_method() -> Option<u32> {
    let mut data = [0; 4];
    (sysinfo(15, &mut data) == 4).then(|| u32::from_le_bytes(data))
}

/// Static ACPI connector description. Capabilities are firmware declarations,
/// not an active USB4 route, DisplayPort session or power contract.
pub struct UsbCConnector {
    /// Registry key for this xHCI controller's first root port, or zero if unknown.
    pub first_root: u8,
    pub controller: [u8; 3],
    /// One-based root port numbers. Zero means no companion.
    pub ports: [u8; 3],
    pub kind: u8,
    pub retimers: u8,
    pub displayport: bool,
    pub usb4: bool,
    pub panel: u8,
    pub group: u8,
    pub position: u8,
}

pub fn usb_c_connectors() -> Option<alloc::vec::Vec<UsbCConnector>> {
    let mut rows = [0; 32 * 12];
    let count = sysinfo(19, &mut rows) as usize;
    if count > 32 { return None; }
    Some(rows.chunks_exact(12).take(count).map(|row| UsbCConnector {
        first_root: row[11],
        controller: [row[0], row[1], row[2]],
        ports: [row[3], row[4], row[5]],
        kind: row[6],
        retimers: row[7] & 3,
        displayport: row[7] & 8 != 0,
        usb4: row[7] & 16 != 0,
        panel: row[8],
        group: row[9],
        position: row[10],
    }).collect())
}

/// Commit the running kernel was built from.
pub struct KernelSource {
    /// What a driver has to name: the commit, and "+" and a checksum of the
    /// differences if there were any.
    pub id: alloc::string::String,
    pub commit: alloc::string::String,
    /// The sources differed from the commit. They cannot be obtained.
    pub changed: bool,
}

/// None when the kernel was not built from a Git checkout.
pub fn kernel_source() -> Option<KernelSource> {
    let mut data = [0; 65];
    let count = sysinfo(22, &mut data) as usize;
    let text = core::str::from_utf8(data.get(..count)?).ok()?;
    let (commit, changed) = text.split_once('+').map_or((text, false), |t| (t.0, true));
    (commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit())).then(|| KernelSource {
        id: text.into(),
        commit: commit.into(),
        changed,
    })
}

/// Present ACPI fans. An unreadable speed is distinct from a stopped fan.
pub fn acpi_fans() -> Option<alloc::vec::Vec<Option<u32>>> {
    let mut data = [0; 16 * 4];
    let count = sysinfo(16, &mut data) as usize;
    if count > 16 { return None; }
    Some(data.chunks_exact(4).take(count).map(|row| {
        let rpm = u32::from_le_bytes([row[0], row[1], row[2], row[3]]);
        (rpm != u32::MAX).then_some(rpm)
    }).collect())
}
