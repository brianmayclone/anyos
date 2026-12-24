//! Projects for programs with windows in the Linux environment, made with
//! GTK 4. The files are in `templates/gtk`.
use alloc::{format, string::String, vec, vec::Vec};

use super::program_project::Language;

macro_rules! template {
    ($file:literal) => {
        include_str!(concat!("../../templates/gtk/", $file))
    };
}

/// The file that a new project opens.
pub const WINDOW: &str = "src/main_window.ui";

/// File names below the project folder and their content.
pub fn files(language: Language, title: &str, name: &str) -> Vec<(&'static str, String)> {
    let id = format!("local.{}", name.replace('_', ""));
    let fill = |text: &str| text.replace("@TITLE@", title).replace("@NAME@", name).replace("@ID@", &id);
    // The list of resources is C also in a project in C++.
    let cmake = |languages: &str, language: &str, ending: &str, version: &str| {
        fill(template!("CMakeLists.txt"))
            .replace("@LANGUAGES@", languages)
            .replace("@LANGUAGE@", language)
            .replace("@ENDING@", ending)
            .replace("@VERSION@", version)
    };
    let mut files = match language {
        Language::C => vec![
            ("CMakeLists.txt", cmake("C", "C", "c", "11")),
            ("src/main.c", fill(template!("c/main.c"))),
            ("src/main_window.c", fill(template!("c/main_window.c"))),
        ],
        Language::Cpp => vec![
            ("CMakeLists.txt", cmake("C CXX", "CXX", "cpp", "17")),
            ("src/main.cpp", fill(template!("cpp/main.cpp"))),
            ("src/main_window.cpp", fill(template!("cpp/main_window.cpp"))),
        ],
        Language::Rust => vec![
            ("Cargo.toml", fill(template!("rust/Cargo.toml"))),
            ("src/main.rs", fill(template!("rust/main.rs"))),
            ("src/main_window.rs", fill(template!("rust/main_window.rs"))),
        ],
    };
    if language != Language::Rust {
        files.push(("src/main_window.h", template!("main_window.h").into()));
        files.push(("src/resources.xml", template!("resources.xml").into()));
    }
    let built = if language == Language::Rust { "target" } else { "build" };
    files.push((".gitignore", format!("/{built}/\n/.cache/\n/.anycode-workspace\n")));
    let mut window = fill(template!("main_window.ui"));
    if language == Language::Rust {
        window = window.replace("_clicked\"/>", "_clicked\" swapped=\"true\"/>");
    }
    files.push((WINDOW, window));
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::gtk::{catalog, document::Document};

    #[test]
    fn files_are_complete() {
        for language in [Language::C, Language::Cpp, Language::Rust] {
            let files = files(language, "My Window", "my_window");
            for (file, text) in &files {
                for mark in ["@TITLE@", "@NAME@", "@ID@", "@LANGUAGE", "@ENDING@", "@VERSION@"] {
                    assert!(!text.contains(mark), "{file} {mark}");
                }
            }
            let text = |name: &str| &files.iter().find(|(file, _)| *file == name).unwrap().1;
            let doc = Document::read(text(WINDOW)).unwrap();
            assert_eq!(doc.property(&[0], "title").as_deref(), Some("My Window"));
            let source = files.iter().find(|(file, _)| file.starts_with("src/main_window.") && !file.ends_with(".ui") && !file.ends_with(".h"));
            assert_eq!(text(WINDOW).contains("swapped"), language == Language::Rust);
            for path in doc.walk(&[0]) {
                assert!(catalog::find(&doc.class(&path)).is_some());
                for (_, handler) in doc.signals(&path) {
                    assert!(source.unwrap().1.contains(&handler));
                }
            }
        }
    }
}
