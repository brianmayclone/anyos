//! The sentences that describe a planned change before it is applied.

use anyos_std::i18n::tf;
use anyos_std::String;

/// Describes the command for the disk editor, for example "delete sdb1".
/// `sectors` is the present size of the disk or partition, `detail` the line
/// of the disk editor, which may end with "Move 128 KiB".
pub fn describe(command: &str, sectors: u64, detail: &str, capacity: fn(u64) -> String) -> Option<String> {
    let mut words = command.split(' ');
    let (action, name) = (words.next()?, words.next()?);
    let old = capacity(sectors);
    let mut text = match action {
        "initialize" => {
            let scheme = if words.next()? == "mbr" { "MBR" } else { "GPT" };
            tf("Erases ALL partitions on {} ({}) and creates an empty {} table.", &[&name, &old, &scheme])
        }
        "format" => tf("Erases all data on {} ({}) and formats it as exFAT.", &[&name, &old]),
        "delete" => tf("Deletes {} ({}) with all its data.", &[&name, &old]),
        "resize" => tf("Changes the size of {} from {} to {}.", &[&name, &old, &mebibytes(words.next()?, capacity)?]),
        "create" => {
            let _start = words.next()?;
            tf("Creates a partition of {} on {}.", &[&mebibytes(words.next()?, capacity)?, &name])
        }
        "boot" => tf("Changes the boot flag of {}.", &[&name]),
        "mount" => tf("Mounts {}.", &[&name]),
        "unmount" => tf("Unmounts {}.", &[&name]),
        _ => return None,
    };
    if let Some((_, moved)) = detail.rsplit_once("  Move ") {
        let kib: u64 = moved.strip_suffix(" KiB")?.parse().ok()?;
        text.push(' ');
        text.push_str(&tf("{} of data are moved.", &[&capacity(kib * 2)]));
    }
    Some(text)
}

/// A size as the dialog passes it, "2048M".
fn mebibytes(size: &str, capacity: fn(u64) -> String) -> Option<String> {
    Some(capacity(size.strip_suffix('M')?.parse::<u64>().ok()? * 2048))
}
