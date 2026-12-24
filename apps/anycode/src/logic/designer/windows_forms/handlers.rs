//! The functions behind the events, in the file the user writes: `NAME.cs`
//! beside `NAME.Designer.cs`.
use super::class::{classes, closing};
use super::lexer::{tokens, Kind};
use super::*;

pub fn code_file(designer_file: &str) -> String {
    let name = &designer_file[..designer_file.len().saturating_sub(".Designer.cs".len())];
    format!("{name}.cs")
}

/// The text that begins the function.
pub fn signature(handler: &str) -> String {
    format!("void {handler}(")
}

/// The code with the function in the class of the form. Nothing if it is there
/// already. `data` is the begin of the class with the event's data.
pub fn ensure_handler(code: &str, form: &str, handler: &str, data: &str) -> Result<Option<String>, &'static str> {
    const NO_CLASS: &str = "The class of the form was not found in its file";
    let list = tokens(code).ok_or(NO_CLASS)?;
    let word = |i: usize| list.get(i).map_or("", |t| &code[t.start..t.end]);
    let (_, open, close) = classes(code, &list).into_iter().find(|(name, ..)| name == form).ok_or(NO_CLASS)?;
    let mut at = open + 1;
    while at < close {
        if word(at) == handler && word(at + 1) == "(" && list[at - 1].kind == Kind::Word {
            return Ok(None);
        }
        at = if word(at) == "{" { closing(code, &list, at).ok_or(NO_CLASS)? } else { at } + 1;
    }
    let line = if code.contains("\r\n") { "\r\n" } else { "\n" };
    let end = list[close].start;
    let start = code[..end].rfind('\n').map_or(0, |n| n + 1);
    let outer = &code[start..end];
    // The brace may stand behind something else.
    let alone = outer.trim().is_empty();
    let (outer, at) = if alone { (outer, start) } else { ("", end) };
    let namespace = match data {
        "" if code.contains("using System;") => "",
        "" => "System.",
        _ if code.contains("using System.Windows.Forms;") => "",
        _ => "System.Windows.Forms.",
    };
    let first = if alone { "" } else { line };
    let gap = if open + 1 == close { "" } else { line };
    let function = format!(
        "{first}{gap}{outer}    private void {handler}(object sender, {namespace}{data}EventArgs e){line}{outer}    {{{line}{outer}        {line}{outer}    }}{line}"
    );
    Ok(Some(format!("{}{function}{}", &code[..at], &code[at..])))
}

/// The code of the form follows the new name of a control.
pub fn rename_in_code(code: &str, form: &str, old: &str, new: &str) -> Option<String> {
    let list = tokens(code)?;
    let word = |i: usize| &code[list[i].start..list[i].end];
    let (_, open, close) = classes(code, &list).into_iter().find(|(name, ..)| name == form)?;
    let own = |i: &usize| {
        word(*i) == old && list[*i].kind == Kind::Word && (word(i - 1) != "." || (*i > 1 && word(i - 2) == "this"))
    };
    let mut out = String::from(code);
    let mut changed = false;
    for i in (open + 1..close).filter(own).collect::<Vec<_>>().into_iter().rev() {
        out.replace_range(list[i].start..list[i].end, new);
        changed = true;
    }
    changed.then_some(out)
}
