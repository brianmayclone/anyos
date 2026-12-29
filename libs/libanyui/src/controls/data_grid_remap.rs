//! Preserve independent selection state across data row changes.

use super::DataGrid;

impl DataGrid {
    pub(super) fn resize_selection(&mut self) {
        self.ensure_selection_bits();
        // A shorter grid can still use the same last byte.
        let tail = self.row_count % 8;
        if tail != 0 {
            self.selected_rows[self.row_count / 8] &= (1 << tail) - 1;
        }
        if self.base.state as usize >= self.row_count {
            self.base.state = u32::MAX;
        }
        self.anchor_row = self.anchor_row.filter(|&row| row < self.row_count);
    }

    pub(super) fn ensure_selection_bits(&mut self) {
        let bytes_needed = (self.row_count + 7) / 8;
        self.selected_rows.resize(bytes_needed, 0);
    }

    /// Move selection state by data row. Validate the entire mapping before
    /// changing the grid, even for rows without a selection bit.
    pub(crate) fn remap_selection(&mut self, positions: &[u32]) -> bool {
        if positions.len() > self.row_count {
            return false;
        }
        if positions.len() == self.row_count
            && positions.iter().enumerate().all(|(i, &new)| new as usize == i)
        {
            return true;
        }
        let mut used = alloc::vec![false; self.row_count];
        for &target in positions {
            if target == u32::MAX {
                continue;
            }
            let Some(seen) = used.get_mut(target as usize) else { return false };
            if *seen {
                return false;
            }
            *seen = true;
        }

        let target = |old: usize| positions.get(old).copied().filter(|&i| i != u32::MAX);
        let mut marks = alloc::vec![0u8; (self.row_count + 7) / 8];
        for (old, &new) in positions.iter().enumerate() {
            if new != u32::MAX && self.is_row_selected(old) {
                marks[new as usize / 8] |= 1 << (new % 8);
            }
        }
        self.selected_rows = marks;
        self.anchor_row = self.anchor_row.and_then(target).map(|i| i as usize);
        self.base.state = target(self.base.state as usize).unwrap_or(u32::MAX);
        self.base.mark_dirty();
        true
    }
}
