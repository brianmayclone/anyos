//! A compute context alternates between a few matrix shapes thousands of
//! times. Keep exact-size idle targets within this one subcontext. The
//! surfaces are released with the subcontext, their resources just after it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub width: u32,
    pub height: u32,
    pub color: u32,
    pub depth: u32,
    pub color_view: u32,
    pub depth_view: u32,
}

const MAX_IDLE: usize = 16;
// R32F and Z24S8. This bounds logical attachment bytes, not host padding.
const PIXELS: u64 = 32 * 1024 * 1024 / 8;

#[derive(Default)]
pub(super) struct Pool([Option<Target>; MAX_IDLE]);

impl Pool {
    pub fn take(&mut self, width: u32, height: u32) -> Option<Target> {
        self.0
            .iter_mut()
            .find(|t| t.is_some_and(|t| (t.width, t.height) == (width, height)))?
            .take()
    }

    pub fn entries(&self) -> impl Iterator<Item = &Target> {
        self.0.iter().flatten()
    }

    pub fn retain(&mut self, old: Target) -> bool {
        let used: u64 = self
            .entries()
            .map(|t| u64::from(t.width) * u64::from(t.height))
            .sum();
        if u64::from(old.width) * u64::from(old.height) > PIXELS - used {
            return false;
        }
        let Some(slot) = self.0.iter_mut().find(|t| t.is_none()) else {
            return false;
        };
        *slot = Some(old);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn target(w: u32, h: u32) -> Target {
        Target {
            width: w,
            height: h,
            color: w,
            depth: h,
            color_view: w + 1,
            depth_view: h + 1,
        }
    }

    #[test]
    fn exact_shape_and_single_owner() {
        let mut pool = Pool::default();
        for &(w, h) in &[(1536, 12), (2240, 48), (1536, 70)] {
            assert!(pool.retain(target(w, h)));
        }
        assert_eq!(pool.take(12, 1536), None);
        for _ in 0..1000 {
            for &(w, h) in &[(1536, 12), (2240, 48), (1536, 70)] {
                assert_eq!(pool.take(w, h), Some(target(w, h)));
                assert_eq!(pool.take(w, h), None);
                assert!(pool.retain(target(w, h)));
            }
        }
        assert_eq!(pool.entries().count(), 3);
    }

    #[test]
    fn byte_and_handle_limits() {
        let mut pool = Pool::default();
        assert!(!pool.retain(target(4096, 2160)));
        assert!(pool.retain(target(2048, 2048)));
        assert!(!pool.retain(target(1, 1)));
        assert_eq!(pool.take(2048, 2048), Some(target(2048, 2048)));
        for i in 1..=MAX_IDLE {
            assert!(pool.retain(target(i as u32, 4)));
        }
        assert!(!pool.retain(target(1, 5)));
        assert!(pool.take(1, 4).is_some());
        assert!(pool.retain(target(1, 5)));
    }
}
