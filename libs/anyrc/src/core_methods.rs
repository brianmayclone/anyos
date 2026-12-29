//! The methods of numbers, booleans, characters, Option and Result, written in Rust and compiled along
//! with every package.
//!
//! The compiler has no separate standard library for them. Their text is added
//! as a module of its own, and what a package does not call is left out again
//! before machine code is made.
use crate::intern::{Interner, Symbol};
use crate::mir::*;
use crate::parser::Parser;
use crate::prelude::*;
use anyos_std::collections::{HashMap, HashSet};

const INT: &str = include_str!("core_methods/int.rs");
const UNSIGNED: &str = include_str!("core_methods/unsigned.rs");
const SIGNED: &str = include_str!("core_methods/signed.rs");
const LETTER: &str = include_str!("core_methods/letter.rs");
const BOOL: &str = include_str!("core_methods/bool.rs");
const CHAR: &str = include_str!("core_methods/char.rs");
const LOWERCASE: &str = include_str!(concat!(env!("OUT_DIR"), "/lowercase.rs"));
const LOWERCASE_ITER: &str = include_str!("core_methods/lowercase.rs");
const OPTION: &str = include_str!("core_methods/option.rs");
const RESULT: &str = include_str!("core_methods/result.rs");

const MODULE: &str = "__anyrc_core";

/// Unsigned type, signed type and width. 128 bits do not fit into a register yet.
const WIDTHS: [(&str, &str, usize); 5] = [
    ("u8", "i8", 8),
    ("u16", "i16", 16),
    ("u32", "i32", 32),
    ("u64", "i64", 64),
    ("usize", "isize", 64),
];

fn implementation(own: &str, parts: &[&str]) -> String {
    let methods = parts.concat().replace("Own", own);
    format!("trait Methods_{own} {{}}\nimpl Methods_{own} for {own} {{\n{methods}\n}}\n")
}

fn source(package: &str, lowercase: bool, chars: bool) -> String {
    let mut text = format!("mod {MODULE}_{package} {{\n");
    for (unsigned, signed, width) in WIDTHS {
        let letter = if unsigned == "u8" { LETTER } else { "" };
        for (own, parts) in [(unsigned, [INT, UNSIGNED, letter]), (signed, [INT, SIGNED, ""])] {
            let part = implementation(own, &parts)
                .replace("Unsigned", unsigned)
                .replace("Signed", signed)
                .replace("WIDTH", &format!("{width}u32"))
                .replace("BYTES", &(width / 8).to_string());
            text.push_str(&part);
        }
    }
    text.push_str(&implementation("bool", &[BOOL]));
    if chars { text.push_str(include_str!("core_methods/chars.rs")); }
    if lowercase {
        text.push_str(LOWERCASE_ITER);
    }
    text.push_str(&implementation("char", &[LETTER, CHAR, if lowercase { LOWERCASE } else { "" }]));
    text.push_str(OPTION);
    text.push_str(RESULT);
    text.push_str("}\n");
    text
}

/// Adds the methods to a package. Its name keeps their symbols apart from
/// those of other packages.
pub fn add(krate: &mut crate::ast::Crate, package: Option<&str>, interner: &mut Interner) {
    let package: String = package
        .unwrap_or("main")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let lowercase = interner.lookup("to_lowercase").is_some();
    let chars = interner.lookup("chars").is_some();
    let mut core = Parser::new(&source(&package, lowercase, chars), interner).parse_crate();
    krate.items.append(&mut core.items);
}

/// Leaves out the added methods that nothing calls.
pub fn remove_unused(bodies: Vec<MirBody>, interner: &Interner) -> Vec<MirBody> {
    let added = |name: Symbol| interner.resolve(name).starts_with(MODULE);
    let index: HashMap<Symbol, usize> =
        bodies.iter().enumerate().map(|(index, body)| (body.name, index)).collect();
    let mut waiting: Vec<usize> =
        (0..bodies.len()).filter(|index| !added(bodies[*index].name)).collect();
    let mut used: HashSet<usize> = waiting.iter().copied().collect();
    while let Some(next) = waiting.pop() {
        for name in functions_in(&bodies[next]) {
            if let Some(callee) = index.get(&name) {
                if used.insert(*callee) {
                    waiting.push(*callee);
                }
            }
        }
    }
    bodies
        .into_iter()
        .enumerate()
        .filter(|(index, _)| used.contains(index))
        .map(|(_, body)| body)
        .collect()
}

/// The functions that a body calls or uses as values.
fn functions_in(body: &MirBody) -> Vec<Symbol> {
    let mut names = Vec::new();
    let mut note = |operand: &Operand| {
        if let Operand::Constant(Constant { value: ConstValue::FnItem(name), .. }) = operand {
            names.push(*name);
        }
    };
    for block in &body.basic_blocks {
        for statement in &block.statements {
            let StatementKind::Assign(_, value) = &statement.kind else { continue };
            match value {
                Rvalue::Use(operand) | Rvalue::Cast(operand, _) | Rvalue::UnaryOp(_, operand) => note(operand),
                Rvalue::BinaryOp(_, left, right) => [left, right].into_iter().for_each(&mut note),
                Rvalue::Aggregate(_, parts) => parts.iter().for_each(&mut note),
                _ => {}
            }
        }
        if let Terminator::Call { func, args, .. } = &block.terminator {
            note(func);
            args.iter().for_each(&mut note);
        }
    }
    names
}
