//! Kernel device-access groups. Each launch owns a hierarchy inherited
//! across fork and exec. Holding a group also pins all of its ancestors.
use crate::{fs::vfs::tmpfs, sync::spinlock::Spinlock};
use alloc::{string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Selector {
    pub block: bool,
    pub major: Option<u32>,
    pub minor: Option<u32>,
}

impl Selector {
    fn covers(self, other: Self) -> bool {
        self.block == other.block
            && (self.major.is_none() || self.major == other.major)
            && (self.minor.is_none() || self.minor == other.minor)
    }

    fn overlaps(self, other: Self) -> bool {
        self.block == other.block
            && (self.major.is_none() || other.major.is_none() || self.major == other.major)
            && (self.minor.is_none() || other.minor.is_none() || self.minor == other.minor)
    }
}

#[derive(Clone)]
pub(crate) struct Policy {
    pub default_allow: bool,
    pub exceptions: Vec<(Selector, u8)>,
}

impl Policy {
    fn permits(&self, device: Selector, mask: u8) -> bool {
        let mut matched = 0;
        for &(rule, bits) in &self.exceptions {
            if if self.default_allow {
                rule.overlaps(device)
            } else {
                rule.covers(device)
            } {
                matched |= bits;
            }
        }
        if self.default_allow {
            matched & mask == 0
        } else {
            matched & mask == mask
        }
    }

    /// Reject requests requiring a wildcard to be split into ranges.
    /// Never widen a grant beyond the requested devices.
    fn apply(&mut self, allow: bool, rule: Option<Selector>, bits: u8) -> Result<(), Error> {
        let Some(rule) = rule else {
            self.default_allow = allow;
            self.exceptions.clear();
            return Ok(());
        };
        if self.default_allow != allow {
            if let Some((_, old)) = self.exceptions.iter_mut().find(|(r, _)| *r == rule) {
                *old |= bits;
            } else {
                if self.exceptions.len() >= 256 {
                    return Err(Error::Full);
                }
                self.exceptions.push((rule, bits));
            }
        } else {
            if self
                .exceptions
                .iter()
                .any(|&(r, b)| b & bits != 0 && r.overlaps(rule) && !rule.covers(r))
            {
                return Err(Error::Unsupported);
            }
            for (r, old) in &mut self.exceptions {
                if rule.covers(*r) {
                    *old &= !bits;
                }
            }
            self.exceptions.retain(|&(_, old)| old != 0);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Error {
    Missing,
    Exists,
    Busy,
    Denied,
    Full,
    Unsupported,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Controller {
    Devices,
    Systemd,
    Pids,
    Cpuacct,
    Cpu,
}

/// Shared by every CPU scheduling this group. Time and consumption use
/// ticks multiplied by one million, so quotas shorter than a timer tick
/// accumulate debt rather than being rounded up on every period.
struct Bandwidth {
    quota_us: i64,
    period_us: u32,
    start: u64,
    spent: u64,
    periods: u64,
    throttles: u64,
    throttled_at: Option<u64>,
    throttled: u64,
}

impl Bandwidth {
    fn new() -> Self {
        Self {
            quota_us: -1, period_us: 100_000, start: 0, spent: 0,
            periods: 0, throttles: 0, throttled_at: None, throttled: 0,
        }
    }

    fn elapsed(&self, now: u64) -> u64 {
        self.throttled_at.map_or(0, |since| now.saturating_sub(since))
    }

    fn advance(&mut self, now: u64, ticks: u32) -> bool {
        if self.quota_us < 0 { return false; }
        let hz = crate::arch::hal::timer_frequency_hz();
        let quota = self.quota_us as u64 * hz;
        let period = self.period_us as u64 * hz;
        let count = now.saturating_sub(self.start) / period;
        if count != 0 {
            self.periods += count;
            if self.throttled_at.is_some() {
                let blocked = count.min(self.spent / quota);
                self.throttled += self.elapsed(self.start + blocked * period);
                self.throttles += blocked.saturating_sub(1);
                self.throttled_at = None;
            }
            self.start += count * period;
            self.spent = self.spent.saturating_sub(count.saturating_mul(quota));
        }
        self.spent = self.spent.saturating_add(ticks as u64 * 1_000_000);
        if self.spent >= quota && self.throttled_at.is_none() {
            self.throttled_at = Some(now);
            self.throttles += 1;
        }
        self.throttled_at.is_some()
    }
}

fn cpu_clock() -> u64 {
    crate::arch::hal::timer_current_ticks64().saturating_mul(1_000_000)
}

pub(crate) struct Group {
    limited: AtomicBool,
    bandwidth: Spinlock<Bandwidth>,
    pub tasks: Arc<super::scheduler::resources::TaskGroup>,
    pub id: u32,
    pub path: String,
    parent: Option<Arc<Group>>,
    policy: Spinlock<Policy>,
    user_ticks: AtomicU64,
    system_ticks: AtomicU64,
}

impl Group {
    /// Quota changes are serialized by the scheduler with task migration
    /// and charging. Keep the CPU controller separate from cpuacct.
    pub(super) fn set_bandwidth(&self, quota: bool, value: i64) {
        let now = cpu_clock();
        let mut b = self.bandwidth.lock();
        b.advance(now, 0);
        let elapsed = b.elapsed(now);
        b.throttled += elapsed;
        b.throttled_at = None;
        if quota { b.quota_us = value; } else { b.period_us = value as u32; }
        b.start = now;
        b.spent = 0;
        self.limited.store(b.quota_us >= 0, Ordering::Release);
    }

    pub fn cpu_limits(&self) -> (i64, u32, u64, u64, u64) {
        let now = cpu_clock();
        let mut b = self.bandwidth.lock();
        b.advance(now, 0);
        let blocked = b.throttled.saturating_add(b.elapsed(now));
        let ns = blocked as u128 * 1000 / crate::arch::hal::timer_frequency_hz() as u128;
        (b.quota_us, b.period_us, b.periods, b.throttles, ns as u64)
    }

    /// Check all ancestors even if one is throttled. Shared budgets
    /// must charge every overlapping execution sample on other CPUs.
    pub fn throttled(&self, ticks: u32) -> bool {
        let mut blocked = false;
        let mut group = self;
        while let Some(parent) = group.parent.as_deref() {
            if group.limited.load(Ordering::Acquire) {
                blocked |= group.bandwidth.lock().advance(cpu_clock(), ticks);
            }
            group = parent;
        }
        blocked
    }

    /// Called only by the scheduler. No allocation or hierarchy lock
    /// on the timer path. Membership pins the bounded ancestor chain.
    pub fn account(&self, user: bool, ticks: u32) {
        let mut next = Some(self);
        while let Some(group) = next {
            let count = if user { &group.user_ticks } else { &group.system_ticks };
            count.fetch_add(ticks as u64, Ordering::Relaxed);
            next = group.parent.as_deref();
        }
    }

    pub fn cpu_ticks(&self) -> (u64, u64) {
        (self.user_ticks.load(Ordering::Relaxed), self.system_ticks.load(Ordering::Relaxed))
    }

    pub fn root(&self) -> bool {
        self.parent.is_none()
    }

    pub fn policy(&self) -> Policy {
        self.policy.lock().clone()
    }

    pub fn permits(&self, device: Selector, mask: u8) -> bool {
        let mut next = Some(self);
        while let Some(group) = next {
            if !group.policy.lock().permits(device, mask) {
                return false;
            }
            next = group.parent.as_deref();
        }
        true
    }
}

struct Hierarchy {
    groups: Spinlock<Vec<Arc<Group>>>,
    mount: Spinlock<Option<Arc<tmpfs::Volume>>>,
}

#[derive(Clone)]
pub(crate) struct Member {
    pub group: Arc<Group>,
    tree: Arc<Hierarchy>,
}

impl core::fmt::Debug for Member {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Devices").field(&self.group.id).finish()
    }
}

fn next_id() -> Option<u32> {
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .ok()
}

impl Member {
    pub fn new() -> Option<Self> {
        let group = Arc::new(Group {
            limited: AtomicBool::new(false),
            bandwidth: Spinlock::new(Bandwidth::new()),
            user_ticks: AtomicU64::new(0),
            system_ticks: AtomicU64::new(0),
            id: next_id()?,
            path: String::from("/"),
            tasks: super::scheduler::resources::TaskGroup::new(None, u32::MAX),
            parent: None,
            policy: Spinlock::new(Policy {
                default_allow: true,
                exceptions: Vec::new(),
            }),
        });
        let tree = Arc::new(Hierarchy {
            groups: Spinlock::new(alloc::vec![group.clone()]),
            mount: Spinlock::new(None),
        });
        Some(Self { group, tree })
    }

    pub fn count(&self) -> usize {
        self.tree.groups.lock().len()
    }

    pub fn same_tree(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tree, &other.tree)
    }

    pub fn mount(&self) -> Option<Arc<tmpfs::Volume>> {
        if let Some(mount) = self.tree.mount.lock().clone() {
            return Some(mount);
        }
        let mount = tmpfs::Volume::cgroup_root().ok()?;
        Some(self.tree.mount.lock().get_or_insert(mount).clone())
    }

    pub fn find(&self, path: &str) -> Option<Arc<Group>> {
        self.tree
            .groups
            .lock()
            .iter()
            .find(|g| g.path == path)
            .cloned()
    }

    pub fn by_id(&self, id: u32) -> Option<Arc<Group>> {
        self.tree.groups.lock().iter().find(|g| g.id == id).cloned()
    }

    pub fn children(&self, id: u32) -> Vec<Arc<Group>> {
        self.tree
            .groups
            .lock()
            .iter()
            .filter(|g| g.parent.as_ref().is_some_and(|p| p.id == id))
            .cloned()
            .collect()
    }

    pub fn create(&self, path: &str) -> Result<(), Error> {
        let mut groups = self.tree.groups.lock();
        if groups.iter().any(|g| g.path == path) {
            return Err(Error::Exists);
        }
        if groups.len() >= 256 || path.len() > 1024 || path.matches('/').count() > 32 {
            return Err(Error::Full);
        }
        let parent = &path[..path.rfind('/').ok_or(Error::Missing)?.max(1)];
        let parent = groups
            .iter()
            .find(|g| g.path == parent)
            .ok_or(Error::Missing)?
            .clone();
        groups.push(Arc::new(Group {
            limited: AtomicBool::new(false),
            bandwidth: Spinlock::new(Bandwidth::new()),
            user_ticks: AtomicU64::new(0),
            system_ticks: AtomicU64::new(0),
            id: next_id().ok_or(Error::Full)?,
            path: String::from(path),
            tasks: super::scheduler::resources::TaskGroup::new(Some(parent.tasks.clone()), u32::MAX),
            policy: Spinlock::new(parent.policy()),
            parent: Some(parent),
        }));
        Ok(())
    }

    pub fn remove(&self, path: &str) -> Result<(), Error> {
        let mut groups = self.tree.groups.lock();
        let pos = groups
            .iter()
            .position(|g| g.path == path)
            .ok_or(Error::Missing)?;
        if groups[pos].root() || Arc::strong_count(&groups[pos]) != 1 {
            return Err(Error::Busy);
        }
        groups.swap_remove(pos);
        Ok(())
    }

    pub fn configure(
        &self,
        id: u32,
        allow: bool,
        selector: Option<Selector>,
        bits: u8,
    ) -> Result<(), Error> {
        let groups = self.tree.groups.lock();
        let group = groups.iter().find(|g| g.id == id).ok_or(Error::Missing)?;
        if let Some(parent) = &group.parent {
            if allow
                && !match selector {
                    Some(rule) => parent.permits(rule, bits),
                    None => [false, true].iter().all(|block| {
                        parent.permits(
                            Selector {
                                block: *block,
                                major: None,
                                minor: None,
                            },
                            7,
                        )
                    }),
                }
            {
                return Err(Error::Denied);
            }
        }
        let result = group.policy.lock().apply(allow, selector, bits);
        result
    }
}

/// Independent cgroup v1 hierarchies per LXE launch. The named
/// hierarchy tracks processes only and never authorizes device operations.
#[derive(Clone, Debug)]
pub(crate) struct Membership {
    pub devices: Member,
    pub service: Member,
    pub pids: Member,
    pub cpuacct: Member,
    pub cpu: Member,
}

impl Membership {
    pub fn new() -> Option<Self> {
        Some(Self {
            devices: Member::new()?,
            service: Member::new()?,
            pids: Member::new()?,
            cpuacct: Member::new()?,
            cpu: Member::new()?,
        })
    }

    pub fn member(&self, controller: Controller) -> &Member {
        match controller {
            Controller::Devices => &self.devices,
            Controller::Systemd => &self.service,
            Controller::Pids => &self.pids,
            Controller::Cpuacct => &self.cpuacct,
            Controller::Cpu => &self.cpu,
        }
    }

    pub fn owns(&self, member: &Member) -> bool {
        self.devices.same_tree(member) || self.service.same_tree(member) ||
            self.cpuacct.same_tree(member) || self.pids.same_tree(member) || self.cpu.same_tree(member)
    }

    pub fn same_tree(&self, other: &Self) -> bool {
        self.cpu.same_tree(&other.cpu) && self.cpuacct.same_tree(&other.cpuacct) && self.pids.same_tree(&other.pids) && self.devices.same_tree(&other.devices) && self.service.same_tree(&other.service)
    }
}
