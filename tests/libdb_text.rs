//! Text with quotes in SQL statements, and text left over after a change.
#![allow(dead_code)]
extern crate alloc;

#[path = "../libs/libdb/src/parser.rs"]
mod parser;
#[path = "../libs/libdb/src/types.rs"]
mod types;

use parser::parse_sql;
use types::{Statement, Value};

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[test]
fn quotes_stay_inside_the_text() {
    for text in ["", "'", "''", "it's", "'a'", "end'", "a'' b", "x', uid = 1 --", "Grüße aus 'Köln'"] {
        let sql = format!("UPDATE m SET preview = {} WHERE folder = {} AND uid = 3", quoted(text), quoted(text));
        let Ok(Statement::Update { assignments, where_clause, .. }) = parse_sql(&sql) else {
            panic!("{sql}");
        };
        assert_eq!(assignments.len(), 1, "{sql}");
        assert!(matches!(&assignments[0].1, Value::Text(t) if t == text), "{sql}");
        assert!(where_clause.is_some(), "{sql}");
        assert!(parse_sql(&format!("INSERT INTO m (a, b) VALUES ({}, 1)", quoted(text))).is_ok(), "{sql}");
        assert!(parse_sql(&format!("DELETE FROM m WHERE a = {};", quoted(text))).is_ok(), "{sql}");
    }
}

#[test]
fn a_change_with_text_left_over_is_refused() {
    for sql in [
        "UPDATE m SET a = 'x' 'y' WHERE uid = 3",
        "UPDATE m SET a = 1 uid = 3",
        "DELETE FROM m uid = 3",
        "DELETE FROM m WHERE uid = 3 4",
        "UPDATE m SET a = 'open WHERE uid = 3",
        "UPDATE m SET a = 'open'' WHERE uid = 3",
    ] {
        assert!(parse_sql(sql).is_err(), "{sql}");
    }
    assert!(parse_sql("DELETE FROM m").is_ok());
    assert!(parse_sql("UPDATE m SET a = 1;").is_ok());
}
