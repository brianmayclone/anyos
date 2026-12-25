//! Entries of a Win32 combo box: their order, texts, program data and the
//! searches over them. The native control only draws the labels.
extern crate alloc;
use alloc::{string::String, vec::Vec};
use libanyui_client as ui;
use libwxeui::*;

const LIMIT: usize = 128;
const TEXT_LIMIT: usize = 256;
const ERROR: u32 = u32::MAX; // CB_ERR

struct Item {
    text: String,
    data: [u32; 2],
}

pub struct Combo {
    list: ui::ComboBox,
    sorted: bool, // CBS_SORT
    items: Vec<Item>,
}

fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase)
}

impl Combo {
    pub fn new(list: ui::ComboBox, sorted: bool) -> Self {
        list.set_selected_index(None); // a new native control starts at entry 0
        Self { list, sorted, items: Vec::new() }
    }

    /// Show the entries again and keep the selection on `selected`.
    fn refresh(&self, selected: Option<u32>) {
        let labels = self.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>().join("|");
        self.list.set_items(&labels);
        if self.list.selected_index() != selected {
            self.list.set_selected_index(selected);
        }
    }

    /// `at` is `u32::MAX` for the end of the list.
    pub fn insert(&mut self, at: u32, text: &str, data: [u32; 2]) -> u32 {
        let index = if at == u32::MAX { self.items.len() } else { at as usize };
        // The native control separates its labels with this character.
        if index > self.items.len() || self.items.len() >= LIMIT
            || text.len() > TEXT_LIMIT || text.contains('|')
        {
            return ERROR;
        }
        let selected = self.list.selected_index();
        self.items.insert(index, Item { text: String::from(text), data });
        self.refresh(selected.map(|s| s + (s as usize >= index) as u32));
        index as u32
    }

    fn add(&mut self, text: &str) -> u32 {
        let at = if self.sorted {
            self.items.iter().position(|i| folded(&i.text).gt(folded(text))).map_or(u32::MAX, |i| i as u32)
        } else {
            u32::MAX
        };
        self.insert(at, text, [0; 2])
    }

    fn remove(&mut self, index: u32) -> u32 {
        if index as usize >= self.items.len() {
            return ERROR;
        }
        let selected = self.list.selected_index();
        self.items.remove(index as usize);
        self.refresh(selected.filter(|s| *s != index).map(|s| s - (s > index) as u32));
        self.items.len() as u32
    }

    /// Search after entry `after` and continue at the top. `u32::MAX` starts there.
    fn find(&self, after: u32, text: &str, exact: bool) -> u32 {
        let len = self.items.len();
        (0..len)
            .map(|i| (after.wrapping_add(1) as usize + i) % len)
            .find(|i| {
                let mut entry = folded(&self.items[*i].text);
                folded(text).all(|c| entry.next() == Some(c)) && (!exact || entry.next().is_none())
            })
            .map_or(ERROR, |i| i as u32)
    }

    fn select(&self, index: u32) -> u32 {
        let selection = ((index as usize) < self.items.len()).then_some(index);
        self.list.set_selected_index(selection);
        selection.unwrap_or(ERROR)
    }

    pub fn data(&self, index: u32) -> Option<[u32; 2]> {
        self.items.get(index as usize).map(|i| i.data)
    }

    /// One CB_ message. `buf` receives the text argument.
    pub fn message(&mut self, cmd: &Command, buf: &mut [u8]) -> Option<u32> {
        let [msg, w, lo, hi, ..] = cmd.args();
        Some(match msg {
            CB_ADDSTRING => self.add(cmd.read_text(buf)?),
            CB_INSERTSTRING => self.insert(w, cmd.read_text(buf)?, [0; 2]),
            CB_DELETESTRING => self.remove(w),
            CB_GETCOUNT => self.items.len() as u32,
            CB_GETCURSEL => self.list.selected_index().unwrap_or(ERROR),
            CB_SETCURSEL => self.select(w),
            CB_FINDSTRING => self.find(w, cmd.read_text(buf)?, false),
            CB_FINDSTRINGEXACT => self.find(w, cmd.read_text(buf)?, true),
            CB_SELECTSTRING => match self.find(w, cmd.read_text(buf)?, false) {
                ERROR => ERROR,
                index => self.select(index),
            },
            CB_RESETCONTENT => {
                self.items.clear();
                self.list.set_items("");
                self.list.set_selected_index(None);
                0
            }
            CB_SETITEMDATA => match self.items.get_mut(w as usize) {
                Some(item) => {
                    item.data = [lo, hi];
                    0
                }
                None => ERROR,
            },
            CB_GETLBTEXT => match self.items.get(w as usize) {
                Some(item) if cmd.set_text(&item.text) => 0,
                _ => ERROR,
            },
            _ => return None,
        })
    }
}
