// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Shows the tables of a Pages or Numbers file: `tables FILE`

use libiwork::grid::Grid;
use libiwork::value::{show, Signs, Value};

fn main() {
    let file = std::env::args().nth(1).expect("tables FILE");
    let store = libiwork::Store::open(std::fs::read(file).unwrap()).unwrap();
    println!("{:?}", store.app());
    for id in store.all(&[libiwork::kind::TABLE, libiwork::kind::TEXT_TABLE]) {
        let grid = Grid::read(&store, id).unwrap();
        println!("table {id}: {} rows, {} columns, joined {:?}", grid.rows.len(), grid.columns.len(), grid.areas);
        for ((row, column), cell) in grid.cells.iter().filter(|(_, cell)| cell.value != Value::Empty) {
            let formula = if cell.formula.is_some() { " formula" } else { "" };
            println!("  {row},{column}: {:?} {:?}{formula}", show(&cell.value, cell.format, Signs::default()), cell.value);
        }
    }
}
