use alloc::string::{String, ToString};
use libsvc::ServiceLifecycle;

use crate::state::RuntimeState;

/// Each service detail update is a synchronous AMI round trip on the
/// request thread. Remember only acknowledged values so failed updates
/// are retried on the next request.
#[derive(Default)]
pub(crate) struct PublishedDetails {
    root: Option<String>,
    rootfs: Option<String>,
    runs: Option<usize>,
    processes: Option<usize>,
    writer: Option<u32>,
    syncs: Option<u32>,
}

fn update<T: Clone + PartialEq + ToString>(
    service: &mut ServiceLifecycle,
    key: &str,
    last: &mut Option<T>,
    value: &T,
) {
    if last.as_ref() != Some(value) && service.set_detail(key, &value.to_string()).is_ok() {
        *last = Some(value.clone());
    }
}

impl PublishedDetails {
    pub(crate) fn publish(
        &mut self,
        lifecycle: &mut Option<ServiceLifecycle>,
        runtime: &RuntimeState,
    ) {
        let Some(service) = lifecycle.as_mut() else {
            return;
        };
        update(service, "root", &mut self.root, &runtime.config.root);
        update(service, "rootfs", &mut self.rootfs, &runtime.config.rootfs);
        update(
            service,
            "active_runs",
            &mut self.runs,
            &runtime.active_runs_len(),
        );
        update(
            service,
            "active_processes",
            &mut self.processes,
            &runtime.active_processes_len(),
        );
        update(service, "writer", &mut self.writer, &runtime.writer_tid());
        update(service, "syncs", &mut self.syncs, &runtime.syncs());
    }
}
