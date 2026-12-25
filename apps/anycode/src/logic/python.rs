//! Python projects in the Linux environment. Their packages go into an
//! environment of their own in the folder `.venv` of the project.
use alloc::{format, string::String, vec, vec::Vec};

use crate::util::path;

pub const SYSTEM: &str = "/usr/bin/python3";
const ENVIRONMENT: &str = ".venv";
/// Lists the packages that the environment was filled with.
const FILLED: &str = ".venv/.anycode-packages";
/// Files that usually start a program, the most likely one first.
const PROGRAMS: [&str; 4] = ["main.py", "app.py", "server.py", "__main__.py"];

/// Files of a new program with a test.
pub fn program_files() -> Vec<(&'static str, String)> {
    vec![
        ("main.py", include_str!("../../templates/python/program/main.py").into()),
        ("average.py", include_str!("../../templates/python/program/average.py").into()),
        ("average_test.py", include_str!("../../templates/python/program/average_test.py").into()),
        ("requirements.txt", "# One package per line, for example:\n# requests\n".into()),
        (".gitignore", IGNORED.into()),
    ]
}

/// Files of a new web service, below the folder `templates` those for pages.
pub fn web_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("app.py", include_str!("../../templates/python/web/app.py").into()),
        ("templates/home.html", include_str!("../../templates/python/web/home.html").replace("@TITLE@", title)),
        ("app_test.py", include_str!("../../templates/python/web/app_test.py").into()),
        ("requirements.txt", "flask>=3,<4\n".into()),
        (".gitignore", IGNORED.into()),
    ]
}

/// Files of a new server with tools for assistants.
pub fn mcp_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("server.py", include_str!("../../templates/python/mcp/server.py").replace("@TITLE@", title)),
        ("server_test.py", include_str!("../../templates/python/mcp/server_test.py").into()),
        ("requirements.txt", "mcp>=2,<3\n".into()),
        (".gitignore", IGNORED.into()),
    ]
}

/// Files of a new analysis: a notebook and the numbers for it.
pub fn data_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("analysis.ipynb", include_str!("../../templates/python/data/analysis.ipynb").replace("@TITLE@", title)),
        ("sales.csv", include_str!("../../templates/python/data/sales.csv").into()),
        ("requirements.txt", "# One package per line, for example:\n# scikit-learn\n".into()),
        (".gitignore", IGNORED.into()),
    ]
}

/// Files of a new program that keeps its data in a database.
pub fn database_files() -> Vec<(&'static str, String)> {
    vec![
        ("main.py", include_str!("../../templates/python/database/main.py").into()),
        ("books.py", include_str!("../../templates/python/database/books.py").into()),
        ("books_test.py", include_str!("../../templates/python/database/books_test.py").into()),
        ("schema.sql", include_str!("../../templates/python/database/schema.sql").into()),
        ("requirements.txt", "# One package per line, for example:\n# requests\n".into()),
        (".gitignore", format!("{IGNORED}*.db-*\n")),
    ]
}

/// Files of a new model: a notebook that trains it and a program that uses it.
pub fn learning_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        ("training.ipynb", include_str!("../../templates/python/learning/training.ipynb").replace("@TITLE@", title)),
        ("main.py", include_str!("../../templates/python/learning/main.py").into()),
        ("requirements.txt", "# One package per line, for example:\n# xgboost\n".into()),
        (".gitignore", format!("{IGNORED}*.joblib\n")),
    ]
}

/// Whether the project is a server that talks MCP over its input and output.
pub fn serves_tools(root: &str) -> bool {
    path::exists(&path::join(root, "server.py")) && reader(root)("requirements.txt").is_some_and(|text| names_mcp(&text))
}

fn names_mcp(text: &str) -> bool {
    text.lines().any(|line| line.trim().split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').next() == Some("mcp"))
}

const IGNORED: &str = "/.venv/\n__pycache__/\n/.anycode-workspace\n";

/// Programs of the project, as native paths.
pub fn programs(root: &str) -> Vec<String> {
    PROGRAMS.iter().map(|name| path::join(root, name)).filter(|file| path::exists(file)).collect()
}

pub fn has_environment(root: &str) -> bool {
    path::exists(&path::join(root, ".venv/pyvenv.cfg"))
}

/// The Python that runs the project, as seen from its folder. Packages are
/// installed before anything runs.
pub fn interpreter(root: &str) -> &'static str {
    if has_environment(root) || needs_packages(root) { ".venv/bin/python" } else { SYSTEM }
}

/// Whether the text of `requirements.txt` names a package.
fn names_packages(text: &str) -> bool {
    text.lines().map(str::trim).any(|line| !line.is_empty() && !line.starts_with('#'))
}

/// Whether `pyproject.toml` describes a package with needs of its own.
fn describes_package(text: &str) -> bool {
    let mut section = "";
    text.lines().map(str::trim).any(|line| {
        if line.starts_with('[') {
            section = line;
        }
        section == "[build-system]" || section == "[project]" && line.split('=').next().is_some_and(|key| key.trim() == "dependencies")
    })
}

/// The arguments for pip and what they depend on, or None without any need.
fn wanted(read: impl Fn(&str) -> Option<String>) -> Option<(&'static str, String)> {
    if let Some(text) = read("requirements.txt").filter(|text| names_packages(text)) {
        return Some(("-r requirements.txt", text));
    }
    let text = read("pyproject.toml").filter(|text| describes_package(text)).or_else(|| read("setup.py"))?;
    Some(("-e .", text))
}

fn reader(root: &str) -> impl Fn(&str) -> Option<String> + '_ {
    move |name| anyos_std::fs::read_to_string(&path::join(root, name)).ok()
}

/// Commands for `env` that fill the environment. The first makes it.
pub fn install_commands(root: &str) -> Option<(String, String)> {
    let (what, _) = wanted(reader(root))?;
    // The tools of the system, like the one for tests, stay in reach.
    let make = format!("{SYSTEM} -m venv --system-site-packages {ENVIRONMENT}");
    Some((make, format!("{ENVIRONMENT}/bin/python -m pip install --disable-pip-version-check --no-input {what}")))
}

/// Whether packages have to be installed before the project can run.
pub fn needs_packages(root: &str) -> bool {
    wanted(reader(root)).is_some_and(|(_, text)| !has_environment(root) || reader(root)(FILLED).as_ref() != Some(&text))
}

/// Remembers what the environment now contains.
pub fn packages_installed(root: &str) {
    if let Some((_, text)) = wanted(reader(root)) {
        let _ = anyos_std::fs::write_bytes(&path::join(root, FILLED), text.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_with_tools_are_recognised() {
        assert!(names_mcp("# tools\nmcp[cli]>=2\n") && names_mcp("mcp"));
        assert!(!names_mcp("mcp-types\nflask") && !names_mcp("# mcp"));
    }

    fn choice(files: &[(&str, &str)]) -> Option<&'static str> {
        wanted(|name| files.iter().find(|f| f.0 == name).map(|f| String::from(f.1))).map(|w| w.0)
    }

    #[test]
    fn packages_come_from_the_usual_files() {
        assert_eq!(choice(&[]), None);
        assert_eq!(choice(&[("requirements.txt", "# none\n\n")]), None);
        assert_eq!(choice(&[("requirements.txt", "flask\n"), ("setup.py", "")]), Some("-r requirements.txt"));
        assert_eq!(choice(&[("requirements.txt", ""), ("setup.py", "x")]), Some("-e ."));
        assert_eq!(choice(&[("pyproject.toml", "[project]\nname = \"a\"\n")]), None);
        assert_eq!(choice(&[("pyproject.toml", "[project]\ndependencies = [\"a\"]\n")]), Some("-e ."));
        assert_eq!(choice(&[("pyproject.toml", "[tool.x]\ndependencies = 1\n")]), None);
    }

    #[test]
    fn templates_are_complete() {
        assert!(!names_packages(&program_files().iter().find(|f| f.0 == "requirements.txt").unwrap().1));
        assert!(web_files("My Site").iter().any(|f| f.1.contains("<h1>My Site</h1>") && !f.1.contains('@')));
    }
}
