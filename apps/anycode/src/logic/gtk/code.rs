//! The functions of a window's signals in the source file beside it.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    C,
    Cpp,
    Rust,
}

/// Endings of the source files that can belong to a window.
pub const SOURCES: [(&str, Source); 5] =
    [("c", Source::C), ("cpp", Source::Cpp), ("cc", Source::Cpp), ("cxx", Source::Cpp), ("rs", Source::Rust)];

/// What GTK passes between the widget and the window, and what it wants back.
struct Shape {
    /// Type in C, type in Rust, name.
    values: &'static [(&'static str, &'static str, &'static str)],
    answers: bool,
}

fn shape(signal: &str) -> Shape {
    const ROW: &[(&str, &str, &str)] = &[("GtkListBoxRow *", "&gtk::ListBoxRow", "row")];
    const MAYBE_ROW: &[(&str, &str, &str)] = &[("GtkListBoxRow *", "Option<&gtk::ListBoxRow>", "row")];
    let (values, answers): (&[_], _) = match signal {
        "close-request" => (&[], true),
        "state-set" => (&[("gboolean ", "bool", "state")], true),
        "row-activated" => (ROW, false),
        "row-selected" => (MAYBE_ROW, false),
        s if s.starts_with("notify") => (&[("GParamSpec *", "&glib::ParamSpec", "property")], false),
        _ => (&[], false),
    };
    Shape { values, answers }
}

/// `on_ok_clicked` for the widget `ok`.
pub fn handler_name(id: &str, signal: &str) -> String {
    let signal = signal.strip_prefix("notify::").unwrap_or(signal).replace('-', "_");
    if id.is_empty() { format!("on_{signal}") } else { format!("on_{id}_{signal}") }
}

pub fn is_function_name(name: &str) -> bool {
    !name.starts_with(|c: char| c.is_ascii_digit())
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Line of the function, counted from zero.
pub fn find(source: Source, text: &str, name: &str) -> Option<usize> {
    let word = |line: &str| {
        line.match_indices(name).any(|(at, _)| {
            let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
            !line[..at].ends_with(part) && line[at + name.len()..].trim_start().starts_with('(')
        })
    };
    text.lines().position(|line| {
        let head = line.trim_start();
        word(line)
            && match source {
                Source::Rust => head.split_once("fn ").is_some_and(|(_, rest)| rest.trim_start().starts_with(name)),
                // A definition begins at the edge and has no semicolon.
                _ => line.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && !line.trim_end().ends_with(';'),
            }
    })
}

/// The type of a widget in the source.
fn widget_type(source: Source, class: &str) -> String {
    match (source, class.strip_prefix("Gtk")) {
        (Source::Rust, Some(name)) => format!("&gtk::{name}"),
        (Source::Rust, None) => "&gtk::Widget".into(),
        _ => format!("{class} *"),
    }
}

fn argument_name(class: &str) -> &'static str {
    match class {
        "GtkButton" | "GtkToggleButton" | "GtkCheckButton" => "button",
        "GtkWindow" | "GtkApplicationWindow" => "sender",
        "GtkEntry" | "GtkSearchEntry" => "entry",
        "GtkListBox" => "list",
        _ => "widget",
    }
}

/// `text` with an empty function. `window` is the window's own class if the
/// file has one. None if there is no place for it.
pub fn add(source: Source, text: &str, name: &str, class: &str, signal: &str, window: Option<&str>) -> Option<String> {
    let shape = shape(signal);
    let widget = argument_name(class);
    if source == Source::Rust {
        let at = end_of_callbacks(text)?;
        // Swapped: the window has the widget's place, the widget is last.
        let mut arguments = String::from("&self");
        for (_, kind, value) in shape.values {
            arguments.push_str(&format!(", _{value}: {kind}"));
        }
        arguments.push_str(&format!(", _{widget}: {}", widget_type(source, class)));
        let (result, body) = match shape.answers {
            true => (" -> glib::Propagation", "            glib::Propagation::Proceed\n"),
            false => ("", "            \n"),
        };
        let before = if text[..at].trim_end().ends_with('{') { "" } else { "\n" };
        // As deep as the block's own closing bracket.
        let depth = text[at..].chars().take_while(|c| *c == ' ').count();
        let function = format!("        #[template_callback]\n        fn {name}({arguments}){result} {{\n{body}        }}\n");
        let lines: Vec<String> = function.lines().map(|l| shift(l, depth)).collect();
        return Some(format!("{}{before}{}\n{}", &text[..at], lines.join("\n"), &text[at..]));
    }
    let unused = |name: &str| if source == Source::Cpp { String::new() } else { String::from(name) };
    let mut arguments = format!("{}{}", widget_type(source, class), unused(widget));
    let mut quiet = alloc::vec![widget];
    for (kind, _, value) in shape.values {
        arguments.push_str(&format!(", {}{}", kind.trim_end_matches(if source == Source::Cpp { ' ' } else { '\0' }), unused(value)));
        quiet.push(value);
    }
    let window = window.map_or(String::from("gpointer data"), |class| format!("{class} *window"));
    quiet.push(if window.ends_with("data") { "data" } else { "window" });
    // The first line is free to type.
    let mut body = String::from("\t\n");
    if source == Source::C {
        quiet.iter().for_each(|name| body.push_str(&format!("\t(void){name};\n")));
    }
    body.push_str(if shape.answers { "\treturn FALSE;\n" } else { "" });
    let start = if source == Source::Cpp { "extern \"C\" G_MODULE_EXPORT" } else { "G_MODULE_EXPORT" };
    let window = if source == Source::Cpp { window.replace("gpointer data", "gpointer") } else { window };
    let result = if shape.answers { "gboolean" } else { "void" };
    Some(format!("{}\n\n{start} {result} {name}({arguments}, {window})\n{{\n{body}}}\n", text.trim_end()))
}

fn shift(line: &str, depth: usize) -> String {
    if line.trim().is_empty() && line.len() < 8 {
        return String::new();
    }
    format!("{}{}", " ".repeat(depth), line.get(4..).unwrap_or(""))
}

/// Start of the line which closes the block of `#[gtk::template_callbacks]`.
fn end_of_callbacks(text: &str) -> Option<usize> {
    let start = text.find("template_callbacks]")?;
    let mut depth = 0;
    let mut chars = text[start..].char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '/' if chars.peek().is_some_and(|n| n.1 == '/') => while chars.next_if(|n| n.1 != '\n').is_some() {},
            '"' => while let Some((_, c)) = chars.next() {
                match c {
                    '\\' => drop(chars.next()),
                    '"' => break,
                    _ => {}
                }
            },
            // Lifetimes have no second mark, characters do.
            '\'' => {
                let rest = &text[start + at + 1..];
                let long = if rest.starts_with('\\') { rest.get(2..).and_then(|r| r.find('\'')).map(|i| i + 2) } else { rest.char_indices().nth(1).filter(|c| c.1 == '\'').map(|c| c.0) };
                if let Some(long) = long {
                    while chars.next_if(|n| n.0 <= at + 1 + long).is_some() {}
                }
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[..start + at].rfind('\n').map_or(0, |i| i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_functions() {
        let c = "void on_ok(GtkButton *b);\nstatic void other(void)\n{\n\ton_ok(0);\n}\nG_MODULE_EXPORT void on_ok(GtkButton *b)\n{\n}\n";
        assert_eq!(find(Source::C, c, "on_ok"), Some(5));
        assert_eq!(find(Source::C, c, "on_o"), None);
        let rust = "    fn a() { self.on_ok(); }\n    fn on_ok(&self) {}\n";
        assert_eq!(find(Source::Rust, rust, "on_ok"), Some(1));
        assert_eq!(handler_name("ok", "clicked"), "on_ok_clicked");
        assert_eq!(handler_name("", "notify::selected"), "on_selected");
        assert!(!is_function_name("a-b") && !is_function_name("") && !is_function_name("1a"));
    }

    #[test]
    fn adds_to_c() {
        let text = add(Source::C, "int x;\n\n", "on_ok_clicked", "GtkButton", "clicked", Some("MainWindow")).unwrap();
        assert_eq!(text, "int x;\n\nG_MODULE_EXPORT void on_ok_clicked(GtkButton *button, MainWindow *window)\n{\n\t\n\t(void)button;\n\t(void)window;\n}\n");
        let text = add(Source::Cpp, "int x;\n", "f", "GtkSwitch", "state-set", None).unwrap();
        assert_eq!(text, "int x;\n\nextern \"C\" G_MODULE_EXPORT gboolean f(GtkSwitch *, gboolean, gpointer)\n{\n\t\n\treturn FALSE;\n}\n");
        assert_eq!(find(Source::Cpp, &text, "f"), Some(2));
    }

    #[test]
    fn adds_to_rust() {
        let block = "    #[gtk::template_callbacks]\n    impl W {\n        #[template_callback]\n        fn a(&self) {\n            let b: &'static str = \"}\"; // }\n            let c = ('}', '\\'');\n        }\n";
        let source = format!("mod imp {{\n{block}    }}\n}}\n");
        let text = add(Source::Rust, &source, "on_ok_clicked", "GtkButton", "clicked", None).unwrap();
        let new = "\n        #[template_callback]\n        fn on_ok_clicked(&self, _button: &gtk::Button) {\n            \n        }\n";
        assert_eq!(text, format!("mod imp {{\n{block}{new}    }}\n}}\n"));
        let empty = "#[gtk::template_callbacks]\nimpl W {\n}\n";
        let text = add(Source::Rust, empty, "f", "GtkWindow", "close-request", None).unwrap();
        assert_eq!(text, "#[gtk::template_callbacks]\nimpl W {\n    #[template_callback]\n    fn f(&self, _sender: &gtk::Window) -> glib::Propagation {\n        glib::Propagation::Proceed\n    }\n}\n");
        assert!(add(Source::Rust, "fn main() {}", "f", "GtkButton", "clicked", None).is_none());
    }
}
