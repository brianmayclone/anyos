// SPDX-License-Identifier: MIT
//! Which document types ask for the rules of old browsers,
//! https://html.spec.whatwg.org/#the-initial-insertion-mode

const OLD: &str = "+//silmaril//dtd html pro v0r11 19970101//|-//as//dtd html 3.0 aswedit + extensions//|\
    -//advasoft ltd//dtd html 3.0 aswedit + extensions//|-//ietf//dtd html |-//ietf//dtd html//|\
    -//metrius//dtd metrius presentational//|-//microsoft//dtd internet explorer 2.0 |\
    -//microsoft//dtd internet explorer 3.0 |-//netscape comm. corp.//dtd html//|\
    -//netscape comm. corp.//dtd strict html//|-//o'reilly and associates//dtd html |\
    -//sq//dtd html 2.0 hotmetal + extensions//|-//softquad |-//spyglass//dtd html 2.0 extended//|\
    -//sun microsystems corp.//dtd hotjava |-//w3c//dtd html 3 1995-03-24//|-//w3c//dtd html 3.2|\
    -//w3c//dtd html 4.0 frameset//|-//w3c//dtd html 4.0 transitional//|-//w3c//dtd html experimental |\
    -//w3c//dtd w3 html |-//w3o//dtd w3 html 3.0//|-//webtechs//dtd mozilla html ";

/// `text` is what follows `<!doctype`.
pub(crate) fn is_legacy(text: &str) -> bool {
    let text = text.trim_start().to_ascii_lowercase();
    let end = text.find(|c: char| c.is_ascii_whitespace()).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    if name != "html" {
        return true;
    }
    let rest = rest.trim_start();
    let (public, system) = if let Some(rest) = rest.strip_prefix("public") {
        let Some((public, rest)) = quoted(rest) else { return true };
        (public, quoted(rest).map(|(system, _)| system))
    } else if let Some(rest) = rest.strip_prefix("system") {
        let Some((system, _)) = quoted(rest) else { return true };
        ("", Some(system))
    } else {
        return !rest.is_empty();
    };
    matches!(public, "-//w3o//dtd w3 html strict 3.0//en//" | "-/w3c/dtd html 4.0 transitional/en" | "html")
        || system == Some("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
        || OLD.split('|').any(|old| public.starts_with(old))
        || system.is_none()
            && ["frameset", "transitional"].iter().any(|kind| {
                public.strip_prefix("-//w3c//dtd html 4.01 ").and_then(|rest| rest.strip_prefix(kind))
                    .is_some_and(|rest| rest.starts_with("//"))
            })
}

/// The text in quotes at the start, and what follows it.
fn quoted(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    text[1..].split_once(quote)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_old_document_types_ask_for_old_rules() {
        for (text, legacy) in [
            (" html", false), ("html", false), (" HTML ", false), (" html SYSTEM \"about:legacy-compat\"", false),
            (" HTML PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\"", true),
            (" HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\"", true),
            (" HTML PUBLIC \"-//W3C//DTD HTML 4.01 Transitional//EN\" \"http://www.w3.org/TR/html4/loose.dtd\"", false),
            (" html PUBLIC '-//W3C//DTD XHTML 1.0 Transitional//EN' 'http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd'", false),
            (" HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\"", false),
            (" HTML PUBLIC \"-//W3C//DTD HTML 3.2 Final//EN\"", true), ("", true), (" svg", true), (" html PUBLIC", true),
        ] {
            assert_eq!(super::is_legacy(text), legacy, "{text}");
        }
    }

    /// Tables of old pages start with a font size of their own.
    #[test]
    fn tables_take_no_text_size_from_old_pages() {
        for (doctype, sizes) in [("<!doctype html>", "10px 5px CSS1Compat"), ("", "16px 8px BackCompat"),
            ("<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\">", "16px 8px BackCompat")] {
            let mut page = crate::WebView::new_headless(400, 300);
            page.set_html(&alloc::format!("{doctype}<style>body{{font:italic bold 10px serif}}td{{font-size:50%}}</style>\
                <body><table id=t><tr><td id=d>x</table>"));
            page.eval_js_for_devtools("getComputedStyle(t).fontSize+' '+getComputedStyle(d).fontSize+' '+document.compatMode");
            assert_eq!(page.js_console().last().unwrap(), &alloc::format!("< {sizes}"), "{doctype}");
        }
    }
}
