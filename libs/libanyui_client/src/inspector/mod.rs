//! The panel on the right of a document that shows and changes what is selected.
//!
//! ```ignore
//! let inspector = Inspector::new(&window);            // before the document with DOCK_FILL
//! inspector.page("style", t("Style"), |page| {
//!     let letters = page.group(t("Font"));
//!     let size = letters.number(t("Size"), "pt", 100, 40000, 100);
//!     size.on_changed(|hundredths| ...);
//! });
//! inspector.show(&["style", "layout"]);               // after each other selection
//! ```
//!
//! A page is built when it is shown for the first time, so a program does not
//! wait at its start for pages that nobody opens.

mod amount;
mod group;
mod number;

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

pub use group::Group;
pub use number::Number;

use crate::{theme, Container, Control, ScrollView, SegmentedControl, View, Widget, DOCK_FILL, DOCK_LEFT, DOCK_RIGHT, DOCK_TOP};

pub const WIDTH: u32 = 268;

#[derive(Clone)]
pub struct Inspector {
    inner: Rc<Inner>,
}

struct Inner {
    panel: View,
    visible: Cell<bool>,
    head: View,
    tabs: SegmentedControl,
    pages: RefCell<Vec<Entry>>,
    /// The pages for the current selection, as numbers of `pages`.
    shown: RefCell<Vec<usize>>,
    /// What the user chose last. It comes back with the next selection that has it.
    wanted: Cell<Option<usize>>,
    open: Cell<Option<usize>>,
    told: RefCell<Option<Box<dyn FnMut(&'static str)>>>,
}

type Build = Box<dyn FnOnce(&Page)>;

struct Entry {
    key: &'static str,
    title: String,
    page: Option<Page>,
    build: Option<Build>,
}

/// One of the pages, with groups below each other. It scrolls by itself.
#[derive(Clone)]
pub struct Page {
    scroll: ScrollView,
    body: View,
    /// No group is there yet.
    first: Rc<Cell<bool>>,
}

impl Page {
    fn new(panel: &View) -> Self {
        let tc = theme::colors();
        let scroll = ScrollView::new();
        scroll.set_dock(DOCK_FILL);
        scroll.set_color(tc.window_bg);
        let body = View::new();
        body.set_dock(DOCK_TOP);
        body.set_auto_size(true);
        body.set_color(tc.window_bg);
        body.set_padding(0, 4, 0, 16);
        scroll.add(&body);
        panel.add(&scroll);
        Self { scroll, body, first: Rc::new(Cell::new(true)) }
    }

    /// An open group. The user can fold it.
    pub fn group(&self, title: &str) -> Group {
        Group::new(&self.body, title, true, self.first.replace(false))
    }

    /// For what is rarely needed.
    pub fn folded_group(&self, title: &str) -> Group {
        Group::new(&self.body, title, false, self.first.replace(false))
    }

    /// Something of the program's own between the groups. Give it a height.
    pub fn add(&self, view: &impl Widget) {
        self.body.add(view);
        Control::from_id(view.id()).set_dock(DOCK_TOP);
    }
}

impl Inspector {
    /// Docks at the right edge. Call it before the document is added.
    pub fn new(parent: &Container) -> Self {
        let tc = theme::colors();
        let panel = View::new();
        panel.set_dock(DOCK_RIGHT);
        panel.set_size(WIDTH, 200);
        panel.set_color(tc.window_bg);
        let edge = View::new();
        edge.set_dock(DOCK_LEFT);
        edge.set_size(1, 200);
        edge.set_color(tc.separator);
        panel.add(&edge);
        let head = View::new();
        head.set_dock(DOCK_TOP);
        head.set_size(WIDTH, 44);
        let tabs = SegmentedControl::new("");
        tabs.set_dock(DOCK_FILL);
        tabs.set_margin(12, 8, 12, 8);
        tabs.set_font_size(12);
        head.add(&tabs);
        panel.add(&head);
        parent.add(&panel);
        let inner = Rc::new(Inner {
            panel,
            visible: Cell::new(true),
            head,
            tabs,
            pages: RefCell::default(),
            shown: RefCell::default(),
            wanted: Cell::new(None),
            open: Cell::new(None),
            told: RefCell::new(None),
        });
        let own = Rc::downgrade(&inner);
        inner.tabs.on_active_changed(move |event| {
            let Some(inner) = own.upgrade() else { return };
            let chosen = inner.shown.borrow().get(event.index as usize).copied();
            if let Some(number) = chosen {
                inner.wanted.set(Some(number));
                inner.open_page(number);
            }
        });
        Self { inner }
    }

    /// Adds a page. `build` runs when it is shown for the first time.
    pub fn page(&self, key: &'static str, title: &str, build: impl FnOnce(&Page) + 'static) {
        let entry = Entry { key, title: String::from(title), page: None, build: Some(Box::new(build)) };
        self.inner.pages.borrow_mut().push(entry);
    }

    /// Shows these pages, in the order in which they were added. The page that
    /// the user has chosen stays open if it is among them.
    pub fn show(&self, keys: &[&str]) {
        let inner = &self.inner;
        let pages: Vec<usize> = {
            let all = inner.pages.borrow();
            all.iter().enumerate().filter(|(_, p)| keys.contains(&p.key)).map(|(n, _)| n).collect()
        };
        if *inner.shown.borrow() == pages {
            return;
        }
        let titles: Vec<String> = pages.iter().map(|n| inner.pages.borrow()[*n].title.clone()).collect();
        let place = inner.wanted.get().and_then(|w| pages.iter().position(|n| *n == w)).unwrap_or(0);
        let open = pages.get(place).copied();
        *inner.shown.borrow_mut() = pages;
        inner.tabs.set_text(&titles.join("|"));
        inner.tabs.set_state(place as u32);
        // One page alone needs no choice.
        inner.head.set_visible(titles.len() > 1);
        match open {
            Some(number) => inner.open_page(number),
            None => inner.close_page(),
        }
    }

    /// Opens a page as if the user had chosen it, if it is shown now.
    pub fn choose(&self, key: &str) {
        let number = self.inner.pages.borrow().iter().position(|p| p.key == key);
        let place = number.and_then(|n| self.inner.shown.borrow().iter().position(|s| *s == n));
        if let (Some(number), Some(place)) = (number, place) {
            self.inner.wanted.set(Some(number));
            self.inner.tabs.set_state(place as u32);
            self.inner.open_page(number);
        }
    }

    /// The key of the open page.
    pub fn open_page(&self) -> Option<&'static str> {
        self.inner.open.get().map(|n| self.inner.pages.borrow()[n].key)
    }

    /// Called when another page opens. It may have been built just now, so its
    /// fields need their values.
    pub fn on_page(&self, f: impl FnMut(&'static str) + 'static) {
        *self.inner.told.borrow_mut() = Some(Box::new(f));
    }

    pub fn set_visible(&self, visible: bool) {
        self.inner.visible.set(visible);
        self.inner.panel.set_visible(visible);
    }

    pub fn is_visible(&self) -> bool {
        self.inner.visible.get()
    }
}

impl Inner {
    fn close_page(&self) {
        if let Some(before) = self.open.take() {
            if let Some(page) = &self.pages.borrow()[before].page {
                page.scroll.set_visible(false);
            }
        }
    }

    fn open_page(&self, number: usize) {
        if self.open.get() == Some(number) {
            return;
        }
        self.close_page();
        let build = self.pages.borrow_mut()[number].build.take();
        if let Some(build) = build {
            let page = Page::new(&self.panel);
            build(&page);
            self.pages.borrow_mut()[number].page = Some(page);
        }
        let key = {
            let pages = self.pages.borrow();
            if let Some(page) = &pages[number].page {
                page.scroll.set_visible(true);
            }
            pages[number].key
        };
        self.open.set(Some(number));
        let tell = self.told.borrow_mut().take();
        if let Some(mut tell) = tell {
            tell(key);
            self.told.borrow_mut().get_or_insert(tell);
        }
    }
}
