use crate::types::*;

use anyos_std::net;
use anyos_std::sys;

pub fn fetch_net_totals() -> Option<NetTotals> {
    net::net_stats().map(|s| NetTotals {
        rx_bytes: s.rx_bytes,
        tx_bytes: s.tx_bytes,
        rx_packets: s.rx_packets,
        tx_packets: s.tx_packets,
        rx_errors: s.rx_errors,
        tx_errors: s.tx_errors,
        tcp_curr_established: s.tcp_curr_established,
        tcp_conn_errors: s.tcp_conn_errors,
    })
}

pub fn fetch_memory() -> Option<MemInfo> {
    let mut buf = [0u8; 28];
    if sys::sysinfo(0, &mut buf) != 0 {
        return None;
    }
    Some(MemInfo {
        total_frames: u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
        free_frames: u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]),
        heap_used: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
        heap_total: u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]),
        swap_total_pages: u32::from_le_bytes([buf[16], buf[17], buf[18], buf[19]]),
        swap_free_pages: u32::from_le_bytes([buf[20], buf[21], buf[22], buf[23]]),
        swap_areas: u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]),
    })
}

pub fn fetch_cpu(state: &mut CpuState) -> sys::CpuFrequencyInfo {
    let mut buf = [0u8; 16 + 8 * MAX_CPUS];
    sys::sysinfo(3, &mut buf);

    let total = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let idle = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let ncpu = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
    state.num_cpus = ncpu.max(1).min(MAX_CPUS as u32);
    state.total_sched_ticks = total;

    let dt = total.wrapping_sub(state.prev_total);
    let di = idle.wrapping_sub(state.prev_idle);
    state.overall_pct = if dt > 0 {
        crate::format::percent(dt.saturating_sub(di), dt)
    } else {
        0
    };
    state.prev_total = total;
    state.prev_idle = idle;

    for i in 0..(state.num_cpus as usize).min(MAX_CPUS) {
        let off = 16 + i * 8;
        if off + 8 > buf.len() {
            break;
        }
        let ct = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
        let ci = u32::from_le_bytes([buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]]);
        let dct = ct.wrapping_sub(state.prev_core_total[i]);
        let dci = ci.wrapping_sub(state.prev_core_idle[i]);
        state.core_pct[i] = if dct > 0 {
            crate::format::percent(dct.saturating_sub(dci), dct)
        } else {
            0
        };
        state.prev_core_total[i] = ct;
        state.prev_core_idle[i] = ci;
    }

    let freq = sys::cpu_frequency_info().unwrap_or_default();
    state.avg_freq_mhz = freq.average_mhz;
    state.max_freq_mhz = freq.max_mhz;
    state.core_freq_mhz = freq.per_core_mhz;
    freq
}

pub fn fetch_hwinfo(freq: &sys::CpuFrequencyInfo) -> HwInfo {
    let mut buf = [0u8; 116];
    sys::sysinfo(4, &mut buf);
    let mut brand = [0u8; 48];
    let mut vendor = [0u8; 16];
    brand.copy_from_slice(&buf[0..48]);
    vendor.copy_from_slice(&buf[48..64]);
    let buf_profile = u32::from_le_bytes([buf[108], buf[109], buf[110], buf[111]]);
    let buf_driver = u32::from_le_bytes([buf[112], buf[113], buf[114], buf[115]]);
    HwInfo {
        brand,
        vendor,
        tsc_mhz: u32::from_le_bytes([buf[64], buf[65], buf[66], buf[67]]),
        cpu_count: u32::from_le_bytes([buf[68], buf[69], buf[70], buf[71]]),
        boot_mode: u32::from_le_bytes([buf[72], buf[73], buf[74], buf[75]]),
        total_mem_mib: u32::from_le_bytes([buf[76], buf[77], buf[78], buf[79]]),
        free_mem_mib: u32::from_le_bytes([buf[80], buf[81], buf[82], buf[83]]),
        fb_width: u32::from_le_bytes([buf[84], buf[85], buf[86], buf[87]]),
        fb_height: u32::from_le_bytes([buf[88], buf[89], buf[90], buf[91]]),
        fb_bpp: u32::from_le_bytes([buf[92], buf[93], buf[94], buf[95]]),
        cpu_freq_mhz: freq
            .average_mhz
            .max(u32::from_le_bytes([buf[96], buf[97], buf[98], buf[99]])),
        total_cpu_freq_mhz: freq.total_mhz,
        max_freq_mhz: freq
            .max_mhz
            .max(u32::from_le_bytes([buf[100], buf[101], buf[102], buf[103]])),
        power_features: freq.features
            | u32::from_le_bytes([buf[104], buf[105], buf[106], buf[107]]),
        power_profile: if freq.num_cpus > 0 {
            freq.profile
        } else {
            buf_profile
        },
        power_driver: if freq.driver > 0 {
            freq.driver
        } else {
            buf_driver
        },
        core_freq_mhz: freq.per_core_mhz,
    }
}
