//! Entering a date or time by keyboard: digits fill one part after the other.
//! A field of a web page may stay empty in parts, a field of an app never does.

use super::date_time_picker::{days_in_month, pack, unpack, DateTimePicker, Segment};
use crate::control::{EVENT_KEY, MOD_SHIFT};

impl DateTimePicker {
    /// The owner wants to know when Tab leaves this field.
    pub(crate) fn captures_tab(&self) -> bool {
        self.capture_tab && self.text_base.base.get_callback(EVENT_KEY).is_some()
    }

    /// Whether Tab in this direction has no further part to go to.
    pub(crate) fn tab_leaves(&self, modifiers: u32) -> bool {
        if modifiers & MOD_SHIFT != 0 {
            self.active_segment == 0
        } else {
            self.active_segment + 1 >= self.segment_count()
        }
    }

    /// Go to a part of the date. Its first digit replaces what was there.
    pub(super) fn select_segment(&mut self, index: u8) {
        self.settle();
        self.active_segment = index.min(self.segment_count() - 1);
    }

    pub(super) fn next_segment(&mut self) {
        self.select_segment(self.active_segment + 1);
    }

    /// A half typed part becomes a possible one.
    fn settle(&mut self) {
        let (year, mut month, mut day, hour, minute) = unpack(self.text_base.base.state);
        if self.typed > 0 {
            match self.segment_at(self.active_segment) {
                Segment::Day => day = day.max(1),
                Segment::Month => month = month.max(1),
                _ => {}
            }
        }
        self.typed = 0;
        self.text_base.base.state = pack(year, month, day, hour, minute);
    }

    /// The date is complete, now its day has to fit the month. Any earlier the
    /// month or the year may still be the old one. Whether this changed it.
    pub(super) fn finish(&mut self) -> bool {
        let before = self.text_base.base.state;
        self.settle();
        let (year, month, day, hour, minute) = unpack(self.text_base.base.state);
        self.text_base.base.state = pack(year, month, day.min(days_in_month(month, year)), hour, minute);
        self.text_base.base.state != before
    }

    /// Without this an app would get a date with a day but no month.
    pub(super) fn whole_date(&self, month: &mut u32, day: &mut u32) {
        if !self.capture_tab {
            *month = (*month).max(1);
            *day = (*day).max(1);
        }
    }

    pub(super) fn type_digit(&mut self, digit: u32) {
        let (mut year, mut month, mut day, mut hour, mut minute) = unpack(self.text_base.base.state);
        self.whole_date(&mut month, &mut day);
        let segment = self.segment_at(self.active_segment);
        let (value, max, digits) = match segment {
            Segment::Day => (&mut day, 31, 2),
            Segment::Month => (&mut month, 12, 2),
            Segment::Year => (&mut year, 4095, 4),
            Segment::Hour => (&mut hour, 23, 2),
            Segment::Minute => (&mut minute, 59, 2),
        };
        let joined = if self.typed == 0 { digit } else { self.entered * 10 + digit };
        self.entered = if joined <= max { joined } else { digit };
        *value = self.entered;
        self.typed += 1;
        // No second digit can follow, as after a 4 for the day.
        let full = self.typed == digits || digits == 2 && self.entered * 10 > max;
        self.whole_date(&mut month, &mut day);
        self.text_base.base.state = pack(year, month, day, hour, minute);
        if full {
            if segment == Segment::Year {
                self.finish();
            }
            self.next_segment();
        }
    }

    /// Empty the current part again. Only a web page knows such dates.
    pub(super) fn clear_segment(&mut self) -> bool {
        if !self.capture_tab {
            return false;
        }
        let (mut year, mut month, mut day, mut hour, mut minute) = unpack(self.text_base.base.state);
        match self.segment_at(self.active_segment) {
            Segment::Day => day = 0,
            Segment::Month => month = 0,
            Segment::Year => year = 0,
            Segment::Hour => hour = 0,
            Segment::Minute => minute = 0,
        }
        self.typed = 0;
        self.text_base.base.state = pack(year, month, day, hour, minute);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Control, ControlBase, TextControlBase, KEY_BACKSPACE, KEY_ENTER, KEY_TAB};

    fn picker(mode: &[u8], page: bool) -> DateTimePicker {
        let base = ControlBase::new(1, 0, 0, 0, 200, 28);
        let mut field = DateTimePicker::new(TextControlBase::new(base).with_text(mode));
        field.capture_tab = page;
        field
    }

    fn keys(field: &mut DateTimePicker, text: &str) {
        for ch in text.chars() {
            field.handle_key_down(0, ch as u32, 0);
        }
    }

    fn value(field: &DateTimePicker) -> (u32, u32, u32, u32, u32) {
        unpack(field.text_base.base.state)
    }

    #[test]
    fn a_date_can_be_typed_in_one_go() {
        for page in [false, true] {
            let mut field = picker(b"date", page);
            keys(&mut field, "31122026");
            assert_eq!(value(&field), (2026, 12, 31, 0, 0));
            field.select_segment(0);
            keys(&mut field, "5.4.2027");
            assert_eq!(value(&field), (2027, 4, 5, 0, 0));
            field.select_segment(0);
            keys(&mut field, "0102");
            assert_eq!(value(&field), (2027, 2, 1, 0, 0));
        }
        let mut field = picker(b"datetime", true);
        keys(&mut field, "010220270905");
        assert_eq!(value(&field), (2027, 2, 1, 9, 5));
        let mut field = picker(b"time", true);
        keys(&mut field, "7:30");
        assert_eq!(value(&field), (0, 0, 0, 7, 30));
    }

    #[test]
    fn the_day_fits_the_month_once_the_year_is_complete() {
        let mut field = picker(b"date", true);
        keys(&mut field, "29022028");
        assert_eq!(value(&field), (2028, 2, 29, 0, 0));
        field.select_segment(0);
        keys(&mut field, "31022027");
        assert_eq!(value(&field), (2027, 2, 28, 0, 0));
        // The old month does not limit the new day.
        field.select_segment(0);
        keys(&mut field, "31122027");
        assert_eq!(value(&field), (2027, 12, 31, 0, 0));
    }

    #[test]
    fn a_day_corrected_on_the_way_out_is_reported() {
        for (key, consumed) in [(KEY_TAB, false), (KEY_ENTER, true)] {
            let mut field = picker(b"date", false);
            keys(&mut field, "31032027");
            field.select_segment(1);
            keys(&mut field, "02");
            assert_eq!(value(&field), (2027, 2, 31, 0, 0));
            let left = field.handle_key_down(key, 0, 0);
            assert_eq!(value(&field), (2027, 2, 28, 0, 0));
            assert!(left.fire_change && left.consumed == consumed);
            assert!(!field.handle_key_down(key, 0, 0).fire_change);
        }
    }

    #[test]
    fn only_a_page_has_dates_with_empty_parts() {
        let mut field = picker(b"date", true);
        keys(&mut field, "31");
        assert_eq!(value(&field), (0, 0, 31, 0, 0));
        field.select_segment(0);
        field.handle_key_down(KEY_BACKSPACE, 8, 0);
        assert_eq!(value(&field), (0, 0, 0, 0, 0));
        let mut field = picker(b"date", false);
        keys(&mut field, "31");
        assert_eq!(value(&field), (0, 1, 31, 0, 0));
    }

    #[test]
    fn tab_goes_through_the_parts_in_both_directions() {
        let mut field = picker(b"date", false);
        for (modifiers, places) in [(0, [1, 2]), (MOD_SHIFT, [1, 0])] {
            for place in places {
                assert!(field.handle_key_down(KEY_TAB, 9, modifiers).consumed);
                assert_eq!(field.active_segment, place);
            }
            assert!(field.tab_leaves(modifiers));
            assert!(!field.handle_key_down(KEY_TAB, 9, modifiers).consumed);
        }
    }

    #[test]
    fn shift_tab_enters_at_the_last_part() {
        let mut field = picker(b"date", true);
        // Other tests of this process read the switch as well, so put it back.
        crate::control::set_focus_from_end(true);
        field.handle_focus();
        crate::control::set_focus_from_end(false);
        assert_eq!(field.active_segment, 2);
        assert!(!field.tab_leaves(MOD_SHIFT));
        field.handle_focus();
        assert_eq!(field.active_segment, 0);
    }
}
