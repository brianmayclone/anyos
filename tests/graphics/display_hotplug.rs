//! Exercise displayd's hotplug and preview paths with a mock registry, display and clock.
extern crate alloc;
#[allow(unused_imports)]
pub(crate) use std::println;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};
#[allow(dead_code)]
#[path = "../../system/daemons/displayd/src/active.rs"]
mod active;
#[allow(dead_code)]
#[path = "../../system/daemons/displayd/src/keys.rs"]
mod keys;
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/gpu/output.rs"]
mod output;
#[path = "../../system/daemons/displayd/src/profiles.rs"]
mod profiles;
use active::Active;
use keys::{edid_hex, output_key};
use ConfValue::{Bool, Int, String as Text};

#[derive(Debug, Clone, PartialEq, Eq)]
enum ConfValue {
    Bool(bool),
    Int(i64),
    String(String),
}
type Registry = BTreeMap<String, ConfValue>;
#[derive(Default, Clone)]
struct Change {
    fields: Vec<(String, ConfValue)>,
    projected: bool,
}
impl Change {
    fn get(&self, key: &str) -> Option<&ConfValue> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    fn apply_and_save(&self, _: Option<u64>) -> u32 {
        panic!("unexpected legacy commit")
    }
}
thread_local! {
 static DB:RefCell<Registry>=RefCell::default();
 static PORTS:RefCell<Vec<display::Info>>=RefCell::default();
 static LEGACY:Cell<bool>=Cell::new(false);
 static UNPLUG_ON_CONNECT:Cell<bool>=Cell::new(false);
 static CLOCK:Cell<u32>=Cell::new(1);
 static REJECT_NEXT_LAYOUT:Cell<bool>=Cell::new(false);
 static APPLIED:RefCell<Vec<Change>>=RefCell::default();
}
fn now_ms() -> u32 {
    CLOCK.with(Cell::get)
}
fn registry() -> Registry {
    DB.with(|r| r.borrow().clone())
}
struct Item {
    path: String,
    value: Option<ConfValue>,
}
struct Schema;
const DISPLAYD_SCHEMA: Schema = Schema;
impl Schema {
    fn full_path(&self, k: &str) -> String {
        format!("displayd/{k}")
    }
    fn read_all(&self) -> Result<Vec<Item>, ()> {
        Ok(registry()
            .into_iter()
            .map(|(path, v)| Item {
                path,
                value: Some(v),
            })
            .collect())
    }
    fn write_string(&self, k: &str, v: &str) -> Result<(), ()> {
        DB.with(|r| r.borrow_mut().insert(self.full_path(k), Text(v.into())));
        Ok(())
    }
}
enum RegistryScope {
    System,
}
struct ConfClient;
impl ConfClient {
    fn connect(name: &str) -> Result<Self, ()> {
        assert_eq!(name, "displayd");
        if UNPLUG_ON_CONNECT.replace(false) {
            PORTS.with(|v| v.borrow_mut()[0].edid_hash = 0);
        }
        Ok(Self)
    }
    fn set_all(&mut self, _: RegistryScope, updates: &[(String, ConfValue)]) -> Result<(), ()> {
        DB.with(|r| r.borrow_mut().extend(updates.iter().cloned()));
        Ok(())
    }
}
fn activate_current_setup() {
    assert!(LEGACY.get())
}
fn set_active_setup_name(_: &str) -> bool {
    false
}
fn apply_layout(c: &Change, _: Option<&Change>) -> u32 {
    assert_eq!(c.projected, !LEGACY.get());
    if REJECT_NEXT_LAYOUT.replace(false) {
        return 1;
    }
    APPLIED.with(|v| v.borrow_mut().push(c.clone()));
    0
}
mod display {
    pub type LayoutEntry = u32;
    pub fn modes(_: u32) -> Vec<(u32, u32)> {
        vec![]
    }
    pub fn set_layout(_: &[u32]) -> u32 {
        unreachable!()
    }
    #[derive(Clone)]
    pub struct Info {
        pub id: u32,
        pub edid_hash: u64,
        pub primary: bool,
        pub current_w: u32,
        pub current_h: u32,
        pub refresh_mhz: u32,
    }
    impl Info {
        pub fn is_connected(&self) -> bool {
            self.edid_hash != 0
        }
        pub fn is_primary(&self) -> bool {
            self.primary
        }
        pub fn original_edid_hash(&self) -> u64 {
            if self.is_connected() && !super::LEGACY.get() {
                super::EDID
            } else {
                0
            }
        }
    }
    pub fn list(_: usize) -> Vec<Info> {
        super::PORTS.with(|v| v.borrow().clone())
    }
}
const EDID: u64 = 17;
fn plug(keys: &mut output::SettingsKeys, a: bool) -> u64 {
    let ports = if a {
        vec![(0, EDID), (1, EDID)]
    } else {
        vec![(1, EDID)]
    };
    let ids = keys.assign(&ports);
    let b = ids[a as usize];
    PORTS.with(|v| {
        *v.borrow_mut() = vec![
            display::Info {
                current_w: 1920,
                current_h: 1080,
                refresh_mhz: 60000,
                id: 0,
                edid_hash: if a { ids[0] } else { 0 },
                primary: a,
            },
            display::Info {
                current_w: 1920,
                current_h: 1080,
                refresh_mhz: 60000,
                id: 1,
                edid_hash: b,
                primary: !a,
            },
        ]
    });
    b
}
fn scale(id: u64) -> String {
    output_key(&edid_hex(id), "scale_percent")
}
fn edit(id: u64, n: i64) -> Change {
    Change {
        fields: vec![(scale(id), Int(n))],
        ..Default::default()
    }
}
fn global(id: u64) -> Change {
    Change {
        fields: vec![
            ("config/global/primary_edid_hash".into(), Text(edid_hex(id))),
            ("config/global/mirror_mode".into(), Bool(false)),
        ],
        ..Default::default()
    }
}
fn shown(id: u64, n: i64) {
    APPLIED.with(|v| assert_eq!(v.borrow().last().unwrap().get(&scale(id)), Some(&Int(n))));
}
fn remove_a() -> (Active, output::SettingsKeys, u64) {
    let mut keys = output::SettingsKeys::new();
    let b = plug(&mut keys, true);
    let mut active = Active::default();
    active.activate(false);
    assert_eq!(active.commit(Some(EDID), edit(EDID, 200)), 0);
    assert_eq!(active.commit(Some(b), edit(b, 100)), 0);
    assert_eq!(plug(&mut keys, false), b);
    assert_eq!(active.refresh(), Some(0));
    shown(b, 100);
    (active, keys, b)
}
fn preview(active: &mut Active, b: u64) -> u32 {
    let before = registry();
    let (status, token) = active.preview(global(b), vec![(b, edit(b, 150))]);
    assert_eq!(status, 0);
    assert_ne!(token, 0);
    shown(b, 150);
    assert_eq!(registry(), before);
    token
}

#[test]
fn surviving_output_stays_live_and_repeated_probe_is_idle() {
    let (mut active, _, b) = remove_a();
    let calls = APPLIED.with(|v| v.borrow().len());
    let before = registry();
    assert_eq!(active.refresh(), None);
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls);
    assert_ne!(active.commit(Some(EDID), edit(EDID, 125)), 0);
    assert_ne!(
        active.preview(global(b), vec![(EDID, edit(EDID, 125))]).0,
        0
    );
    assert_eq!(registry(), before);
    shown(b, 100);
}

#[test]
fn cancel_and_expiration_restore_without_saving() {
    let (mut active, _, b) = remove_a();
    let before = registry();
    let token = preview(&mut active, b);
    assert_eq!(active.finish(token, false), 0);
    shown(b, 100);
    assert_eq!(registry(), before);
    let next = preview(&mut active, b);
    assert_ne!(token, next);
    CLOCK.with(|c| c.set(c.get() + 120_000));
    active.expire();
    shown(b, 100);
    assert_ne!(active.finish(next, true), 0);
    assert_eq!(registry(), before);
}

#[test]
fn cancel_status_one_can_mean_the_preview_is_still_visible() {
    use protocol::*;
    let (mut active, _, b) = remove_a();
    let before = registry();
    let token = preview(&mut active, b);
    let cancel = [CMD_CANCEL, 7, token, 0, 0];
    REJECT_NEXT_LAYOUT.set(true);
    let failed = handle_request(&cancel, &mut active);
    assert_eq!(failed, [EVT_CANCEL, 1, 0, 0, 0]);
    assert!(!REJECT_NEXT_LAYOUT.get(), "rollback was never attempted");
    shown(b, 150);
    assert_eq!(registry(), before);

    // Reapplying the confirmed layout succeeds. The consumed token
    // produces the same reply, despite the different visible scale.
    assert_eq!(
        handle_request(&[CMD_REAPPLY_LAYOUT, 7, 0, 0, 0], &mut active)[1],
        0
    );
    assert_eq!(handle_request(&cancel, &mut active), failed);
    shown(b, 100);
    assert_eq!(registry(), before);
}

#[test]
fn keeping_single_profile_survives_boot_without_overwriting_pair() {
    let (mut active, _, b) = remove_a();
    let token = preview(&mut active, b);
    assert_eq!(active.finish(token, true), 0);
    let mut keys = output::SettingsKeys::new();
    let cold = plug(&mut keys, false);
    assert_eq!(cold, EDID);
    let mut boot = Active::default();
    boot.activate(false);
    assert_eq!(boot.apply(), 0);
    shown(cold, 150);
    assert_eq!(plug(&mut keys, true), cold);
    assert_eq!(boot.refresh(), Some(0));
    shown(cold, 100);
    let a = display::list(16)[0].edid_hash;
    shown(a, 200);
}

#[test]
fn reconnect_invalidates_preview_token() {
    let (mut active, mut keys, b) = remove_a();
    let token = preview(&mut active, b);
    assert_eq!(plug(&mut keys, true), b);
    assert_eq!(active.refresh(), Some(0));
    let before = registry();
    assert_ne!(active.finish(token, true), 0);
    assert_eq!(registry(), before);
    shown(EDID, 200);
    shown(b, 100);
}

// Exercise the actual dispatch path, including a request arriving before
// the compositor's asynchronous probe. Only the transport is in memory.
extern crate self as anyos_std;
extern crate self as libconf_schema;
use std::{string::String, vec::Vec};
mod schema {
    pub(crate) use super::keys::{edid_hex, output_key};
}
#[allow(dead_code)]
#[path = "../../system/daemons/displayd/src/protocol.rs"]
mod protocol;
impl Change {
    fn read_i64(&self, k: &str) -> Option<i64> {
        if let Some(Int(v)) = self.get(k) {
            Some(*v)
        } else {
            None
        }
    }
    fn read_bool(&self, k: &str) -> Option<bool> {
        if let Some(Bool(v)) = self.get(k) {
            Some(*v)
        } else {
            None
        }
    }
    fn read_string(&self, k: &str) -> Option<String> {
        if let Some(Text(v)) = self.get(k) {
            Some(v.clone())
        } else {
            None
        }
    }
}
mod ipc {
    use std::cell::RefCell;
    thread_local! {pub static SHM:RefCell<Vec<u8>>=RefCell::default();}
    pub fn shm_create(size: u32) -> u32 {
        SHM.with(|b| *b.borrow_mut() = vec![0; size as usize]);
        1
    }
    pub fn shm_size(_: u32) -> u32 {
        SHM.with(|b| b.borrow().len() as u32)
    }
    pub fn shm_map(_: u32) -> usize {
        SHM.with(|b| b.borrow_mut().as_mut_ptr() as usize)
    }
    pub fn shm_unmap(_: u32) {}
    pub fn shm_destroy(_: u32) {}
}
#[test]
fn ipc_refreshes_before_read_and_before_confirmation() {
    use protocol::*;
    let mut keys = output::SettingsKeys::new();
    let b = plug(&mut keys, true);
    let mut active = Active::default();
    active.activate(false);
    assert_eq!(active.commit(Some(b), edit(b, 100)), 0);
    plug(&mut keys, false);
    let read = |id: u64| [CMD_GET_OUTPUT_CONFIG, 7, id as u32, (id >> 32) as u32, 0];
    assert_ne!(handle_request(&read(EDID), &mut active)[1], 0);
    assert_eq!(handle_request(&read(b), &mut active)[1], 0);
    ipc::SHM.with(|mem| assert_eq!(&mem.borrow()[28..32], &100u32.to_le_bytes()));
    let trial = [CMD_PREVIEW, 7, 1, 1, 0];
    assert_ne!(handle_request(&trial, &mut active)[1], 0); // too short
    ipc::shm_create(136);
    ipc::SHM.with(|mem| {
        let mut data = mem.borrow_mut();
        data[8..16].copy_from_slice(&b.to_le_bytes());
        data[32..40].copy_from_slice(&b.to_le_bytes());
        data[40] = 1;
        data[60] = 150;
    });
    let [event, code, token, ..] = handle_request(&trial, &mut active);
    assert_eq!((event, code), (EVT_PREVIEW, 0));
    shown(b, 150);
    plug(&mut keys, true);
    assert_ne!(
        handle_request(&[CMD_KEEP, 8, token, 0, 0], &mut active)[1],
        0
    );
    shown(b, 100);
    let calls = APPLIED.with(|v| v.borrow().len());
    assert_eq!(
        handle_request(&[CMD_PROBE_HOTPLUG, 9, 0, 0, 0], &mut active)[1],
        0
    );
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls);
}

#[test]
fn unplug_during_preview_keeps_unconfigured_survivor_mode() {
    let mut keys = output::SettingsKeys::new();
    let b = plug(&mut keys, true);
    let mut active = Active::default();
    active.activate(false);
    let width = output_key(&edid_hex(b), "mode_w");
    let mut trial = edit(b, 150);
    trial.fields.push((width.clone(), Int(1280)));
    let (rc, token) = active.preview(global(EDID), vec![(EDID, edit(EDID, 200)), (b, trial)]);
    assert_eq!(rc, 0);
    plug(&mut keys, false);
    PORTS.with(|v| v.borrow_mut()[1].current_w = 1280);
    assert_ne!(active.finish(token, true), 0);
    APPLIED.with(|v| assert_eq!(v.borrow().last().unwrap().get(&width), Some(&Int(1920))));
}

#[test]
fn conflicting_index_blocks_keep_and_legacy_edits() {
    let mut keys = output::SettingsKeys::new();
    plug(&mut keys, false);
    let hash = keys::compute_setup_hash(&[EDID]);
    let path = keys::setup_key(&hash, "edids");
    DISPLAYD_SCHEMA.write_string(&path, "other").unwrap();
    let mut active = Active::default();
    active.activate(false);
    let before = registry();
    assert_ne!(
        active
            .preview(global(EDID), vec![(EDID, edit(EDID, 150))])
            .0,
        0
    );
    assert_ne!(active.commit(Some(EDID), edit(EDID, 150)), 0);
    assert!(!active.name("desk"));
    assert_eq!(registry(), before);
}

#[test]
fn legacy_request_can_save_survivor_before_probe() {
    use protocol::*;
    let mut keys = output::SettingsKeys::new();
    let b = plug(&mut keys, true);
    let mut active = Active::default();
    active.activate(false);
    plug(&mut keys, false);
    ipc::shm_create(104);
    ipc::SHM.with(|mem| {
        let mut data = mem.borrow_mut();
        data[..8].copy_from_slice(&b.to_le_bytes());
        data[8] = 1;
        data[28] = 150;
    });
    let r = handle_request(&[CMD_SET_OUTPUT_CONFIG, 7, 1, 0, 0], &mut active);
    assert_eq!(r[1], 0);
    shown(b, 150);
}

fn change_during_confirmation(legacy: bool) {
    LEGACY.set(legacy);
    let mut keys = output::SettingsKeys::new();
    let b = plug(&mut keys, true);
    let mut active = Active::default();
    active.activate(false);
    let width = output_key(&edid_hex(b), "mode_w");
    let mut trial = edit(b, 150);
    trial.fields.push((width.clone(), Int(1280)));
    let (rc, token) = active.preview(global(EDID), vec![(EDID, edit(EDID, 200)), (b, trial)]);
    assert_eq!(rc, 0);
    PORTS.with(|v| v.borrow_mut()[1].current_w = 1280);
    UNPLUG_ON_CONNECT.set(true);
    assert_ne!(active.finish(token, true), 0);
    APPLIED.with(|v| assert_eq!(v.borrow().last().unwrap().get(&width), Some(&Int(1920))));
    assert!(registry().keys().all(|k| k.ends_with("active_setup")));
}
#[test]
fn unplug_while_connecting_to_registry() {
    change_during_confirmation(false);
}
#[test]
fn synthetic_output_restores_previous_scanout() {
    change_during_confirmation(true);
}

#[test]
fn retry_after_rejected_cancel_uses_the_pre_trial_mode() {
    use protocol::*;
    let (mut active, _, b) = remove_a();
    let before = registry();
    let width = output_key(&edid_hex(b), "mode_w");
    let mut trial = edit(b, 150);
    trial.fields.push((width.clone(), Int(1280)));
    let (status, token) = active.preview(global(b), vec![(b, trial)]);
    assert_eq!(status, 0);
    PORTS.with(|v| v.borrow_mut()[1].current_w = 1280);
    REJECT_NEXT_LAYOUT.set(true);
    assert_eq!(
        handle_request(&[CMD_CANCEL, 7, token, 0, 0], &mut active)[1],
        1
    );
    let reapply = [CMD_REAPPLY_LAYOUT, 7, 0, 0, 0];
    REJECT_NEXT_LAYOUT.set(true);
    assert_eq!(handle_request(&reapply, &mut active)[1], 1);
    assert_eq!(handle_request(&reapply, &mut active)[1], 0);
    APPLIED.with(|v| assert_eq!(v.borrow().last().unwrap().get(&width), Some(&Int(1920))));
    shown(b, 100);
    assert_eq!(registry(), before);
    // A successful retry must not pin the mode for future layout changes.
    assert_eq!(handle_request(&reapply, &mut active)[1], 0);
    APPLIED.with(|v| assert_eq!(v.borrow().last().unwrap().get(&width), None));
}

#[test]
fn rapid_replug_invalidates_preview_only_on_a_hotplug_notification() {
    use protocol::*;
    let (mut active, mut keys, b) = remove_a();
    assert_eq!(plug(&mut keys, true), b);
    assert_eq!(active.refresh(), Some(0));
    let before = registry();
    let (status, token) = active.preview(
        global(EDID),
        vec![(EDID, edit(EDID, 200)), (b, edit(b, 150))],
    );
    assert_eq!(status, 0);
    // The compositor drains both events before displayd sees either one.
    assert_eq!(plug(&mut keys, false), b);
    assert_eq!(plug(&mut keys, true), b);
    let calls = APPLIED.with(|v| v.borrow().len());
    let search = [CMD_PROBE_HOTPLUG, 7, 0, 0, 0];
    assert_eq!(handle_request(&search, &mut active)[1], 0);
    assert!(active.pending());
    shown(b, 150);
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls);

    let notice = [CMD_PROBE_HOTPLUG, u32::MAX, 0, 0, 0];
    assert_eq!(handle_request(&notice, &mut active)[1], 0);
    assert!(!active.pending());
    assert_ne!(
        handle_request(&[CMD_KEEP, 7, token, 0, 0], &mut active)[1],
        0
    );
    shown(EDID, 200);
    shown(b, 100);
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls + 1);
    // A monitor can also need its confirmed layout without an open trial.
    assert_eq!(handle_request(&notice, &mut active)[1], 0);
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls + 2);
    assert_eq!(registry(), before);
}

#[test]
fn notified_topology_change_applies_the_survivor_once() {
    use protocol::*;
    let (mut active, mut keys, b) = remove_a();
    plug(&mut keys, true);
    active.refresh();
    let calls = APPLIED.with(|v| v.borrow().len());
    plug(&mut keys, false);
    assert_eq!(
        handle_request(&[CMD_PROBE_HOTPLUG, u32::MAX, 0, 0, 0], &mut active)[1],
        0
    );
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls + 1);
    shown(b, 100);
}

#[test]
fn rejected_hotplug_rollback_consumes_token_but_reapply_can_retry() {
    use protocol::*;
    let (mut active, _, b) = remove_a();
    let before = registry();
    let token = preview(&mut active, b);
    REJECT_NEXT_LAYOUT.set(true);
    let notice = [CMD_PROBE_HOTPLUG, u32::MAX, 0, 0, 0];
    assert_eq!(handle_request(&notice, &mut active)[1], 1);
    assert!(!active.pending());
    shown(b, 150);
    assert_ne!(
        handle_request(&[CMD_KEEP, 7, token, 0, 0], &mut active)[1],
        0
    );
    assert_eq!(
        handle_request(&[CMD_REAPPLY_LAYOUT, 7, 0, 0, 0], &mut active)[1],
        0
    );
    shown(b, 100);
    assert_eq!(registry(), before);
}

#[test]
fn mode_notification_keeps_the_trial_confirmable_on_unchanged_ports() {
    use protocol::*;
    let (mut active, _, b) = remove_a();
    let before = registry();
    let token = preview(&mut active, b);
    let calls = APPLIED.with(|v| v.borrow().len());
    // PreferredModeChanged alone sends REAPPLY, not a hotplug probe.
    PORTS.with(|v| {
        let mut ports = v.borrow_mut();
        ports[1].current_w = 1280;
        ports[1].current_h = 720;
    });
    let mode = [CMD_REAPPLY_LAYOUT, u32::MAX, 0, 0, 0];
    assert_eq!(handle_request(&mode, &mut active)[1], 1);
    assert_eq!(APPLIED.with(|v| v.borrow().len()), calls);
    assert_eq!(registry(), before);
    shown(b, 150);
    assert_eq!(handle_request(&[CMD_KEEP, 7, token, 0, 0], &mut active)[1], 0);
    assert!(!active.pending());
    assert_ne!(registry(), before);
    shown(b, 150);
}
