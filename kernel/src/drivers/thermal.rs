//! Thermal sensor driver.
//!
//! Aggregates temperature readings from multiple sources:
//!
//! 1. **Intel CPU** via MSR `IA32_THERM_STATUS` (0x19C) and
//!    `MSR_TEMPERATURE_TARGET` (0x1A2).  Temperature = Tjmax − digital_readout.
//!
//! 2. **AMD CPU** via the host bridge (`drivers/platform/amd_tctl.rs`).
//!
//! 3. **LM75 / TMP75 / LM77** sensors on the SMBus (addresses 0x48–0x4F,
//!    register 0x00 = temperature word big-endian, bits [15:5] = temp × 0.125 °C).
//!
//! 4. **Intel PCI monitors** via the PCH and processor thermal participant.
//!
//! 5. **ACPI thermal zones** via `acpi_pm::zones`, as of their last reading.
//!
//! 6. **Graphics cards**, as reported by their drivers (`thermal/cards.rs`).
//!
//! All temperatures are reported in units of 0.1 °C (e.g. 450 = 45.0 °C).

use crate::drivers::{pci::PciDevice, storage::nvme};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

// ── MSR Addresses ─────────────────────────────────────────────────────────────

pub(crate) mod cards;

#[path = "../../../drivers/platform/intel_dts.rs"]
mod intel_dts;

#[path = "../../../drivers/platform/amd_tctl.rs"]
mod amd_tctl;
/// Index and data register of the host bridge belong together.
static SMN: Spinlock<()> = Spinlock::new(());
pub(crate) fn amd_family(signature: u32) -> u32 {
    amd_tctl::family_model(signature).0
}

// ── Public Types ─────────────────────────────────────────────────────────────

/// CPU vendor identity, detected via CPUID leaf 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuVendor {
    Intel,
    Amd,
    Unknown,
}

/// Identifies the origin of a particular thermal reading.
#[derive(Debug, Clone, Copy)]
pub enum ThermalSource {
    /// Intel CPU core/package sensor; inner value = core index (0 = package).
    IntelCpu(u32),
    IntelPch,
    /// Processor thermal participant via PCI MMIO, independent of CPU MSRs.
    IntelProcessor,
    /// AMD CPU Tctl sensor; inner value = core index (0 = package / Tctl).
    AmdCpu(u32),
    /// LM75/TMP75/LM77 sensor on SMBus; inner value = SMBus address (0x48–0x4F).
    Lm75(u8),
    /// Generic SMBus temperature sensor; inner value = SMBus address.
    Smbus(u8),
    /// NVMe SMART composite temperature by disk number.
    Nvme(u8),
    /// Thermal zone of the firmware
    AcpiZone(u8),
    /// Graphics card by the order in which their drivers reported
    GraphicsCard(u8),
}

/// A single temperature measurement.
#[derive(Debug, Clone, Copy)]
pub struct ThermalReading {
    /// The source that produced this reading.
    pub source: ThermalSource,
    /// Temperature in units of 0.1 °C (e.g. 450 = 45.0 °C).
    /// Negative values are valid (e.g. below ambient for some sensors).
    pub temp_c_x10: i32,
}

// ── Global State ─────────────────────────────────────────────────────────────

/// Registered thermal sources.  Populated by `init()`, read by `read_all()`.
static THERMAL_SOURCES: Spinlock<Vec<ThermalSource>> = Spinlock::new(Vec::new());

// ── Initialization ────────────────────────────────────────────────────────────

/// Detect all available thermal sensors and register them.
///
/// Must be called after PCI scan and SMBus init.  Initialises SMBus if not
/// already done (safe to call multiple times — smbus::init is idempotent once
/// a controller has been found).
pub fn init(pci_devices: &[PciDevice]) {
    // Ensure the SMBus controller is initialised — thermal may be called first.
    crate::drivers::smbus::init(pci_devices);

    let mut sources = THERMAL_SOURCES.lock();
    sources.clear();

    // ── CPU thermal sources ──────────────────────────────────────────────────
    match cpu_vendor() {
        CpuVendor::Intel => {
            if intel_dts_features().is_some() {
                // Prefer the package, falling back to the current core.
                sources.push(ThermalSource::IntelCpu(0));
                crate::serial_verbose_println!("  Thermal: Intel CPU digital sensor registered");
            } else {
                crate::serial_verbose_println!("  Thermal: Intel CPU DTS not available");
            }
        }
        CpuVendor::Amd => {
            if amd_sensor().is_some() {
                sources.push(ThermalSource::AmdCpu(0));
                crate::serial_verbose_println!("  Thermal: AMD CPU Tctl sensor registered");
            } else {
                crate::serial_verbose_println!("  Thermal: AMD CPU sensor not available");
            }
        }
        CpuVendor::Unknown => {
            crate::serial_verbose_println!("  Thermal: Unknown CPU, no CPU thermal source");
        }
    }

    // ── SMBus / I²C thermal sensors ──────────────────────────────────────────
    // LM75-family devices occupy addresses 0x48–0x4F (8 possible addresses).
    for addr in 0x48u8..=0x4F {
        if crate::drivers::smbus::quick_write(addr) {
            sources.push(ThermalSource::Lm75(addr));
            crate::serial_verbose_println!(
                "  Thermal: LM75/TMP75 detected at SMBus addr {:#04x}",
                addr
            );
        }
    }

    crate::serial_verbose_println!("[OK] Thermal: {} source(s) registered", sources.len());
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Read all registered thermal sources and return a `Vec<ThermalReading>`.
pub fn read_all() -> Vec<ThermalReading> {
    nvme::request_temperatures();
    let mut sources = {
        let guard = THERMAL_SOURCES.lock();
        guard.clone()
    };

    sources.extend(nvme::disks().map(ThermalSource::Nvme));
    let mut readings = Vec::with_capacity(sources.len());
    for source in &sources {
        if let Some(temp) = read_source(source) {
            readings.push(ThermalReading {
                source: *source,
                temp_c_x10: temp,
            });
        }
    }
    if let Some(temp_c_x10) = crate::drivers::comet::temperature() {
        readings.push(ThermalReading { source: ThermalSource::IntelPch, temp_c_x10 });
    }
    if let Some(temp_c_x10) = crate::drivers::comet::processor_temperature() {
        readings.push(ThermalReading { source: ThermalSource::IntelProcessor, temp_c_x10 });
    }
    readings.extend(crate::arch::x86::acpi_pm::zones::temperatures().map(|(zone, temp_c_x10)| {
        ThermalReading { source: ThermalSource::AcpiZone(zone), temp_c_x10 }
    }));
    readings.extend(cards::temperatures().map(|(card, temp_c_x10)| {
        ThermalReading { source: ThermalSource::GraphicsCard(card), temp_c_x10 }
    }));
    readings
}

/// Read the first registered CPU thermal source.
/// Returns temperature in 0.1 °C units, or `None` if no CPU source is available.
///
/// Uses `read_cpu_temp_standalone` which directly invokes the MSR-based
/// reader without holding THERMAL_SOURCES lock, avoiding lock re-entry.
pub fn read_cpu_temp() -> Option<i32> {
    read_cpu_temp_standalone()
}

// Standalone version to avoid borrow issues — reads the first CPU source
// without holding the lock.
pub fn read_cpu_temp_standalone() -> Option<i32> {
    // Try Intel first
    match cpu_vendor() {
        CpuVendor::Intel => read_intel_cpu().or_else(crate::drivers::comet::processor_temperature),
        CpuVendor::Amd => read_source(&ThermalSource::AmdCpu(0)),
        CpuVendor::Unknown => None,
    }
}

/// Skip unadvertised MSRs and hypervisors that may not emulate them.
fn intel_dts_features() -> Option<u32> {
    if cpu_vendor() != CpuVendor::Intel || cpuid(0, 0).0 < 6 {
        return None;
    }
    let features = cpuid(6, 0).0;
    let (signature, _, ecx, _) = cpuid(1, 0);
    intel_dts::supported(signature, ecx, features).then_some(features)
}

/// Detect the CPU vendor by examining CPUID leaf 0 vendor string.
pub fn cpu_vendor() -> CpuVendor {
    let [ebx, ecx, edx] = cpuid_vendor();
    // Intel: "GenuineIntel" = EBX="Genu" ECX="ntel" EDX="ineI"
    // AMD:   "AuthenticAMD" = EBX="Auth" ECX="cAMD" EDX="enti"
    if ebx == 0x756E6547 && edx == 0x49656E69 && ecx == 0x6C65746E {
        CpuVendor::Intel
    } else if ebx == 0x68747541 && edx == 0x69746E65 && ecx == 0x444D4163 {
        CpuVendor::Amd
    } else {
        CpuVendor::Unknown
    }
}

// ── Private Helpers ───────────────────────────────────────────────────────────

/// Read a single thermal source and return the temperature in 0.1 °C units.
fn read_source(source: &ThermalSource) -> Option<i32> {
    match source {
        ThermalSource::IntelProcessor => crate::drivers::comet::processor_temperature(),
        ThermalSource::Nvme(disk) => nvme::temperature(*disk),
        ThermalSource::AcpiZone(zone) => crate::arch::x86::acpi_pm::zones::temperatures()
            .find_map(|(number, temp)| (number == *zone).then_some(temp)),
        ThermalSource::GraphicsCard(card) => cards::temperatures()
            .find_map(|(number, temp)| (number == *card).then_some(temp)),
        ThermalSource::IntelPch => crate::drivers::comet::temperature(),
        ThermalSource::IntelCpu(_core) => read_intel_cpu(),
        ThermalSource::AmdCpu(_core) => read_amd_cpu(),
        ThermalSource::Lm75(addr) | ThermalSource::Smbus(addr) => read_lm75(*addr),
    }
}

pub(crate) fn read_package_dts() -> Option<i32> {
    intel_dts::temperature(intel_dts_features()?, true, read_msr)
}

fn read_intel_cpu() -> Option<i32> {
    intel_dts::temperature(intel_dts_features()?, false, read_msr)
}

/// A missing first sample must not permanently hide a supported sensor.
/// Check the bridge again on each read before touching the SMN selector.
fn amd_sensor() -> Option<(u32, amd_tctl::Place)> {
    if cpu_vendor() != CpuVendor::Amd {
        return None;
    }
    let signature = cpuid(1, 0).0;
    let place = amd_tctl::place(signature)?;
    let (device, function) = match place {
        amd_tctl::Place::Smn(_) => (0, 0),
        amd_tctl::Place::Northbridge(_) => (0x18, 3),
    };
    let vendor = crate::drivers::pci::pci_config_read16(0, device, function, 0);
    (vendor == 0x1022).then_some((signature, place))
}

fn read_amd_cpu() -> Option<i32> {
    use crate::drivers::pci::{pci_config_read32, pci_config_write32};
    let (signature, place) = amd_sensor()?;
    let raw = match place {
        amd_tctl::Place::Smn(address) => {
            let _guard = SMN.lock();
            pci_config_write32(0, 0, 0, amd_tctl::SMN_INDEX, address);
            pci_config_read32(0, 0, 0, amd_tctl::SMN_DATA)
        }
        amd_tctl::Place::Northbridge(at) => pci_config_read32(0, 0x18, 3, at),
    };
    amd_tctl::temperature(signature, raw)
}

/// Read an LM75/TMP75/LM77 sensor via SMBus.
///
/// Protocol: read word at register 0x00 from the I²C address.
/// The temperature is encoded in the upper 11 bits (big-endian from the device,
/// but the SMBus host returns DAT0=high byte, DAT1=low byte after byte-swap by
/// some implementations; we treat DAT0 as the MSB).
///
/// Temperature word format (11-bit, 0.125 °C LSB):
///   bit 15..5 = integer + fractional temperature
///   bit 4..0  = 0 (don't care)
///
/// We return 0.1 °C units.
fn read_lm75(addr: u8) -> Option<i32> {
    // SMBus Word Data Read returns (DAT0 | DAT1<<8), but LM75 sends MSB first.
    // We need to byte-swap so that the result is big-endian as the device intended.
    let raw = crate::drivers::smbus::read_word(addr, 0x00)?;
    // raw = [DAT1:DAT0] (little-endian word from SMBus host)
    // LM75 sends temp_msb first (high byte), temp_lsb second (low byte)
    // Some ICH controllers swap bytes; treat DAT0 as high byte, DAT1 as low byte.
    let be_word = ((raw & 0xFF) << 8) | ((raw >> 8) & 0xFF);

    // Bits [15:5] = temperature in 1/8 °C units (signed)
    // Shift right 5, treating as signed 11-bit.
    let raw_11: i32 = ((be_word as i32) >> 5) as i32;
    // Extend sign from bit 10
    let raw_signed = if raw_11 & 0x400 != 0 {
        raw_11 | !0x3FF
    } else {
        raw_11
    };

    // raw_signed is in 1/8 °C units; convert to 0.1 °C: multiply by 10 / 8 = 5/4
    // (exact for multiples of 0.125, small rounding otherwise)
    let temp_x10 = (raw_signed * 10) / 8;
    Some(temp_x10)
}

/// The DTS decoder treats all ones as an unavailable register.
#[inline]
pub(crate) fn read_msr(msr: u32) -> u64 {
    unsafe { crate::arch::x86::power::msr::read(msr) }.unwrap_or(u64::MAX)
}

pub(crate) use crate::arch::x86::cpuid::cpuid;

/// Return the three CPUID vendor registers [EBX, ECX, EDX] from leaf 0.
#[inline]
pub(crate) fn cpuid_vendor() -> [u32; 3] {
    let (_, ebx, ecx, edx) = cpuid(0, 0);
    [ebx, ecx, edx]
}
