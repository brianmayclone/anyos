use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::fs;
use liblxecore::{
    config::LxeConfig,
    installation::{settle, Installation},
    readiness,
};

use crate::android;
use crate::threads::{account, is_thread_alive};

pub(crate) struct RuntimeState {
    pub(crate) config: LxeConfig,
    active_runs: Vec<u32>,
    active_processes: Vec<TrackedProcess>,
    writer_tid: u32,
    /// Whether the writer needs the environment for itself.
    exclusive: bool,
    /// Kept as long as `exclusive`
    android: Option<android::Lock>,
    requests: u32,
    syncs: u32,
    /// Of the environment, without a change that is under way.
    installation: Installation,
    /// What the registry has. None if it still has to be told.
    stored: Option<Installation>,
}

struct TrackedProcess {
    owner_tid: u32,
    process_tid: u32,
}

impl RuntimeState {
    pub(crate) fn new() -> Self {
        let config = LxeConfig::load();
        let before = LxeConfig::installation();
        let installation = settle(before, readiness::look(&config, before));
        Self {
            config,
            active_runs: Vec::new(),
            active_processes: Vec::new(),
            writer_tid: 0,
            exclusive: false,
            android: None,
            requests: 0,
            syncs: 0,
            installation,
            stored: None,
        }
    }

    pub(crate) fn prepare(&self) {
        liblxecore::runtime::prepare_rootfs(&self.config);
        liblxecore::system_folders::close_system_folders(&self.config);
        liblxecore::homes::close_root(&self.config);
    }

    pub(crate) fn reload(&mut self) {
        self.config = LxeConfig::load();
        self.prepare();
    }

    pub(crate) fn record_request(&mut self) {
        self.requests = self.requests.wrapping_add(1);
    }

    pub(crate) fn cleanup_dead_leases(&mut self) {
        self.active_runs.retain(|tid| is_thread_alive(*tid));
        self.active_processes
            .retain(|process| is_thread_alive(process.process_tid));
        if self.writer_tid != 0 && !is_thread_alive(self.writer_tid) {
            self.writer_tid = 0;
            self.look_again();
        }
    }

    /// Called about once a second. A writer that was killed says nothing.
    pub(crate) fn tick(&mut self) {
        self.cleanup_dead_leases();
        self.publish_installation();
        android::tick(self.changing());
    }

    /// Whether somebody sets up or deletes the whole environment.
    pub(crate) fn changing(&self) -> bool {
        self.exclusive && self.writer_tid != 0
    }

    fn look_again(&mut self) {
        self.exclusive = false;
        self.android = None;
        let before = Some(self.installation);
        self.installation = settle(before, readiness::look(&self.config, before));
        self.publish_installation();
    }

    pub(crate) fn publish_installation(&mut self) {
        let state = if self.changing() { Installation::Changing } else { self.installation };
        if self.stored != Some(state) {
            self.stored = LxeConfig::store_installation(state).then_some(state);
        }
    }

    pub(crate) fn begin_run(&mut self, tid: u32) -> String {
        self.cleanup_dead_leases();
        if self.exclusive && self.writer_tid != 0 && self.writer_tid != tid {
            return format!("BUSY\twriter={}\n", self.writer_tid);
        }
        if account(tid).is_some_and(|(uid, _)| uid == 0) {
            use liblxecore::homes::administrator::{waiting, Wait, FAILED_TEXT, IN_USE_TEXT};
            match waiting() {
                Some(Wait::Moving) => return String::from("BUSY\tpreparing\n"),
                Some(Wait::Failed) => return format!("ERR\t{FAILED_TEXT}\n"),
                Some(Wait::InUse) => return format!("ERR\t{IN_USE_TEXT}\n"),
                None => {}
            }
        }
        if !contains_tid(&self.active_runs, tid) {
            liblxecore::runtime::refresh_settings(&self.config);
            self.prepare_home(tid);
            self.active_runs.push(tid);
        }
        self.ok()
    }

    /// The caller only names a thread: nobody gets more than an empty folder
    /// of their own.
    pub(crate) fn prepare_home(&self, tid: u32) {
        if let Some((uid, gid)) = account(tid) {
            liblxecore::homes::prepare(&self.config, uid, gid);
        }
    }

    pub(crate) fn end_run(&mut self, tid: u32) -> String {
        remove_tid(&mut self.active_runs, tid);
        self.sync_if_idle();
        self.ok()
    }

    /// Adding, updating or removing packages. As on any Linux, programs keep
    /// running and can be started meanwhile: files are put in place complete,
    /// and a replaced or deleted file stays readable for those who use it.
    pub(crate) fn begin_install(&mut self, tid: u32) -> String {
        self.cleanup_dead_leases();
        if self.writer_tid != 0 && self.writer_tid != tid {
            return format!("BUSY\twriter={}\n", self.writer_tid);
        }
        if self.writer_tid == 0 {
            // Tools of the packages get this folder as their home as well.
            self.prepare_home(tid);
            self.writer_tid = tid;
            self.exclusive = false;
        }
        self.ok()
    }

    /// Setting up, repairing or deleting the whole environment.
    pub(crate) fn begin_write(&mut self, tid: u32) -> String {
        self.cleanup_dead_leases();
        if self.writer_tid != 0 && self.writer_tid != tid {
            return format!("BUSY\twriter={}\n", self.writer_tid);
        }
        use liblxecore::homes::administrator::Wait;
        // Nobody replaces the environment under the change of the owner.
        if matches!(liblxecore::homes::administrator::waiting(), Some(Wait::Moving | Wait::InUse)) {
            return String::from("BUSY\tpreparing\n");
        }
        if self
            .active_runs
            .iter()
            .any(|active_tid| *active_tid != tid)
        {
            return format!("BUSY\tactive_runs={}\n", self.active_runs.len());
        }
        if self
            .active_processes
            .iter()
            .any(|process| process.owner_tid != tid)
        {
            return format!("BUSY\tactive_processes={}\n", self.active_processes.len());
        }
        if self.android.is_none() {
            let Ok(lock) = android::lock(&self.config.rootfs) else {
                return String::from("BUSY\tandroid\n");
            };
            self.android = lock;
        }
        self.writer_tid = tid;
        self.exclusive = true;
        self.publish_installation();
        self.ok()
    }

    pub(crate) fn end_write(&mut self, tid: u32) -> String {
        if self.writer_tid == tid {
            self.writer_tid = 0;
            self.sync_rootfs();
            // Programs ask as soon as the writer has ended.
            self.look_again();
            liblxecore::system_folders::close_system_folders(&self.config);
            liblxecore::homes::close_root(&self.config);
            if self.installation == Installation::Ready {
                self.prepare_home(tid);
            }
        }
        self.ok()
    }

    pub(crate) fn track_process(&mut self, owner_tid: u32, process_tid: u32) -> String {
        self.cleanup_dead_leases();
        if process_tid == 0 || process_tid == u32::MAX || !is_thread_alive(process_tid) {
            return format!("ERR\tinvalid process {}\n", process_tid);
        }
        if !self
            .active_processes
            .iter()
            .any(|process| process.process_tid == process_tid)
        {
            self.active_processes.push(TrackedProcess {
                owner_tid,
                process_tid,
            });
        }
        self.ok()
    }

    pub(crate) fn untrack_process(&mut self, process_tid: u32) -> String {
        self.active_processes
            .retain(|process| process.process_tid != process_tid);
        self.sync_if_idle();
        self.ok()
    }

    pub(crate) fn sync_rootfs(&mut self) {
        fs::sync();
        self.syncs = self.syncs.wrapping_add(1);
    }

    pub(crate) fn ok(&self) -> String {
        format!(
            "OK\troot={}\trootfs={}\tactive_runs={}\tactive_processes={}\twriter={}\trequests={}\tsyncs={}\n",
            self.config.root,
            self.config.rootfs,
            self.active_runs.len(),
            self.active_processes.len(),
            self.writer_tid,
            self.requests,
            self.syncs
        )
    }

    pub(crate) fn active_runs_len(&self) -> usize {
        self.active_runs.len()
    }

    pub(crate) fn active_processes_len(&self) -> usize {
        self.active_processes.len()
    }

    pub(crate) fn writer_tid(&self) -> u32 {
        self.writer_tid
    }

    pub(crate) fn syncs(&self) -> u32 {
        self.syncs
    }

    fn sync_if_idle(&mut self) {
        self.cleanup_dead_leases();
        if self.writer_tid == 0 && self.active_runs.is_empty() && self.active_processes.is_empty() {
            self.sync_rootfs();
        }
    }
}

fn contains_tid(values: &[u32], needle: u32) -> bool {
    values.iter().any(|value| *value == needle)
}

fn remove_tid(values: &mut Vec<u32>, needle: u32) {
    values.retain(|value| *value != needle);
}
