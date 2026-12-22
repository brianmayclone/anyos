//! Run synchronous DLL portions of the MSI transaction.
//! The program counter determines which rollback rows are armed. All code
//! stays in the installing PE caller with the caller's existing permissions.
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Phase {
    BeforeFolders,
    BeforeFiles,
    BeforeRegistry,
    Late,
}

#[derive(Debug, PartialEq)]
pub(super) struct Action {
    pub phase: Phase,
    pub name: String,
    pub kind: usize,
    pub data: String,
}
impl Action {
    pub fn new(name: &str, kind: usize, data: &str) -> Option<Self> {
        if !supported(kind)
            || !super::sequence::identifier(name)
            || name.len() > 128
            || data.contains('\0')
            || data.encode_utf16().count() > 32767
        {
            return None;
        }
        Some(Self {
            phase: Phase::Late,
            name: name.into(),
            kind,
            data: data.into(),
        })
    }
}

pub(super) fn supported(kind: usize) -> bool {
    // DLL + in-script, optionally Continue, NoImpersonate, Rollback or Commit.
    // NoImpersonate never grants a different identity on anyOS.
    // HideTarget forbids logging action data. The worker reports counts only.
    matches!(kind & !(64 | 2048 | 8192), 1025 | 1281 | 1537)
}

pub(super) fn execute_phase(
    actions: &[Action],
    phase: Phase,
    call: impl FnMut(&Action) -> Result<u32, u32>,
) -> Result<(), u32> {
    let first = actions.partition_point(|a| a.phase < phase);
    let last = actions.partition_point(|a| a.phase <= phase);
    execute(&actions[first..last], call)
}

fn execute(
    actions: &[Action],
    mut call: impl FnMut(&Action) -> Result<u32, u32>,
) -> Result<(), u32> {
    let mut undo = Vec::new();
    let mut commit = Vec::new();
    let mut run = |action: &Action| {
        let result = call(action)?;
        if result == 0 || action.kind & 64 != 0 {
            Ok(())
        } else {
            Err(match result {
                1602 | 1604 | 1633 => result,
                _ => 1603,
            })
        }
    };
    let result = (|| {
        for action in actions {
            match action.kind & 768 {
                256 => undo.push(action),
                512 => commit.push(action),
                _ => run(action)?,
            }
        }
        for action in commit {
            run(action)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for action in undo.into_iter().rev() {
            let _ = run(action);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commits_last_and_unwinds_only_reached_actions() {
        let make = |name, kind| Action::new(name, kind, "data").unwrap();
        let script = [
            make("A", 3329),
            make("B", 3649),
            make("C", 1281),
            make("D", 3073),
            make("E", 3329),
        ];
        let mut order = String::new();
        assert_eq!(
            execute(&script, |a| {
                order.push_str(&a.name);
                Ok(if a.name == "D" { 1602 } else { 0 })
            }),
            Err(1602)
        );
        assert_eq!(order, "DCA");
        assert_eq!(execute(&script, |_| Ok(1604)), Err(1604));
        order.clear();
        assert_eq!(
            execute(&script, |a| {
                order.push_str(&a.name);
                Ok(if a.name == "B" { 1603 } else { 0 })
            }),
            Ok(())
        );
        assert_eq!(order, "DB");
        assert_eq!(execute(&script, |_| Err(1601)), Err(1601));
        assert!(supported(11265) && supported(11521));
        for kind in [1, 51, 1026, 1153, 1793, 8192] {
            assert!(!supported(kind));
        }
    }
}
