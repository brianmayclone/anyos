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

/// A deferred action that an immediate one has asked for. It takes the place of
/// that action in the script.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Scheduled {
    pub caller: String,
    pub name: String,
    pub kind: usize,
    pub data: String,
}

impl Scheduled {
    /// Property changes of a session mark such an action with this prefix.
    pub const MARK: &'static str = "\u{1}Script\u{1}";

    pub fn parse(caller: &str, text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, '\u{1f}');
        let (name, kind, data) = (parts.next()?, parts.next()?.parse().ok()?, parts.next()?);
        Action::new(name, kind, data)?;
        Some(Self { caller: caller.into(), name: name.into(), kind, data: data.into() })
    }
}

pub(super) fn supported(kind: usize) -> bool {
    // DLL or program + in-script, optionally Continue, NoImpersonate, Rollback or Commit.
    // NoImpersonate never grants a different identity on anyOS.
    // HideTarget forbids logging action data. The worker reports counts only.
    matches!(kind & !(64 | 2048 | 8192), 1025 | 1281 | 1537) || program(kind)
}

/// Type 34 runs a command line in a directory of the package. The installer
/// waits for it and takes its exit code.
pub(super) fn program(kind: usize) -> bool {
    matches!(kind & !(64 | 2048 | 8192), 1058 | 1314 | 1570) || detached(kind)
}

/// Such a program with Async and Continue goes on while the installer ends.
pub(super) fn detached(kind: usize) -> bool {
    kind & 192 == 192 && matches!(kind & !(192 | 2048 | 8192), 1058 | 1314 | 1570)
}

/// One installation script. Rollback actions stay armed across every later
/// phase, commit actions wait for the last one. The caller ends a failed
/// transaction with `rollback`, wherever the failure occurred.
pub(super) struct Script<'a> {
    actions: &'a [Action],
    next: usize,
    undo: Vec<&'a Action>,
    commit: Vec<&'a Action>,
}

type Call<'c> = &'c mut dyn FnMut(&Action) -> Result<u32, u32>;

fn run(action: &Action, call: Call) -> Result<(), u32> {
    let result = call(action)?;
    if result == 0 || action.kind & 64 != 0 {
        return Ok(());
    }
    Err(match result {
        1602 | 1604 | 1633 => result,
        _ => 1603,
    })
}

impl<'a> Script<'a> {
    pub fn new(actions: &'a [Action]) -> Self {
        Self { actions, next: 0, undo: Vec::new(), commit: Vec::new() }
    }

    pub fn advance(&mut self, phase: Phase, call: Call) -> Result<(), u32> {
        while let Some(action) = self.actions.get(self.next).filter(|a| a.phase <= phase) {
            self.next += 1;
            match action.kind & 768 {
                256 => self.undo.push(action),
                512 => self.commit.push(action),
                _ => run(action, call)?,
            }
        }
        Ok(())
    }

    /// The end of the script, after its last phase and the start of services.
    pub fn finish(&mut self, call: Call) -> Result<(), u32> {
        for action in core::mem::take(&mut self.commit) {
            run(action, call)?;
        }
        Ok(())
    }

    pub fn rollback(&mut self, call: Call) {
        while let Some(action) = self.undo.pop() {
            let _ = run(action, call);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn execute(
        actions: &[Action],
        mut call: impl FnMut(&Action) -> Result<u32, u32>,
    ) -> Result<(), u32> {
        let mut script = Script::new(actions);
        let result = script.advance(Phase::Late, &mut call).and_then(|_| script.finish(&mut call));
        if result.is_err() {
            script.rollback(&mut call);
        }
        result
    }

    #[test]
    fn earlier_phases_stay_armed_until_the_end() {
        let mut arm = Action::new("Undo", 1281, "").unwrap();
        arm.phase = Phase::BeforeRegistry;
        let script = [arm, Action::new("Late", 1025, "").unwrap()];
        let mut calls = Vec::new();
        let mut call = |a: &Action| {
            calls.push(a.name.clone());
            Ok(if a.name == "Late" { 1 } else { 0 })
        };
        let mut run = Script::new(&script);
        assert_eq!(run.advance(Phase::BeforeFiles, &mut call), Ok(()));
        assert_eq!(run.advance(Phase::BeforeRegistry, &mut call), Ok(()));
        assert_eq!(run.advance(Phase::Late, &mut call), Err(1603));
        run.rollback(&mut call);
        run.rollback(&mut call);
        assert_eq!(calls, ["Late", "Undo"]);
    }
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
