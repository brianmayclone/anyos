pub const MAX_CPUS: usize = anyos_std::sys::MAX_CPU_FREQ_CORES;
// SYS_SYSINFO(1) currently exports at most 256 records per snapshot.
pub const THREAD_ENTRY_SIZE: usize = 80;
pub const ICON_SIZE: u32 = 16;
pub const GRAPH_SAMPLES: usize = 120;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResourceView {
    Overview,
    Processes,
    Cpu,
    Memory,
    Disk,
    Network,
    System,
    Graphics,
    Sensors,
}

impl ResourceView {
    pub const COUNT: usize = 9;

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Processes,
            2 => Self::Cpu,
            3 => Self::Memory,
            4 => Self::Disk,
            5 => Self::Network,
            6 => Self::System,
            7 => Self::Graphics,
            8 => Self::Sensors,
            _ => Self::Overview,
        }
    }

    pub fn title(self) -> &'static str {
        anyos_std::i18n::t(match self {
            Self::Overview => "Overview",
            Self::Processes => "Processes",
            Self::Cpu => "Processor",
            Self::Memory => "Memory",
            Self::Disk => "Storage",
            Self::Network => "Network",
            Self::System => "System",
            Self::Graphics => "Graphics",
            Self::Sensors => "Sensors",
        })
    }
}

#[derive(Default, Clone, Copy)]
pub struct Counters {
    pub ticks: u32,
    pub read: u64,
    pub write: u64,
    pub rx: u64,
    pub tx: u64,
}

#[derive(Default, Clone, Copy)]
pub struct Usage {
    pub cpu: u32, // tenths of one percent of total CPU capacity
    pub pages: u32,
    pub read: u64,
    pub write: u64,
    pub rx: u64,
    pub tx: u64,
    pub state: u8,
}

#[derive(Default)]
pub struct TaskEntry {
    pub tid: u32,
    pub name: [u8; 24],
    pub priority: u8,
    pub arch: u8,
    pub uid: u16,
    pub parent_tid: u32,
    pub is_child_thread: bool,
    pub usage: Usage,
}

impl TaskEntry {
    pub fn name(&self) -> &str {
        let n = self
            .name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.name.len());
        core::str::from_utf8(&self.name[..n]).unwrap_or("?")
    }
}

#[derive(Clone, Copy)]
pub struct DisplayRow {
    pub task_idx: usize,
    pub count: usize,
    pub child: bool,
    pub usage: Usage,
}

pub type PrevTicks = alloc::collections::BTreeMap<u32, Counters>;

#[derive(Default)]
pub struct MemInfo {
    pub total_frames: u32,
    pub free_frames: u32,
    pub heap_used: u32,
    pub heap_total: u32,
    pub swap_total_pages: u32,
    pub swap_free_pages: u32,
    pub swap_areas: u32,
}

pub struct HwInfo {
    pub brand: [u8; 48],
    pub vendor: [u8; 16],
    pub tsc_mhz: u32,
    pub cpu_count: u32,
    pub boot_mode: u32,
    pub total_mem_mib: u32,
    pub free_mem_mib: u32,
    pub fb_width: u32,
    pub fb_height: u32,
    pub fb_bpp: u32,
    pub cpu_freq_mhz: u32,
    pub total_cpu_freq_mhz: u32,
    pub max_freq_mhz: u32,
    pub power_features: u32,
    pub power_driver: u32,
    pub power_profile: u32,
    pub core_freq_mhz: [u32; MAX_CPUS],
}

#[derive(Clone, Copy)]
pub struct NetTotals {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_errors: u64,
    pub tx_errors: u64,
    pub tcp_curr_established: u32,
    pub tcp_conn_errors: u32,
}

pub struct CpuState {
    pub num_cpus: u32,
    pub total_sched_ticks: u32,
    pub overall_pct: u32,
    pub avg_freq_mhz: u32,

    pub max_freq_mhz: u32,
    pub core_pct: [u32; MAX_CPUS],
    pub core_freq_mhz: [u32; MAX_CPUS],
    pub prev_total: u32,
    pub prev_idle: u32,
    pub prev_core_total: [u32; MAX_CPUS],
    pub prev_core_idle: [u32; MAX_CPUS],
}

impl CpuState {
    pub fn new() -> Self {
        CpuState {
            num_cpus: 1,
            total_sched_ticks: 0,
            overall_pct: 0,
            avg_freq_mhz: 0,

            max_freq_mhz: 0,
            core_pct: [0; MAX_CPUS],
            core_freq_mhz: [0; MAX_CPUS],
            prev_total: 0,
            prev_idle: 0,
            prev_core_total: [0; MAX_CPUS],
            prev_core_idle: [0; MAX_CPUS],
        }
    }
}

pub struct CpuHistory {
    pub samples: [[u8; GRAPH_SAMPLES]; MAX_CPUS],
    pub pos: usize,
    pub count: usize,
}

impl CpuHistory {
    pub fn new() -> Self {
        CpuHistory {
            samples: [[0; GRAPH_SAMPLES]; MAX_CPUS],
            pos: 0,
            count: 0,
        }
    }

    pub fn push(&mut self, cpu: &CpuState) {
        for i in 0..(cpu.num_cpus as usize).min(MAX_CPUS) {
            self.samples[i][self.pos] = cpu.core_pct[i].min(100) as u8;
        }
        self.pos = (self.pos + 1) % GRAPH_SAMPLES;
        if self.count < GRAPH_SAMPLES {
            self.count += 1;
        }
    }

    pub fn get(&self, core: usize, age: usize) -> u8 {
        if age >= self.count {
            return 0;
        }
        let idx = (self.pos + GRAPH_SAMPLES - 1 - age) % GRAPH_SAMPLES;
        self.samples[core][idx]
    }
}

pub struct MetricHistory {
    pub samples: [u64; GRAPH_SAMPLES],
    pub pos: usize,
    pub count: usize,
}

impl MetricHistory {
    pub fn new() -> Self {
        Self {
            samples: [0; GRAPH_SAMPLES],
            pos: 0,
            count: 0,
        }
    }

    pub fn push(&mut self, value: u64) {
        self.samples[self.pos] = value;
        self.pos = (self.pos + 1) % GRAPH_SAMPLES;
        if self.count < GRAPH_SAMPLES {
            self.count += 1;
        }
    }

    pub fn get(&self, age: usize) -> u64 {
        if age >= self.count {
            return 0;
        }
        let idx = (self.pos + GRAPH_SAMPLES - 1 - age) % GRAPH_SAMPLES;
        self.samples[idx]
    }

    pub fn max(&self) -> u64 {
        let mut m = 0;
        for i in 0..self.count {
            let v = self.get(i);
            if v > m {
                m = v;
            }
        }
        m
    }
}

pub struct ActivityHistory {
    pub cpu: MetricHistory,
    pub cpu_freq: MetricHistory,
    pub memory: MetricHistory,
    pub heap: MetricHistory,
    pub swap: MetricHistory,
    pub disk_read: MetricHistory,
    pub disk_write: MetricHistory,
    pub net_rx: MetricHistory,
    pub net_tx: MetricHistory,
    pub process_count: MetricHistory,
}

impl ActivityHistory {
    pub fn new() -> Self {
        Self {
            cpu: MetricHistory::new(),
            cpu_freq: MetricHistory::new(),
            memory: MetricHistory::new(),
            heap: MetricHistory::new(),
            swap: MetricHistory::new(),
            disk_read: MetricHistory::new(),
            disk_write: MetricHistory::new(),
            net_rx: MetricHistory::new(),
            net_tx: MetricHistory::new(),
            process_count: MetricHistory::new(),
        }
    }
}
