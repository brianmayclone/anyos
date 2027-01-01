//! Arguments after shell quoting has been resolved by anyos_std::args::tokenize.

#[derive(Debug, PartialEq, Eq)]
pub enum Command<'a> {
    Help,
    List(&'a str),
    Cat(&'a str, u64),
    Restore(&'a str, u64),
    Delete(&'a str, u64),
    Save(&'a str, u64, &'a str),
}

// Zero means the entire history to DELETE. The CLI only acts on a single ID.
fn version_id(text: &str) -> Option<u64> {
    if !text.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|&id| id != 0)
}

pub fn parse(args: &[impl AsRef<str>]) -> Option<Command<'_>> {
    use Command::*;
    if args
        .iter()
        .any(|arg| arg.as_ref().is_empty() || arg.as_ref().contains('\0'))
    {
        return None;
    }
    match args {
        [op] if op.as_ref() == "--help" => Some(Help),
        [op, file] if op.as_ref() == "list" => Some(List(file.as_ref())),
        [op, file, id] => {
            let id = version_id(id.as_ref())?;
            match op.as_ref() {
                "cat" => Some(Cat(file.as_ref(), id)),
                "restore" => Some(Restore(file.as_ref(), id)),
                "delete" => Some(Delete(file.as_ref(), id)),
                _ => None,
            }
        }
        [op, file, id, target] if op.as_ref() == "save" && file.as_ref() != target.as_ref() => {
            Some(Save(
                file.as_ref(),
                version_id(id.as_ref())?,
                target.as_ref(),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, Command::*};

    #[test]
    fn exact_arguments_including_spaces_and_non_ascii_names() {
        assert_eq!(parse(&["--help"]), Some(Help));
        let path = "résumé № 1";
        assert_eq!(parse(&["list", path]), Some(List(path)));
        assert_eq!(parse(&["cat", path, "7"]), Some(Cat(path, 7)));
        assert_eq!(parse(&["restore", path, "8"]), Some(Restore(path, 8)));
        assert_eq!(parse(&["delete", path, "9"]), Some(Delete(path, 9)));
        assert_eq!(
            parse(&["save", path, "10", "new file"]),
            Some(Save(path, 10, "new file"))
        );
    }

    #[test]
    fn require_one_specific_unsigned_version() {
        assert_eq!(
            parse(&["delete", "a", "18446744073709551615"]),
            Some(Delete("a", u64::MAX))
        );
        for id in [
            "",
            "0",
            "000",
            "-1",
            "+1",
            "1a",
            "1 ",
            "18446744073709551616",
        ] {
            assert_eq!(parse(&["delete", "a", id]), None);
            assert_eq!(parse(&["restore", "a", id]), None);
        }
    }

    #[test]
    fn no_partial_or_extra_arguments() {
        assert_eq!(parse(&["delete", "a"]), None);
        assert_eq!(parse(&["delete", "", "2"]), None);
        assert_eq!(parse(&["delete", "a\0b", "2"]), None);
        assert_eq!(parse(&["delete", "a", "2", "3"]), None);
        assert_eq!(parse(&["save", "a", "2", "a"]), None);
        assert_eq!(parse(&["save", "a", "2", ""]), None);
        assert_eq!(parse(&["delete-all", "a", "1"]), None);
    }
}
