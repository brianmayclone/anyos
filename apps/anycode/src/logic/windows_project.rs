//! Projects for programs with forms for Windows, in C#. The files are in
//! `templates/windows_forms`.
use alloc::{format, string::String, vec, vec::Vec};

/// The file that a new project opens.
pub const FORM: &str = "MainForm.Designer.cs";

/// Letters and digits of the name; the first letters of words are capitals.
pub fn namespace(title: &str) -> String {
    let mut out = String::new();
    for word in title.split(|c: char| !c.is_ascii_alphanumeric()) {
        let mut chars = word.chars();
        out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
        out.push_str(chars.as_str());
    }
    out
}

/// File names below the project folder and their content.
pub fn files(title: &str) -> Vec<(String, String)> {
    let namespace = namespace(title);
    let fill = |text: &str| text.replace("@NAMESPACE@", &namespace).replace("@TITLE@", title);
    let file = |name: &str, text: &str| (String::from(name), fill(text));
    vec![
        file(&format!("{namespace}.csproj"), include_str!("../../templates/windows_forms/project.csproj")),
        file("Program.cs", include_str!("../../templates/windows_forms/Program.cs")),
        file("MainForm.cs", include_str!("../../templates/windows_forms/MainForm.cs")),
        file(FORM, include_str!("../../templates/windows_forms/MainForm.Designer.cs")),
        file(".gitignore", "bin/\nobj/\n.anycode-workspace\n"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::designer::windows_forms;

    #[test]
    fn the_form_can_be_designed() {
        let files = files("my first-app");
        assert_eq!(files[0].0, "MyFirstApp.csproj");
        assert!(files.iter().all(|(_, text)| !text.contains("@N") && !text.contains("@T")));
        let text = |name: &str| &files.iter().find(|(file, _)| file == name).unwrap().1;
        let doc = windows_forms::read(text(FORM)).unwrap();
        assert_eq!((doc.title.as_str(), doc.controls.len()), ("my first-app", 3));
        assert_eq!(windows_forms::write(&doc).as_ref(), Ok(text(FORM)));
        let handler = doc.control("greetButton").unwrap().set_value("OnClick");
        let code = text(&windows_forms::code_file(FORM));
        assert_eq!(windows_forms::ensure_handler(code, "MainForm", &handler, ""), Ok(None));
    }
}
