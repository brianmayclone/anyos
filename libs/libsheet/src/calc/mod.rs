//! Keeps the results right.
use crate::workbook::Workbook;

/// What depends on what.
#[derive(Clone, Debug, Default)]
pub struct Links {}

impl Workbook {
    pub(crate) fn link_all(&mut self) {}
    pub fn calculate_all(&mut self) {}
    pub(crate) fn calculate_volatile(&mut self) {}
}
