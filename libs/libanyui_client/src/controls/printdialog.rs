//! The dialog before printing: pages, copies, paper. The program makes the PDF.
use crate::{form, set_timer, kill_timer, theme, DropDown, Label, TextField, Widget, Window};
use crate::{DOCK_FILL, DOCK_LEFT, DOCK_RIGHT, KEY_ENTER, KEY_ESCAPE, WIN_FLAG_NOT_RESIZABLE, WIN_FLAG_NO_MAXIMIZE, WIN_FLAG_NO_MINIMIZE};
use alloc::{format, rc::Rc, string::String};
use anyos_std::{i18n::t, printing, process::Thread};
use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

/// Name, width and height in points, upright.
pub const PAPERS: [(&str, f64, f64); 5] =
    [("A4", 595.28, 841.89), ("A3", 841.89, 1190.55), ("A5", 419.53, 595.28), ("Letter", 612., 792.), ("Legal", 612., 1008.)];
const MOST_COPIES: u32 = 8;
const MOST_PAGES: u32 = 9999;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PrintTarget {
    Printer,
    /// The user wants a PDF file. Ask for its name with `FileDialog`.
    Pdf,
}

/// What the dialog shows first, and what the user has chosen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PrintOptions {
    pub copies: u32,
    /// First and last page, counted from 1. Nothing means all.
    pub range: Option<(u32, u32)>,
    /// Width and height in points, upright.
    pub paper: (f64, f64),
    pub landscape: bool,
}
impl Default for PrintOptions {
    fn default() -> Self {
        PrintOptions { copies: 1, range: None, paper: (PAPERS[0].1, PAPERS[0].2), landscape: false }
    }
}

/// `7`, `2-5`, `2-` or nothing for all pages.
fn range(text: &str) -> Option<Option<(u32, u32)>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    let number = |s: &str| s.trim().parse::<u32>().ok().filter(|n| (1..=MOST_PAGES).contains(n));
    let (first, last) = match text.split_once(['-', '–']) {
        None => (number(text)?, number(text)?),
        Some((a, "")) => (number(a)?, MOST_PAGES),
        Some((a, b)) => (number(a)?, number(b)?),
    };
    (first <= last).then_some(Some((first, last)))
}

/// 0 while the service is asked, 1 a printer for PDF, 2 none, 3 one without PDF,
/// 4 no answer: the user did not allow this app to print, or the service does not run.
static PRINTER: AtomicU32 = AtomicU32::new(0);
fn look() {
    let found = match printing::printer() {
        Ok(uri) if uri.starts_with("ipp://") => 1,
        Ok(uri) if !uri.is_empty() && uri != "none" && uri != "off" => 3,
        Ok(_) => 2,
        Err("No printer configured") => 2,
        Err(_) => 4,
    };
    PRINTER.store(found, Ordering::Release);
}

pub struct PrintDialog;
impl PrintDialog {
    /// Returns at once. `done` gets the choice, or nothing after "Cancel".
    pub fn show(owner: Option<&Window>, title: &str, first: PrintOptions, done: impl FnOnce(Option<(PrintTarget, PrintOptions)>) + 'static) {
        Self::open(owner, title, first, false, done);
    }
    /// The same dialog for paper and orientation alone.
    pub fn page_setup(owner: Option<&Window>, first: PrintOptions, done: impl FnOnce(Option<PrintOptions>) + 'static) {
        Self::open(owner, "", first, true, move |choice| done(choice.map(|c| c.1)));
    }

    fn open(owner: Option<&Window>, title: &str, first: PrintOptions, setup: bool, done: impl FnOnce(Option<(PrintTarget, PrintOptions)>) + 'static) {
        let name = if setup { t("Page Setup") } else { t("Print") };
        let caption = if title.is_empty() { String::from(name) } else { format!("{name}: {title}") };
        let flags = WIN_FLAG_NOT_RESIZABLE | WIN_FLAG_NO_MINIMIZE | WIN_FLAG_NO_MAXIMIZE;
        // Wide enough for the longest state of the printer in every language
        let win = Window::new_with_flags(&caption, -1, -1, if setup { 460 } else { 530 }, if setup { 212 } else { 392 }, flags);
        if win.id() == 0 {
            done(None);
            return;
        }
        win.set_color(theme::colors().window_bg);
        if let Some(owner) = owner {
            win.set_modal(owner);
        }
        let bar = form::footer(&win);
        let go = form::action(&bar, if setup { t("OK") } else { t("Print") }, 100, DOCK_RIGHT);
        form::primary(&go);
        let cancel = form::action(&bar, t("Cancel"), 100, DOCK_RIGHT);
        let file = (!setup).then(|| form::action(&bar, t("Save as PDF…"), 140, DOCK_LEFT));

        let page = form::page(&win);
        let state = Label::new(t("Looking for the printer…"));
        let mut fields = None;
        if !setup {
            let (_, card) = form::section(&page, t("Printer"));
            state.set_dock(DOCK_FILL);
            state.set_margin(170, 14, 0, 0);
            state.set_font_size(13);
            state.set_text_color(theme::colors().text_secondary);
            form::line(&card, t("Default printer"), false).add(&state);
            let pages = form::field(&card, t("Pages"), t("All, or for example 2-5"), false);
            let copies = form::field(&card, t("Copies"), "1", true);
            copies.set_text(&format!("{}", first.copies.clamp(1, MOST_COPIES)));
            if let Some((a, b)) = first.range {
                pages.set_text(&format!("{a}-{b}"));
            }
            fields = Some((pages, copies));
        }
        let (_, card) = form::section(&page, t("Paper"));
        // A size without a name stays as an entry of its own.
        let near = |p: &(&str, f64, f64)| (p.1 - first.paper.0).abs() < 2. && (p.2 - first.paper.1).abs() < 2.;
        let known = PAPERS.iter().position(near);
        let mut names = PAPERS.map(|p| p.0).join("|");
        if known.is_none() {
            names += &format!("|{:.0} × {:.0} mm", first.paper.0 * 25.4 / 72., first.paper.1 * 25.4 / 72.);
        }
        let paper = choice(&card, t("Size"), &names, known.unwrap_or(PAPERS.len()) as u32, false);
        let turned = choice(&card, t("Orientation"), &format!("{}|{}", t("Portrait"), t("Landscape")), first.landscape as u32, true);

        let done = Rc::new(RefCell::new(Some(done)));
        let timer = Rc::new(RefCell::new(None));
        let finish = {
            let timer = timer.clone();
            move |choice| {
                // Release the borrow before tearing down windows or re-entering the client.
                let Some(done) = done.borrow_mut().take() else { return };
                if let Some(timer) = timer.borrow_mut().take() {
                    kill_timer(timer);
                }
                win.destroy();
                done(choice);
            }
        };
        let answer = {
            let finish = finish.clone();
            move |target| {
                let mut o = first;
                if let Some((pages, copies)) = &fields {
                    let Some(chosen) = range(&text(pages)) else { return wrong(pages) };
                    let count = text(copies);
                    let Some(n) = count.trim().parse().ok().filter(|n| (1..=MOST_COPIES).contains(n)) else { return wrong(copies) };
                    (o.range, o.copies) = (chosen, n);
                }
                if let Some(p) = PAPERS.get(paper.selected_index() as usize) {
                    o.paper = (p.1, p.2);
                }
                o.landscape = turned.selected_index() == 1;
                finish(Some((target, o)));
            }
        };
        if !setup {
            // The answer of the service may take seconds.
            go.set_enabled(false);
            PRINTER.store(0, Ordering::Release);
            match Thread::spawn_with_stack(look, 64 * 1024, "print-query") {
                Ok(thread) => thread.detach(),
                Err(_) => PRINTER.store(4, Ordering::Release),
            }
            let own = timer.clone();
            *timer.borrow_mut() = Some(set_timer(100, move || {
                let found = PRINTER.load(Ordering::Acquire);
                if found == 0 {
                    return;
                }
                state.set_text(match found {
                    1 => t("Ready"),
                    3 => t("Takes no PDF"),
                    4 => t("No access, see Settings › Apps"),
                    _ => t("None, see Settings › Devices"),
                });
                go.set_enabled(found == 1);
                if let Some(timer) = own.borrow_mut().take() {
                    kill_timer(timer);
                }
            }));
        }
        if let Some(file) = file {
            let answer = answer.clone();
            file.on_click(move |_| answer(PrintTarget::Pdf));
        }
        {
            let answer = answer.clone();
            go.on_click(move |_| answer(PrintTarget::Printer));
        }
        let (a, b, c) = (finish.clone(), finish.clone(), setup);
        cancel.on_click(move |_| a(None));
        win.on_close(move |_| b(None));
        win.on_key_down(move |key| {
            if key.keycode == KEY_ESCAPE {
                finish(None);
            } else if key.keycode == KEY_ENTER && (c || PRINTER.load(Ordering::Acquire) == 1) {
                answer(PrintTarget::Printer);
            }
        });
    }
}

fn choice(card: &crate::Card, title: &str, items: &str, selected: u32, last: bool) -> DropDown {
    let list = DropDown::new(items);
    list.set_dock(DOCK_FILL);
    list.set_margin(170, 8, 0, 8);
    list.set_selected_index(selected);
    form::line(card, title, last).add(&list);
    list
}
fn text(field: &TextField) -> String {
    let mut buf = [0u8; 64];
    let n = field.get_text(&mut buf) as usize;
    core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or("").into()
}
fn wrong(field: &TextField) {
    field.focus();
    field.select_all();
}

#[cfg(test)]
mod tests {
    use super::range;
    #[test]
    fn ranges() {
        assert_eq!((range(""), range(" 7 "), range("2-5"), range("2 – 5")), (Some(None), Some(Some((7, 7))), Some(Some((2, 5))), Some(Some((2, 5)))));
        assert_eq!(range("3-"), Some(Some((3, 9999))));
        for bad in ["0", "5-2", "a", "-", "1-2-3", "-3"] {
            assert_eq!(range(bad), None, "{bad}");
        }
    }
}
