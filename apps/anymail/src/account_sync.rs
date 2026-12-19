// SPDX-License-Identifier: MIT
//! Account identity reconciliation. Never infer revocation from an IPC failure.
#[cfg(test)]
extern crate alloc;
use alloc::vec::Vec;

#[derive(Debug, PartialEq)]
pub struct Plan {
    pub remove: Vec<usize>,
    pub add: Vec<usize>,
}

/// Input slots are None for every app-owned account. Changes to an existing
/// system identity are handled as replacement, never as a local edit.
pub fn plan(old: &[Option<(&str, &str)>], fresh: Option<&[(&str, &str)]>) -> Option<Plan> {
    let list = fresh?;
    for (i, (id, email)) in list.iter().enumerate() {
        if id.len() != 32
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || email.trim().is_empty()
            || email.chars().any(char::is_control)
            || list[..i].iter().any(|(other, _)| other == id)
        {
            return None;
        }
    }
    let remove = old
        .iter()
        .enumerate()
        .filter_map(|(i, row)| row.filter(|identity| !list.contains(identity)).map(|_| i))
        .collect();
    let add = list
        .iter()
        .enumerate()
        .filter_map(|(i, row)| (!old.contains(&Some(*row))).then_some(i))
        .collect();
    Some(Plan { remove, add })
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: (&str, &str) = ("11111111111111111111111111111111", "a@example.invalid");
    const B: (&str, &str) = ("22222222222222222222222222222222", "b@example.invalid");
    #[test]
    fn outage_and_invalid_snapshot_keep_local_state() {
        let old = [Some(A), None];
        assert_eq!(plan(&old, None), None);
        assert_eq!(plan(&old, Some(&[B, B])), None);
        assert_eq!(plan(&old, Some(&[("invalid", "")])), None);
    }
    #[test]
    fn empty_success_revokes_only_system_accounts() {
        assert_eq!(
            plan(&[None, Some(A), None, Some(B)], Some(&[])),
            Some(Plan {
                remove: vec![1, 3],
                add: vec![]
            })
        );
    }
    #[test]
    fn order_is_stable_across_repeated_queries() {
        assert_eq!(
            plan(&[None, Some(B), Some(A)], Some(&[A, B])),
            Some(Plan {
                remove: vec![],
                add: vec![]
            })
        );
        assert_eq!(
            plan(&[Some(A), None], Some(&[B])),
            Some(Plan {
                remove: vec![0],
                add: vec![0]
            })
        );
    }
}
