//! SelfReg keys identify payload files, never caller-supplied DLL paths.
use super::{long, sequence::Step, word, Content, Streams};
use alloc::{string::String, vec::Vec};

pub(super) fn rows<'a>(db: &Streams, pool: &[&'a str], steps: &[Step<'_>]) -> Option<Vec<&'a str>> {
    let mut keys = Vec::new();
    let Some(table) = db.get("!SelfReg").filter(|t| !t.is_empty()) else {
        return Some(keys);
    };
    super::metadata::schema(db, pool, "SelfReg", &[("File_", 0x2d48), ("Cost", 0x1502)])?;
    let n = table.len() / 4;
    if n > 128 || table.len() % 4 != 0 {
        return None;
    }
    let order = |name: &str| {
        let mut found = steps.iter().filter(|s| s.name == name);
        let step = found.next()?;
        (step.order > 0 && step.condition.is_empty() && found.next().is_none())
            .then_some(step.order)
    };
    let reg = order("SelfRegModules")?;
    if order("InstallInitialize")? >= order("SelfUnregModules")?
        || order("SelfUnregModules")? >= order("RemoveFiles")?
        || order("RemoveFiles")? >= order("InstallFiles")?
        || reg >= order("InstallFinalize")?
        || reg <= order("InstallFiles")?
        || steps.iter().any(|s| {
            s.order >= reg
                && matches!(
                    s.name,
                    "WriteRegistryValues" | "RegisterProgIdInfo" | "RegisterClassInfo"
                )
        })
    {
        return None;
    }
    for i in 0..n {
        let key = *pool.get(word(table, 2 * i)?)?;
        let cost = word(table, 2 * (n + i))?;
        if key.is_empty() || keys.contains(&key) || (cost != 0 && cost < 0x8000) {
            return None;
        }
        keys.push(key);
    }
    Some(keys)
}

pub(super) fn validate(path: &str, data: &impl Content) -> Option<()> {
    let mut dos = [0; 64];
    let mut pe = [0; 26];
    data.read_at(0, &mut dos)?;
    data.read_at(long(&dos, 60)?, &mut pe)?;
    (path.encode_utf16().count() <= 255
        && path.to_ascii_lowercase().ends_with(".dll")
        && dos.starts_with(b"MZ")
        && pe.starts_with(b"PE\0\0")
        && word(&pe, 22)? & 0x2002 == 0x2002
        && matches!(
            (word(&pe, 4)?, word(&pe, 24)?),
            (0x14c, 0x10b) | (0x8664, 0x20b)
        ))
    .then_some(())
}

// Compensate only completed calls, in reverse order. Rollback is best effort.
pub(super) fn apply(
    paths: &[String],
    remove: bool,
    mut call: impl FnMut(&str, bool) -> Result<(), u32>,
) -> Result<(), u32> {
    for i in 0..paths.len() {
        let index = if remove { paths.len() - 1 - i } else { i };
        if let Err(status) = call(&paths[index], remove) {
            if remove {
                for path in &paths[index + 1..] {
                    let _ = call(path, false);
                }
            } else {
                for path in paths[..index].iter().rev() {
                    let _ = call(path, true);
                }
            }
            return Err(status);
        }
    }
    Ok(())
}

#[test]
fn compensate_completed_modules_only() {
    let paths = ["a".into(), "b".into(), "c".into()];
    for remove in [false, true] {
        let mut events = Vec::new();
        assert_eq!(
            apply(&paths, remove, |p, r| {
                events.push((String::from(p), r));
                if p == "b" {
                    Err(1603)
                } else {
                    Ok(())
                }
            }),
            Err(1603)
        );
        let first = if remove { "c" } else { "a" };
        assert_eq!(
            events,
            [
                (first.into(), remove),
                ("b".into(), remove),
                (first.into(), !remove)
            ]
        );
    }
}
