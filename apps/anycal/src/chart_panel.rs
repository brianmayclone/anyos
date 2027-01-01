//! The looks of the selected chart, in place of those of the cells.
use crate::{app, charts, inspector::{Page, INNER, LEFT, WIDTH}, question, ui};
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::t;
use libsheet::chart::{Chart, Kind, Legend, Stack, Title};
use ui::Widget;

const STACKS: [(Stack, &str); 3] = [(Stack::Beside, "Side by side"), (Stack::Stacked, "Stacked"), (Stack::Full, "Stacked to 100 %")];
const LEGENDS: [(Legend, &str); 5] = [(Legend::None, "None"), (Legend::Right, "Right"), (Legend::Bottom, "Bottom"), (Legend::Top, "Top"), (Legend::Left, "Left")];

pub struct ChartPanel {
    pub scroll: ui::ScrollView,
    panel: ui::View,
    labels: Vec<(ui::Label, bool)>,
    kind: ui::DropDown,
    stack: ui::DropDown,
    legend: ui::DropDown,
    title: ui::TextField,
    across: ui::TextField,
    up: ui::TextField,
    values: ui::Checkbox,
    grid: ui::Checkbox,
    /// The chart that the fields belong to
    shown: Option<usize>,
}

fn names<T>(list: &[(T, &str)]) -> String {
    list.iter().map(|k| t(k.1)).collect::<Vec<_>>().join("|")
}

/// An empty field is no title.
fn text(field: &ui::TextField) -> Option<String> {
    Some(question::read(field)).filter(|t| !t.trim().is_empty())
}

impl ChartPanel {
    pub fn new(win: &ui::Window) -> Self {
        let panel = ui::View::new();
        panel.set_position(0, 0);
        let mut page = Page::new(&panel);
        let list = |page: &mut Page, title: &str, items: &str, run: fn(usize)| {
            page.title(t(title));
            let list = ui::DropDown::new(items);
            page.put(&list, LEFT, page.y, INNER);
            page.y += 46;
            list.on_selection_changed(move |e| {
                run(e.index as usize);
                app().board.canvas.focus();
            });
            list
        };
        let kind = list(&mut page, "Kind", &charts::kinds(), |n| if let Some(&(kind, _)) = charts::KINDS.get(n) {
            charts::change(|c| c.kind = match (kind, c.kind) {
                (Kind::Scatter { .. }, Kind::Scatter { lines }) => Kind::Scatter { lines },
                (Kind::Net { .. }, Kind::Net { filled }) => Kind::Net { filled },
                _ => kind,
            });
        });
        let stack = list(&mut page, "Several values", &names(&STACKS), |n| if let Some(&(stack, _)) = STACKS.get(n) {
            charts::change(|c| c.stack = stack);
        });
        let legend = list(&mut page, "Legend", &names(&LEGENDS), |n| if let Some(&(legend, _)) = LEGENDS.get(n) {
            charts::change(|c| c.legend = legend);
        });
        let field = |page: &mut Page, title: &str, run: fn(&ui::TextField)| {
            page.title(t(title));
            let field = ui::TextField::new();
            page.put(&field, LEFT, page.y, INNER);
            page.y += 46;
            field.on_submit(move |_| {
                run(&field);
                app().board.canvas.focus();
            });
            field.on_blur_raw(left, 0);
            field
        };
        let heading = field(&mut page, "Title", title);
        let across = field(&mut page, "Title of the horizontal axis", |f| axis(f, false));
        let up = field(&mut page, "Title of the vertical axis", |f| axis(f, true));
        page.y -= 6;
        let check = |page: &mut Page, title: &str, run: fn(&mut Chart, bool)| {
            let check = ui::Checkbox::new(t(title));
            page.put(&check, LEFT, page.y, INNER);
            page.y += 30;
            check.on_checked_changed(move |e| {
                let on = e.checked;
                charts::change(|c| run(c, on));
                app().board.canvas.focus();
            });
            check
        };
        let values = check(&mut page, "Show values", |c, on| c.labels = on);
        let grid = check(&mut page, "Grid lines", |c, on| c.up.grid = on);
        page.y += 12;
        let delete = ui::Button::new(t("Delete Chart"));
        page.put(&delete, LEFT, page.y, INNER);
        delete.on_click(|_| {
            charts::delete();
            app().board.canvas.focus();
        });

        panel.set_size(WIDTH - 12, page.y as u32 + 46);
        let labels = page.labels;
        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_RIGHT);
        scroll.set_size(WIDTH, 300);
        scroll.add(&panel);
        scroll.set_visible(false);
        win.add(&scroll);
        let panel = ChartPanel { scroll, panel, labels, kind, stack, legend, title: heading, across, up, values, grid, shown: None };
        panel.paint();
        panel
    }
    pub fn paint(&self) {
        crate::inspector::paint(&self.scroll, &self.panel, &self.labels);
    }
}

/// Takes what is typed before another chart is selected.
pub fn finish() {
    let p = &app().charts;
    for field in [&p.title, &p.across, &p.up] {
        if field.has_focus() {
            left(field.id(), 0, 0);
        }
    }
}

/// A field was left.
extern "C" fn left(id: u32, _: u32, _: u64) {
    let p = &app().charts;
    // The field still shows the chart before
    if p.shown.is_none() || p.shown != app().board.chart {
        return;
    }
    for (field, run) in [(&p.title, title as fn(&ui::TextField)), (&p.across, |f| axis(f, false)), (&p.up, |f| axis(f, true))] {
        if field.id() == id {
            run(field);
        }
    }
}

fn title(field: &ui::TextField) {
    let new = text(field);
    // A title from a cell stays one until somebody writes another
    if new != shown_title() {
        charts::change(|c| c.title = new.clone().map(Title::Text));
    }
}

/// What is `up` for upright bars lies below for lying ones, the names follow what is seen.
fn axis(field: &ui::TextField, upright: bool) {
    let Some((_, chart)) = charts::chosen() else { return };
    let values = upright != (chart.kind == Kind::Bars);
    let (new, old) = (text(field), if values { &chart.up.title } else { &chart.across.title });
    if new != *old {
        charts::change(|c| *if values { &mut c.up.title } else { &mut c.across.title } = new.clone());
    }
}

fn shown_title() -> Option<String> {
    let (n, _) = charts::chosen()?;
    app().board.charts.get(n)?.title.clone()
}

/// Shows the selected chart. `false` without one.
pub fn refresh() -> bool {
    let chosen = charts::chosen();
    let p = &mut app().charts;
    p.shown = chosen.map(|c| c.0);
    let Some((_, chart)) = chosen else { return false };
    let same = |a: &Kind, b: &Kind| core::mem::discriminant(a) == core::mem::discriminant(b);
    p.kind.set_selected_index(charts::KINDS.iter().position(|k| same(&k.0, &chart.kind)).unwrap_or(0) as u32);
    p.stack.set_selected_index(STACKS.iter().position(|s| s.0 == chart.stack).unwrap_or(0) as u32);
    p.legend.set_selected_index(LEGENDS.iter().position(|s| s.0 == chart.legend).unwrap_or(0) as u32);
    let bars = matches!(chart.kind, Kind::Columns | Kind::Bars | Kind::Areas | Kind::Lines);
    p.stack.set_enabled(bars);
    let (across, up) = if chart.kind == Kind::Bars { (&chart.up.title, &chart.across.title) } else { (&chart.across.title, &chart.up.title) };
    for (field, text) in [(&p.title, shown_title()), (&p.across, across.clone()), (&p.up, up.clone())] {
        if !field.has_focus() {
            field.set_text(text.as_deref().unwrap_or(""));
        }
        field.set_enabled(true);
    }
    let round = matches!(chart.kind, Kind::Pie | Kind::Ring);
    // A net has no place for them
    let sides = !round && !matches!(chart.kind, Kind::Net { .. });
    p.across.set_enabled(sides);
    p.up.set_enabled(sides);
    p.grid.set_enabled(!round);
    p.values.set_state(chart.labels as u32);
    p.grid.set_state(chart.up.grid as u32);
    true
}
