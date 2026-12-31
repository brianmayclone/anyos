//! Writes a tree as text again.
use super::{names, Expr, File, Grammar, Operator, Words};
use crate::{place::Point, sheet::SheetId, value::Value, workbook::Workbook};
use alloc::string::String;

pub(super) fn write(book: &Workbook, tree: &Expr, grammar: Grammar) -> String {
    let mut text = String::new();
    part(book, tree, grammar, &mut text);
    text
}

/// Whether a name of a sheet needs quotes in a formula.
fn needs_quotes(name: &str) -> bool {
    name.is_empty()
        || name.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || name.contains(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        // Looks like a cell, R1C1 or a word of its own
        || Point::read(name).is_some_and(|(_, rest)| rest.is_empty())
        || matches!(name.as_bytes()[0], b'r' | b'R' | b'c' | b'C') && name.bytes().skip(1).all(|b| b.is_ascii_digit() || matches!(b, b'r' | b'R' | b'c' | b'C'))
        || names::boolean(name, Words::English).or(names::boolean(name, Words::German)).is_some()
}

fn sheet_name(book: &Workbook, sheet: Option<SheetId>, grammar: Grammar, to: &mut String) {
    let ods = grammar.file == File::Ods;
    if let Some(id) = sheet {
        let name = book.sheet(id).map_or("#REF!", |s| s.name());
        if ods {
            to.push('$');
        }
        if (needs_quotes(name) || ods && name.contains('.')) && name != "#REF!" {
            to.push('\'');
            to.push_str(&name.replace('\'', "''"));
            to.push('\'');
        } else {
            to.push_str(name);
        }
        if !ods {
            to.push('!');
        }
    }
    if ods {
        to.push('.');
    }
}

fn reference(book: &Workbook, sheet: Option<SheetId>, one: Point, other: Option<Point>, how: fn(Point, &mut String), grammar: Grammar, to: &mut String) {
    let ods = grammar.file == File::Ods;
    if ods {
        to.push('[');
    }
    sheet_name(book, sheet, grammar, to);
    how(one, to);
    if let Some(other) = other {
        to.push_str(if ods { ":." } else { ":" });
        how(other, to);
    }
    if ods {
        to.push(']');
    }
}

fn quoted(text: &str, to: &mut String) {
    to.push('"');
    to.push_str(&text.replace('"', "\"\""));
    to.push('"');
}

fn number(number: f64, grammar: Grammar, to: &mut String) {
    let text = libnumfmt::exact(number);
    to.push_str(&if grammar.decimal == '.' { text } else { text.replace('.', grammar.decimal.encode_utf8(&mut [0; 4])) });
}

pub(crate) fn operator(operator: Operator, grammar: Grammar) -> &'static str {
    match operator {
        Operator::Add => "+",
        Operator::Subtract => "-",
        Operator::Multiply => "*",
        Operator::Divide => "/",
        Operator::Power => "^",
        Operator::Join => "&",
        Operator::Equal => "=",
        Operator::Not => "<>",
        Operator::Less => "<",
        Operator::LessEqual => "<=",
        Operator::Greater => ">",
        Operator::GreaterEqual => ">=",
        Operator::Common if grammar.file == File::Ods => "!",
        Operator::Common => " ",
        Operator::Union if grammar.file == File::Ods => "~",
        Operator::Union if grammar.separator == ',' => ",",
        Operator::Union => ";",
    }
}

fn part(book: &Workbook, tree: &Expr, grammar: Grammar, to: &mut String) {
    match tree {
        Expr::Number(n) => number(*n, grammar, to),
        Expr::Text(text) => quoted(text, to),
        Expr::Bool(value) => boolean(*value, grammar, to),
        Expr::Error(error) => to.push_str(names::error(*error, grammar.words)),
        Expr::Missing => {}
        Expr::Cell(sheet, point) => reference(book, *sheet, *point, None, Point::write, grammar, to),
        Expr::Area(sheet, one, other) => reference(book, *sheet, *one, Some(*other), Point::write, grammar, to),
        Expr::Columns(sheet, one, other) => reference(book, *sheet, *one, Some(*other), Point::write_column, grammar, to),
        Expr::Rows(sheet, one, other) => reference(book, *sheet, *one, Some(*other), Point::write_row, grammar, to),
        Expr::Name(sheet, name) => {
            if sheet.is_some() && grammar.file != File::Ods {
                sheet_name(book, *sheet, grammar, to);
            }
            to.push_str(name);
        }
        Expr::Array(_, columns, values) => {
            let (next, row) = match (grammar.file, grammar.separator) {
                (File::Ods, _) => (';', '|'),
                (_, ',') => (',', ';'),
                _ => ('.', ';'),
            };
            to.push('{');
            for (at, value) in values.iter().enumerate() {
                if at > 0 {
                    to.push(if at % *columns as usize == 0 { row } else { next });
                }
                match value {
                    Value::Number(n) => number(*n, grammar, to),
                    Value::Text(text) => quoted(text, to),
                    Value::Bool(value) => boolean(*value, grammar, to),
                    Value::Error(error) => to.push_str(names::error(*error, grammar.words)),
                    Value::Empty => to.push('0'),
                }
            }
            to.push('}');
        }
        Expr::Call(function, arguments) => {
            function.write_name(grammar, to);
            list(book, arguments, grammar, to);
        }
        Expr::Unknown(name, arguments) => {
            let short = name.strip_prefix("_XLFN.").map(|n| n.strip_prefix("_XLWS.").unwrap_or(n));
            match short {
                Some(short) if grammar.file == File::Xlsx => {
                    to.push_str(if name.contains("_XLWS.") { "_xlfn._xlws." } else { "_xlfn." });
                    to.push_str(short);
                }
                Some(short) => to.push_str(short),
                None => to.push_str(name),
            }
            list(book, arguments, grammar, to);
        }
        Expr::Minus(one) => {
            to.push('-');
            part(book, one, grammar, to);
        }
        Expr::Plus(one) => {
            to.push('+');
            part(book, one, grammar, to);
        }
        Expr::Percent(one) => {
            part(book, one, grammar, to);
            to.push('%');
        }
        Expr::Two(two, one, other) => {
            part(book, one, grammar, to);
            to.push_str(operator(*two, grammar));
            part(book, other, grammar, to);
        }
        Expr::Paren(one) => {
            to.push('(');
            part(book, one, grammar, to);
            to.push(')');
        }
    }
}

fn boolean(value: bool, grammar: Grammar, to: &mut String) {
    // OpenFormula has functions for them
    to.push_str(names::boolean_name(value, grammar.words));
    if grammar.file == File::Ods {
        to.push_str("()");
    }
}

fn list(book: &Workbook, arguments: &[Expr], grammar: Grammar, to: &mut String) {
    to.push('(');
    for (at, argument) in arguments.iter().enumerate() {
        if at > 0 {
            to.push(grammar.separator);
        }
        part(book, argument, grammar, to);
    }
    to.push(')');
}
