//! Projects for programs in the Linux environment: C, C++ and Rust.
use alloc::{format, string::String, vec, vec::Vec};

#[derive(Clone, Copy, PartialEq)]
pub enum Language {
    C,
    Cpp,
    Rust,
}

/// CMake and Cargo keep these names for themselves.
const RESERVED: [&str; 15] = [
    "all", "alloc", "build", "clean", "core", "deps", "examples", "help", "incremental", "install", "package",
    "proc_macro", "rebuild_cache", "std", "test",
];

/// The program's name for a project whose name has been made lower case.
pub fn program_name(name: &str) -> String {
    if RESERVED.contains(&name) {
        format!("{name}_program")
    } else {
        String::from(name)
    }
}

/// The file that a new project opens.
pub fn main_file(language: Language) -> &'static str {
    match language {
        Language::C => "src/main.c",
        Language::Cpp => "src/main.cpp",
        Language::Rust => "src/main.rs",
    }
}

pub fn folders(language: Language) -> &'static [&'static str] {
    match language {
        Language::Rust => &["src"],
        _ => &["src", "tests"],
    }
}

/// File names below the project folder and their content.
pub fn files(language: Language, name: &str) -> Vec<(&'static str, String)> {
    let cmake = |language: &str, ending: &str, version: &str| {
        CMAKE
            .replace("@NAME@", name)
            .replace("@LANGUAGE@", language)
            .replace("@ENDING@", ending)
            .replace("@VERSION@", version)
    };
    match language {
        Language::C => vec![
            ("CMakeLists.txt", cmake("C", "c", "11")),
            ("src/main.c", C_MAIN.into()),
            ("src/average.h", C_HEADER.into()),
            ("src/average.c", C_SOURCE.into()),
            ("tests/average_test.c", C_TEST.into()),
            (".gitignore", "/build/\n/.cache/\n/.anycode-workspace\n".into()),
        ],
        Language::Cpp => vec![
            ("CMakeLists.txt", cmake("CXX", "cpp", "17")),
            ("src/main.cpp", CPP_MAIN.into()),
            ("src/average.h", CPP_HEADER.into()),
            ("src/average.cpp", CPP_SOURCE.into()),
            ("tests/average_test.cpp", CPP_TEST.into()),
            (".gitignore", "/build/\n/.cache/\n/.anycode-workspace\n".into()),
        ],
        Language::Rust => vec![
            ("Cargo.toml", CARGO.replace("@NAME@", name)),
            ("src/main.rs", RUST_MAIN.into()),
            (".gitignore", "/target/\n/.cache/\n/.anycode-workspace\n".into()),
        ],
    }
}

const CMAKE: &str = r#"cmake_minimum_required(VERSION 3.13)
project(@NAME@ @LANGUAGE@)

set(CMAKE_@LANGUAGE@_STANDARD @VERSION@)
set(CMAKE_@LANGUAGE@_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
add_compile_options(-Wall -Wextra -fno-omit-frame-pointer)

add_executable(@NAME@ src/main.@ENDING@ src/average.@ENDING@)

enable_testing()
add_executable(@NAME@_tests tests/average_test.@ENDING@ src/average.@ENDING@)
target_include_directories(@NAME@_tests PRIVATE src)
add_test(NAME average COMMAND @NAME@_tests)
"#;

const C_MAIN: &str = r#"#include <stdio.h>

#include "average.h"

int main(void)
{
	const double values[] = {3, 4, 8};
	const size_t count = sizeof values / sizeof values[0];

	for (size_t i = 0; i < count; i++)
		printf("Value %zu: %g\n", i + 1, values[i]);
	printf("Average: %g\n", average(values, count));
	return 0;
}
"#;

const C_HEADER: &str = r#"#pragma once

#include <stddef.h>

/* The average of the values, or 0 if there are none. */
double average(const double *values, size_t count);
"#;

const C_SOURCE: &str = r#"#include "average.h"

double average(const double *values, size_t count)
{
	double sum = 0;

	for (size_t i = 0; i < count; i++)
		sum += values[i];
	return count ? sum / count : 0;
}
"#;

const C_TEST: &str = r#"#include <stdio.h>

#include "average.h"

static int failed;

static void expect(double found, double wanted, const char *what)
{
	if (found != wanted) {
		printf("%s: expected %g, found %g\n", what, wanted, found);
		failed = 1;
	}
}

int main(void)
{
	const double values[] = {3, 4, 8};

	expect(average(values, 3), 5, "three values");
	expect(average(values, 0), 0, "no values");
	return failed;
}
"#;

const CPP_MAIN: &str = r#"#include <iostream>
#include <vector>

#include "average.h"

int main()
{
	const std::vector<double> values{3, 4, 8};

	for (double value : values)
		std::cout << "Value: " << value << '\n';
	std::cout << "Average: " << average(values) << '\n';
}
"#;

const CPP_HEADER: &str = r#"#pragma once

#include <vector>

/// The average of the values, or 0 if there are none.
double average(const std::vector<double> &values);
"#;

const CPP_SOURCE: &str = r#"#include "average.h"

double average(const std::vector<double> &values)
{
	double sum = 0;

	for (double value : values)
		sum += value;
	return values.empty() ? 0 : sum / values.size();
}
"#;

const CPP_TEST: &str = r#"#include <iostream>

#include "average.h"

static bool failed = false;

static void expect(double found, double wanted, const char *what)
{
	if (found != wanted) {
		std::cout << what << ": expected " << wanted << ", found " << found << '\n';
		failed = true;
	}
}

int main()
{
	expect(average({3, 4, 8}), 5, "three values");
	expect(average({}), 0, "no values");
	return failed;
}
"#;

const CARGO: &str = r#"[package]
name = "@NAME@"
version = "0.1.0"
edition = "2021"

[dependencies]
"#;

const RUST_MAIN: &str = r#"/// The average of the values, or 0 if there are none.
fn average(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let sum: f64 = values.iter().sum();
    sum / values.len() as f64
}

fn main() {
    let values = [3.0, 4.0, 8.0];
    for (i, value) in values.iter().enumerate() {
        println!("Value {}: {value}", i + 1);
    }
    println!("Average: {}", average(&values));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_values() {
        assert_eq!(average(&[3.0, 4.0, 8.0]), 5.0);
    }

    #[test]
    fn no_values() {
        assert_eq!(average(&[]), 0.0);
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_complete() {
        for language in [Language::C, Language::Cpp, Language::Rust] {
            let files = files(language, "sums");
            assert!(files.iter().any(|(file, _)| *file == main_file(language)));
            for (file, text) in &files {
                assert!(!text.contains('@'), "{file}");
                if let Some((folder, _)) = file.split_once('/') {
                    assert!(folders(language).contains(&folder), "{file}");
                }
            }
        }
    }

    #[test]
    fn avoids_reserved_names() {
        assert_eq!(program_name("test"), "test_program");
        assert_eq!(program_name("tests"), "tests");
    }
}
