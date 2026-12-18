//! Hierarchical task admission, shared by every user ABI. Admission and
//! publication happen under the same scheduler lock. Count live tasks
//! directly so a zombie, detached worker or failed spawn never leaks a slot.
use super::{get_cpu_id, Scheduler, SCHEDULER};
use crate::task::thread::{Thread, ThreadState};
use alloc::sync::Arc;
use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct TaskGroup {
    parent: Option<Arc<TaskGroup>>,
    max: AtomicU32,
    denied: AtomicU32,
}

impl TaskGroup {
    pub(crate) fn new(parent: Option<Arc<Self>>, max: u32) -> Arc<Self> {
        Arc::new(Self {
            parent,
            max: AtomicU32::new(max),
            denied: AtomicU32::new(0),
        })
    }

    pub(crate) fn limit(&self) -> u32 {
        self.max.load(Ordering::Acquire)
    }
    pub(crate) fn denied(&self) -> u32 {
        self.denied.load(Ordering::Relaxed)
    }

    fn ancestors(&self) -> impl Iterator<Item = &Self> {
        core::iter::successors(Some(self), |group| group.parent.as_deref())
    }

    fn includes(&self, member: Option<&TaskGroup>) -> bool {
        member.is_some_and(|group| group.ancestors().any(|g| core::ptr::eq(g, self)))
    }
}

fn native(t: &Thread) -> Option<&TaskGroup> {
    t.task_group.as_deref()
}

fn linux(t: &Thread) -> Option<&TaskGroup> {
    Some(&t.linux_identity.devices.as_ref()?.pids.group.tasks)
}

pub(crate) fn pids_current(group: &TaskGroup) -> u32 {
    SCHEDULER.lock().as_ref().map_or(0, |s| s.group_count(group, linux))
}

pub(crate) fn set_cpu_limit(
    target: &crate::task::device_groups::Member, quota: bool, value: i64,
) -> bool {
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else { return false };
    let Some(i) = s.current_idx(get_cpu_id()) else { return false };
    let t = &s.threads[i];
    let id = &t.linux_identity;
    let Some(groups) = &id.devices else { return false };
    if id.scope.is_some() || !id.may_admin_mounts(t.uid as u32)
        || !groups.devices.group.root() || !groups.cpu.group.root()
        || !groups.cpu.same_tree(target) || target.group.root()
    {
        return false;
    }
    target.group.set_bandwidth(quota, value);
    true
}

pub(crate) fn set_pids_max(group: &TaskGroup, limit: u32) -> bool {
    // Serialize the new limit with admission and publication of children.
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else { return false };
    let Some(i) = s.current_idx(get_cpu_id()) else { return false };
    let t = &s.threads[i];
    let id = &t.linux_identity;
    let Some(m) = &id.devices else { return false };
    if id.scope.is_some() || !id.may_admin_mounts(t.uid as u32)
        || !m.devices.group.root() || !m.pids.group.root()
        || !m.pids.group.tasks.includes(Some(group))
    {
        return false;
    }
    group.max.store(limit, Ordering::Release);
    true
}

impl Scheduler {
    fn group_count(&self, group: &TaskGroup, membership: fn(&Thread) -> Option<&TaskGroup>) -> u32 {
        self.threads
            .iter()
            .filter(|t| t.state != ThreadState::Terminated && group.includes(membership(t)))
            .count() as u32
    }

    fn permits_child(
        &self,
        t: &Thread,
        membership: fn(&Thread) -> Option<&TaskGroup>,
        record: bool,
    ) -> bool {
        let Some(group) = membership(t) else {
            return true;
        };
        for ancestor in group.ancestors() {
            let max = ancestor.limit();
            if max != u32::MAX && self.group_count(ancestor, membership) >= max {
                if record {
                    ancestor.denied.fetch_add(1, Ordering::Relaxed);
                }
                return false;
            }
        }
        true
    }

    pub(super) fn admit_task(&self, t: &Thread, record: bool) -> bool {
        self.permits_child(t, native, record) && self.permits_child(t, linux, record)
    }
}

/// A caller can only enter a tighter child group. Existing descendants
/// stay charged to their inherited parent, including across setsid/detach.
pub(crate) fn native_task_limit(op: u32, value: u32) -> u32 {
    let parent = {
        let guard = SCHEDULER.lock();
        let Some(s) = guard.as_ref() else {
            return u32::MAX;
        };
        let Some(i) = s.current_idx(get_cpu_id()) else {
            return u32::MAX;
        };
        let t = &s.threads[i];
        match op {
            0 => return native(t).map_or(u32::MAX, TaskGroup::limit),
            1 => return native(t).map_or(0, |g| s.group_count(g, native)),
            2 => return native(t).map_or(0, TaskGroup::denied),
            3 if value > 0 && value < u32::MAX => (),
            _ => return u32::MAX,
        }
        if native(t).is_some_and(|g| value >= g.limit() || g.ancestors().count() >= 32) {
            return u32::MAX;
        }
        t.task_group.clone()
    };
    let next = TaskGroup::new(parent, value);
    let mut guard = SCHEDULER.lock();
    let Some(s) = guard.as_mut() else {
        return u32::MAX;
    };
    let Some(i) = s.current_idx(get_cpu_id()) else {
        return u32::MAX;
    };
    let t = &mut s.threads[i];
    if !core::ptr::eq(
        native(t).map_or(core::ptr::null(), core::ptr::from_ref),
        next.parent
            .as_deref()
            .map_or(core::ptr::null(), core::ptr::from_ref),
    ) {
        return u32::MAX;
    }
    t.task_group = Some(next);
    0
}

pub(crate) fn task_limit_reached() -> bool {
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else {
        return false;
    };
    s.current_idx(get_cpu_id())
        .is_some_and(|i| !s.admit_task(&s.threads[i], false))
}
