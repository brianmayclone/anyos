//! What an argument can be while a formula is calculated.
use crate::{place::Area, sheet::SheetId, value::{Error, Value}};
use alloc::{rc::Rc, vec::Vec};

#[derive(Clone, Debug)]
pub(crate) enum Arg {
    One(Value),
    Area(SheetId, Area),
    /// Several areas, from `(A1:A2,C3)`
    Areas(Vec<(SheetId, Area)>),
    Many(Rc<Array>),
    /// Left out between two separators
    Missing,
}

/// Values in rows and columns. Whole columns of a sheet have more rows than are kept,
/// all of the others are equal to `rest`.
#[derive(Clone, Debug)]
pub(crate) struct Array {
    pub rows: u32,
    pub columns: u32,
    pub values: Vec<Value>,
    pub rest: Value,
}

impl Array {
    pub fn new(rows: u32, columns: u32, values: Vec<Value>) -> Self {
        debug_assert_eq!(rows as usize * columns as usize, values.len());
        Array { rows, columns, values, rest: Value::Empty }
    }
    pub fn one(value: Value) -> Self {
        Array::new(1, 1, alloc::vec![value])
    }
    /// How many rows are kept.
    pub fn kept(&self) -> u32 {
        self.values.len() as u32 / self.columns.max(1)
    }
    pub fn get(&self, row: u32, column: u32) -> &Value {
        if column >= self.columns || row >= self.rows {
            return &Value::Error(Error::NotAvailable);
        }
        self.values.get(row as usize * self.columns as usize + column as usize).unwrap_or(&self.rest)
    }
    /// The value for a place of a larger area: one row or column repeats, others end.
    pub fn spread(&self, row: u32, column: u32) -> Value {
        self.get(if self.rows == 1 { 0 } else { row }, if self.columns == 1 { 0 } else { column }).clone()
    }
    /// How often `rest` stands for values that are not kept.
    pub fn others(&self) -> u64 {
        (self.rows - self.kept()) as u64 * self.columns as u64
    }
    pub fn turned(&self) -> Array {
        let kept = self.kept();
        let mut values = Vec::with_capacity(self.values.len());
        for column in 0..self.columns {
            values.extend((0..kept).map(|row| self.get(row, column).clone()));
        }
        Array::new(self.columns, kept, values)
    }
}
