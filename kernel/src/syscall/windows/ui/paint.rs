//! Client damage awaiting a coalesced WM_PAINT. A desktop owns its HWNDs.
//! Invalidating an area adds it to the union. Validating removes only that
//! intersection, even when it cuts a hole through multiple rectangles.
extern crate alloc;
use alloc::vec::Vec;

type Rect = [i32; 4];
const LIMIT: usize = 2048;

#[derive(Default)]
pub(super) struct Damage(Vec<(u32, Rect, bool)>);

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let r = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

impl Damage {
    pub(super) fn clear(&mut self, hwnd: u32) {
        self.0.retain(|(h, _, _)| *h != hwnd);
    }

    pub(super) fn pending(&self, hwnd: u32) -> bool {
        self.0.iter().any(|(h, _, _)| *h == hwnd)
    }

    // Removing WM_PAINT consumes the notification, not its update region.
    // Keep the rectangles queryable until BeginPaint or ValidateRect.
    pub(super) fn ready(&self, hwnd: u32) -> bool {
        self.0
            .iter()
            .any(|&(h, _, delivered)| h == hwnd && !delivered)
    }

    pub(super) fn delivered(&mut self, hwnd: u32) {
        for (h, _, delivered) in &mut self.0 {
            if *h == hwnd {
                *delivered = true;
            }
        }
    }

    pub(super) fn snapshot(&self, hwnd: u32) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        for &(h, rect, _) in &self.0 {
            if h == hwnd {
                bytes.try_reserve(16).ok()?;
                for value in rect {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        Some(bytes)
    }

    fn push(&mut self, hwnd: u32, rect: Rect, delivered: bool) -> Option<()> {
        if self.0.len() >= LIMIT {
            return None;
        }
        self.0.try_reserve(1).ok()?;
        self.0.push((hwnd, rect, delivered));
        Some(())
    }

    // On allocation failure keep the old damage rather than lose an update.
    pub(super) fn update(
        &mut self,
        hwnd: u32,
        bounds: Rect,
        area: Option<Rect>,
        validate: bool,
    ) -> Option<()> {
        if validate && area.is_none() {
            self.clear(hwnd);
            return Some(());
        }
        let Some(r) = intersect(bounds, area.unwrap_or(bounds)) else {
            return Some(());
        };
        if !validate {
            if let Some((_, _, delivered)) = self
                .0
                .iter_mut()
                .find(|(h, old, _)| *h == hwnd && intersect(*old, r) == Some(r))
            {
                *delivered = false;
                return Some(());
            }
            // Reuse a covered slot if possible, including at the limit.
            let mut found = false;
            self.0.retain_mut(|(h, old, delivered)| {
                if *h != hwnd || intersect(*old, r) != Some(*old) {
                    return true;
                }
                if found {
                    return false;
                }
                found = true;
                *old = r;
                *delivered = false;
                true
            });
            return if found {
                Some(())
            } else {
                self.push(hwnd, r, false)
            };
        }
        if !self.pending(hwnd) {
            return Some(());
        }
        let mut next = Self::default();
        for &(h, rect, delivered) in &self.0 {
            let Some([l, t, r, b]) = intersect(rect, r).filter(|_| h == hwnd) else {
                next.push(h, rect, delivered)?;
                continue;
            };
            let [x, y, w, z] = rect;
            for piece in [[x, y, w, t], [x, b, w, z], [x, t, l, b], [r, t, w, b]] {
                if piece[0] < piece[2] && piece[1] < piece[3] {
                    next.push(h, piece, delivered)?;
                }
            }
        }
        *self = next;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLIENT: Rect = [0, 0, 100, 200];
    #[test]
    fn holes_clip_and_preserve_other_windows() {
        let mut d = Damage::default();
        d.update(1, CLIENT, Some([-20, 200, 201, 202]), false)
            .unwrap();
        assert!(!d.pending(1));
        d.update(1, CLIENT, None, false).unwrap();
        d.update(2, CLIENT, None, false).unwrap();
        d.update(1, CLIENT, Some([25, 50, 75, 150]), true).unwrap();
        assert_eq!(d.0.len(), 5);
        for r in [[0, 0, 50, 200], [50, 0, 100, 200]] {
            d.update(1, CLIENT, Some(r), true).unwrap();
        }
        assert!(!d.pending(1));
        assert!(d.pending(2));
        d.update(2, CLIENT, None, true).unwrap();
        assert!(!d.pending(2));
    }
    #[test]
    fn delivered_region_survives_removal_and_wakes_on_reinvalidation() {
        let mut d = Damage::default();
        d.update(1, CLIENT, None, false).unwrap();
        assert!(d.ready(1));
        d.delivered(1);
        assert!(d.pending(1) && !d.ready(1));
        d.update(1, CLIENT, Some([25, 50, 75, 150]), true).unwrap();
        assert_eq!(d.snapshot(1).unwrap().len(), 4 * 16);
        assert!(!d.ready(1));
        d.update(1, CLIENT, Some([0, 0, 5, 5]), false).unwrap();
        assert!(d.ready(1));
        d.update(1, CLIENT, None, true).unwrap();
        assert!(d.snapshot(1).unwrap().is_empty());
    }
    #[test]
    fn bounded_and_atomic() {
        let mut d = Damage::default();
        for id in 1..=LIMIT as u32 {
            d.update(id, CLIENT, None, false).unwrap();
        }
        d.update(1, CLIENT, None, false).unwrap();
        assert!(d.update(1, CLIENT, Some([2, 2, 4, 4]), true).is_none());
        assert_eq!(d.0[0], (1, CLIENT, false));
        assert_eq!(d.0.len(), LIMIT);
    }
}
