//! Single-use task window. The worker exclusively owns the MCP pipes.
//! GUI callbacks publish cancellation or consent, never tool arguments.
#[path = "inbox.rs"]
mod inbox;
use crate::{
    intent::{self, Action},
    state::RunnerState,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{json::Value, process};
use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
use libanyui_client as ui;
use libmcp::{int, object, string, Client};

type Result<T> = core::result::Result<T, &'static str>;
struct Request {
    query: String,
    apps: Vec<(String, String)>,
}
struct Update {
    title: String,
    rows: Vec<String>,
    completed: usize,
    body: String,
    confirm: bool,
    done: bool,
}
// A worker accepts only the expected type of reply. Addresses never enter
// the execution history or the command line.
const ADDRESS: u32 = 1;
const OPERATION: u32 = 2;
static QUESTION: AtomicU32 = AtomicU32::new(0);
static REPLY: AtomicPtr<String> = AtomicPtr::new(ptr::null_mut());
// Single producer appends only fixed event codes, preserving repetitions
// and order without retaining any query, account or message content.
static HISTORY: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];
static EXPANDED: AtomicBool = AtomicBool::new(false);
static PANEL_TIMER: AtomicU32 = AtomicU32::new(0);
fn mark(stage: u32) {
    for event in &HISTORY {
        if event.load(Ordering::Acquire) == 0 {
            event.store(stage + 1, Ordering::Release);
            break;
        }
    }
}
fn history() -> String {
    let mut result = String::new();
    let labels = [
        anyos_std::i18n::t("Task selected"),
        anyos_std::i18n::t("Selection accepted"),
        anyos_std::i18n::t("Address checked"),
        anyos_std::i18n::t("Evaluated locally"),
        anyos_std::i18n::t("Setup confirmed"),
        anyos_std::i18n::t("Account saved"),
        anyos_std::i18n::t("Application opened"),
        anyos_std::i18n::t("Messages loaded"),
        anyos_std::i18n::t("Summary created"),
        anyos_std::i18n::t("Task finished"),
    ];
    for event in &HISTORY {
        let index = event.load(Ordering::Acquire);
        if index == 0 {
            break;
        }
        if let Some(label) = labels.get(index as usize - 1) {
            result.push_str("✓  ");
            result.push_str(label);
            result.push('\n');
        }
    }
    result
}
fn answer(kind: u32, content: String) {
    if QUESTION
        .compare_exchange(kind, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        REPLY.store(Box::into_raw(Box::new(content)), Ordering::Release);
    }
}
fn submit_address(field: ui::TextField) {
    let mut raw = [0; 160];
    let len = field.get_text(&mut raw) as usize;
    let input = core::str::from_utf8(&raw[..len.min(raw.len())])
        .unwrap_or("")
        .trim();
    if intent::email(input).as_deref() == Some(input) && input.len() <= 128 {
        answer(ADDRESS, String::from(input));
        field.set_text("");
    } else {
        show(
            anyos_std::i18n::t("Email Address"),
            anyos_std::i18n::t("Please enter a valid address."),
            false,
            false,
        );
        field.focus();
    }
}
fn ask(kind: u32) -> Result<String> {
    QUESTION.store(kind, Ordering::Release);
    let title = if kind == ADDRESS {
        anyos_std::i18n::t("Email Address")
    } else {
        anyos_std::i18n::t("Which action?")
    };
    show(title, "", false, false);
    loop {
        if cancelled() {
            return Err(anyos_std::i18n::t("Cancelled"));
        }
        if let Some(reply) = take(&REPLY) {
            mark(if kind == OPERATION { 1 } else { 2 });
            return Ok(*reply);
        }
        process::sleep(35);
    }
}
static INPUT: AtomicPtr<Request> = AtomicPtr::new(ptr::null_mut());
static OUTPUT: AtomicPtr<Update> = AtomicPtr::new(ptr::null_mut());
static CANCELLED: AtomicBool = AtomicBool::new(false);
static APPROVED: AtomicBool = AtomicBool::new(false);
fn cancelled() -> bool {
    CANCELLED.load(Ordering::Acquire)
}
fn take<T>(slot: &AtomicPtr<T>) -> Option<Box<T>> {
    let p = slot.swap(ptr::null_mut(), Ordering::AcqRel);
    if p.is_null() {
        None
    } else {
        Some(unsafe { Box::from_raw(p) })
    }
}
fn show(title: &str, body: &str, confirm: bool, done: bool) {
    progress(title, &[], 0, body, confirm, done)
}
fn progress(title: &str, rows: &[String], completed: usize, body: &str, confirm: bool, done: bool) {
    let p = Box::into_raw(Box::new(Update {
        title: title.into(),
        rows: rows.to_vec(),
        completed,
        body: body.into(),
        confirm,
        done,
    }));
    let old = OUTPUT.swap(p, Ordering::AcqRel);
    if !old.is_null() {
        drop(unsafe { Box::from_raw(old) });
    }
}
pub fn cancel() {
    CANCELLED.store(true, Ordering::Release);
    // Exiting the single-use Runner also tears down any outstanding child
    // including a model that is still starting or producing tokens.
    ui::quit();
}
fn call(peer: &mut Client, tool: &str, args: Value) -> Result<String> {
    if cancelled() {
        return Err(anyos_std::i18n::t("Cancelled"));
    }
    let result = peer
        .call(tool, args)
        .map_err(|_| anyos_std::i18n::t("The requested function is not available."))?;
    if result["isError"].as_bool() != Some(false) {
        return Err(if tool == "complete_offline" {
            anyos_std::i18n::t("Local model not available. Check the settings and free memory.")
        } else {
            anyos_std::i18n::t("The application could not carry out the step.")
        });
    }
    result["content"][0]["text"]
        .as_str()
        .map(String::from)
        .ok_or(anyos_std::i18n::t("Invalid response"))
}
fn infer(peer: &mut Client, prompt: &str, n: i64) -> Result<String> {
    call(
        peer,
        "complete_offline",
        object([("prompt", string(prompt)), ("max_tokens", int(n))]),
    )
}
fn run(req: &Request) -> Result<()> {
    if req.query.chars().count() > 1024 {
        return Err(anyos_std::i18n::t("Please shorten to 1024 characters."));
    }
    let mut query = req.query.clone();
    if matches!(
        query.trim().to_lowercase().as_str(),
        "mailkonto verwalten" | "mailkonto bearbeiten" | "mailkonto auswählen"
    ) {
        query = ask(OPERATION)?;
    }
    let steps = intent::clauses(&query);
    if steps.is_empty() || steps.len() > 5 {
        return Err(anyos_std::i18n::t("Please enter one to five tasks."));
    }
    if steps.iter().any(|s| s.to_lowercase().contains("konto"))
        && intent::email(&req.query).is_none()
    {
        if query.contains('@') {
            return Err(anyos_std::i18n::t("Please give exactly one valid address."));
        }
        let address = ask(ADDRESS)?;
        query = format!("{} für {address}", query.trim_end_matches(['.', '!']));
    }
    let mut steps = intent::clauses(&query);
    let names: Vec<_> = req.apps.iter().map(|a| a.0.as_str()).collect();
    // A shared verb can govern a list of installed names, e.g.
    // "Öffne Terminal und danach Calculator". Only complete, unambiguous
    // app lists inherit the verb. No unknown text is promoted to an action.
    if let intent::Plan::Open(ids) = intent::plan(&query, &names) {
        if ids.len() > 1 && steps.len() > 1 {
            steps = ids
                .iter()
                .map(|&id| format!("Öffne {}", names[id]))
                .collect();
        }
    }
    let mut peer = Client::spawn_cancellable("/System/bin/ai", "mcp --tasks", cancelled)
        .map_err(|_| anyos_std::i18n::t("System MCP could not start."))?;
    let mut plan = Vec::new();

    for (i, s) in steps.iter().enumerate() {
        let title = anyos_std::i18n::tf("Understanding  ·  {} / {}", &[&(i + 1), &steps.len()]);
        show(&title, s, false, false);
        let prompt=format!("Translate the following German command into English. Respond with the translation alone: {s}");
        let response = infer(&mut peer, &prompt, 24)?;
        let action = intent::action(s, &response, &names)
            .ok_or(anyos_std::i18n::t("The task is not clear. Please rephrase it."))?;
        // Only the normalized verb enters planning. The original, explicit
        // arguments remain authoritative. Never log the user text or addresses.
        let verb = match action {
            Action::Open(_) => "Öffnen",
            Action::Create => anyos_std::i18n::t("Set Up"),
            Action::Show => anyos_std::i18n::t("Show"),
            Action::Summary => anyos_std::i18n::t("Summarize"),
            Action::Answer => "Antworten",
        };
        anyos_std::println!("runner: LibInfer step {} -> {}", i + 1, verb);
        plan.push(action);
    }
    mark(3);
    let address = intent::email(&query);
    let creates = plan.contains(&Action::Create);
    if plan.contains(&Action::Show) || creates {
        if address.is_none() || plan.iter().filter(|a| **a == Action::Create).count() > 1 {
            return Err(anyos_std::i18n::t("Please give exactly one email address."));
        }
    }
    let email = address.as_deref().unwrap_or("");
    // A profile view already launches anyMail. Never report a separate
    // successful application launch before the provider has replied.
    if plan.contains(&Action::Show) || creates {
        let requested = plan
            .iter()
            .any(|a| matches!(a,Action::Open(i) if names[*i].eq_ignore_ascii_case("anyMail")));
        if requested {
            plan.retain(
                |a| !matches!(a,Action::Open(i) if names[*i].eq_ignore_ascii_case("anyMail")),
            );
            if !plan.contains(&Action::Show) {
                plan.push(Action::Show);
            }
        }
    }
    let labels: Vec<String> = plan
        .iter()
        .map(|a| match *a {
            Action::Create => anyos_std::i18n::t("Set up local account").into(),
            Action::Show => anyos_std::i18n::t("Show account in anyMail").into(),
            Action::Summary => anyos_std::i18n::t("Summarize inbox").into(),
            Action::Answer => anyos_std::i18n::t("Answer question").into(),
            Action::Open(i) => anyos_std::i18n::tf("Open {}", &[&names[i]]),
        })
        .collect();
    if creates {
        progress(
            anyos_std::i18n::t("Set Up Account?"),
            &labels,
            0,
            &format!(
                "{email}\n{}",
                anyos_std::i18n::t("Local only. No server, nothing is sent.")
            ),
            true,
            false,
        );
        while !APPROVED.load(Ordering::Acquire) {
            if cancelled() {
                return Err(anyos_std::i18n::t("Cancelled"));
            }
            process::sleep(40);
        }
    }
    if creates {
        mark(4);
    }
    let mut summary = String::new();

    for (i, a) in plan.iter().enumerate() {
        if cancelled() {
            return Err(anyos_std::i18n::t("Cancelled"));
        }
        progress(anyos_std::i18n::t("In Progress"), &labels, i, email, false, false);
        let result = match *a {
            Action::Open(idx) => {
                call(
                    &mut peer,
                    "application_open",
                    object([("bundle", string(&req.apps[idx].1))]),
                )?;
                String::new()
            }
            Action::Create | Action::Show => {
                let create = *a == Action::Create;
                let response = call(
                    &mut peer,
                    if create {
                        "mail_create_local"
                    } else {
                        "mail_show_account"
                    },
                    object([("email", string(email))]),
                )?;
                let reply = libmcp::parse(&response).ok_or(anyos_std::i18n::t("Invalid account response"))?;
                if reply["local"].as_bool() != Some(true)
                    || reply["email"].as_str() != Some(email)
                    || (!create && reply["opened"].as_bool() != Some(true))
                {
                    return Err(anyos_std::i18n::t("The account could not be confirmed."));
                }
                String::new()
            }
            Action::Summary => {
                // Mail is a standalone read operation. The model never
                // sees an MCP schema, action list, id or launch argument.
                return inbox::collect(&mut peer, &req.query);
            }
            Action::Answer => infer(&mut peer, &steps[i], 128)?,
        };
        match *a {
            Action::Create => mark(5),
            Action::Show | Action::Open(_) => mark(6),
            _ => {}
        }
        if !result.is_empty() {
            if !summary.is_empty() {
                summary.push('\n');
            }
            summary.push_str(&result);
        }
    }
    if summary.is_empty() {
        summary.push_str(email);
    }
    mark(9);
    progress(anyos_std::i18n::t("Finished"), &labels, labels.len(), &summary, false, true);
    Ok(())
}
fn worker() {
    let Some(input) = take(&INPUT) else { return };
    match run(&input) {
        Ok(()) => (),
        Err(error) => show(anyos_std::i18n::t("Task Stopped"), error, false, true),
    }
}
pub fn begin(s: &mut RunnerState, query: String) {
    for event in &HISTORY {
        event.store(0, Ordering::Release);
    }
    mark(0);
    EXPANDED.store(false, Ordering::Release);
    APPROVED.store(false, Ordering::Release);
    CANCELLED.store(false, Ordering::Release);
    let (sw, sh) = ui::screen_size();
    let width = sw.saturating_sub(10).clamp(288, 304);
    let limit = sh.saturating_sub(108).clamp(165, 500);
    let win = s.win;
    ui::Control::from_id(s.field_id).set_visible(false);
    s.canvas.set_visible(false);
    win.resize(width, 106);
    win.move_to(sw.saturating_sub(width + 16) as i32, 44);
    let canvas = ui::Canvas::new(width, limit);
    canvas.set_position(0, 0);
    win.add(&canvas);
    let stop = ui::Button::new(anyos_std::i18n::t("Cancel"));
    stop.set_size(88, 26);
    stop.set_font_size(13);
    win.add(&stop);
    stop.on_click(|_| cancel());
    let accept = ui::Button::new(anyos_std::i18n::t("Set Up"));
    accept.set_size(91, 26);
    accept.set_font_size(13);
    accept.set_color(0xff1965c7);
    accept.set_text_color(0xffffffff);
    win.add(&accept);
    accept.set_visible(false);
    accept.on_click(move |_| {
        accept.set_visible(false);
        APPROVED.store(true, Ordering::Release);
    });
    let more = ui::Button::new(anyos_std::i18n::t("Continue"));
    more.set_size(70, 26);
    more.set_font_size(13);
    win.add(&more);
    more.set_visible(false);
    static NEXT: AtomicBool = AtomicBool::new(false);
    more.on_click(|_| NEXT.store(true, Ordering::Release));
    let address = ui::TextField::new();
    address.set_position(15, 41);
    address.set_size(width - 96, 30);
    address.set_font_size(14);
    address.set_max_length(129);
    address.set_placeholder("name@example.org");
    address.set_visible(false);
    win.add(&address);
    address.on_submit(move |_| submit_address(address));
    let button = |title: &str, x: i32, w: u32| {
        let b = ui::Button::new(title);
        b.set_position(x, 43);
        b.set_size(w, 26);
        b.set_font_size(13);
        b.set_visible(false);
        win.add(&b);
        b
    };
    let send = button(anyos_std::i18n::t("Continue"), width as i32 - 77, 62);
    send.on_click(move |_| submit_address(address));
    let create = button(anyos_std::i18n::t("Set Up"), 15, (width - 38) / 2);
    let view = button(anyos_std::i18n::t("Show"), (width / 2 + 4) as i32, (width - 38) / 2);
    create.on_click(|_| answer(OPERATION, "Mailkonto einrichten".into()));
    view.on_click(|_| answer(OPERATION, "Zeige mir das Konto".into()));
    let trail = button(anyos_std::i18n::t("History"), 15, 72);
    trail.on_click(|_| {
        EXPANDED.fetch_xor(true, Ordering::AcqRel);
    });
    let back = button(anyos_std::i18n::t("Edit"), 94, 92);
    let inbox_timer = inbox::attach(win, canvas, stop, more, trail);
    back.on_click(move |_| {
        // Only offered after the worker has finished with an error.
        ui::kill_timer(PANEL_TIMER.swap(0, Ordering::AcqRel));
        ui::kill_timer(inbox_timer);
        for b in [stop, accept, more, send, create, view, trail, back] {
            b.set_visible(false);
            win.remove_child(&b);
        }
        address.set_visible(false);
        win.remove_child(&address);
        canvas.set_visible(false);
        win.remove_child(&canvas);
        crate::ui::resume_search();
    });
    let mut current = Box::new(Update {
        title: anyos_std::i18n::t("Preparing").into(),
        rows: Vec::new(),
        body: query.clone(),
        confirm: false,
        done: false,
        completed: 0,
    });
    let mut offset = 0;
    let mut theme = None;
    let timer = ui::set_timer(75, move || {
        if inbox::active() {
            return;
        }
        let expanded = EXPANDED.load(Ordering::Acquire);
        let mode = (ui::theme::is_light(), ui::theme::glassy_active(), expanded);
        let next = NEXT.swap(false, Ordering::AcqRel);
        if let Some(update) = take(&OUTPUT) {
            current = update;
            offset = 0;
        } else if theme == Some(mode) && !next {
            return;
        }
        theme = Some(mode);
        let u = &current;
        let ink = crate::render::ink();
        let secondary = crate::render::palette().2;
        let accent = if mode.0 { 0xff195cba } else { 0xffa4d5ff };
        let question = QUESTION.load(Ordering::Acquire);
        address.set_visible(question == ADDRESS);
        send.set_visible(question == ADDRESS);
        create.set_visible(question == OPERATION);
        view.set_visible(question == OPERATION);
        if question == ADDRESS && !expanded {
            address.focus();
        }
        let mut y = if question == 0 { 45 } else { 80 };
        let mut markers = Vec::new();
        let mut text = Vec::new();
        for (i, label) in u.rows.iter().enumerate() {
            let status = if i < u.completed {
                2
            } else if i == u.completed && !u.confirm {
                1
            } else {
                0
            };
            markers.push((y, status));
            let font = if status == 1 { 1 } else { 0 };
            for line in wrap(label, width - 58, font, 14) {
                text.push((y, line, font, if status == 0 { secondary } else { ink }));
                y += 17;
            }
            y += 8;
        }
        let mut lines = wrap(&u.body, width - 36, 0, 13);
        let extra = if expanded {
            wrap(&history(), width - 36, 0, 13)
        } else {
            Vec::new()
        };
        if !u.confirm || y + 53 + 17 * (lines.len() + extra.len()) as u32 <= limit {
            lines.extend(extra);
        }
        if y + 70 > limit || (u.confirm && y + 53 + 17 * lines.len() as u32 > limit) {
            // Never authorize an action if the entire request is not visible.
            CANCELLED.store(true, Ordering::Release);
            accept.set_visible(false);
            show(
                anyos_std::i18n::t("Stopped"),
                anyos_std::i18n::t("The task is too long. Please use fewer words."),
                false,
                true,
            );
            return;
        }
        let count = ((limit.saturating_sub(y + 53)) / 17).max(1) as usize;
        if next {
            offset += count;
        }
        if offset >= lines.len() {
            offset = 0;
        }
        let visible = &lines[offset..lines.len().min(offset + count)];
        let h = (y + visible.len() as u32 * 17 + 51).min(limit);
        win.resize(width, h);
        crate::render::card(&canvas, width, h, &markers);
        canvas.draw_text(17, 14, accent, 1, 13, anyos_std::i18n::t("Local AI"));
        let titlew = ui::measure_text(&u.title, 1, 14).0;
        canvas.draw_text(
            width.saturating_sub(17 + titlew) as i32,
            13,
            ink,
            1,
            14,
            &u.title,
        );
        for (py, label, font, color) in text {
            canvas.draw_text(42, py as i32, color, font as u32, 14, &label);
        }
        for (i, line) in visible.iter().enumerate() {
            canvas.draw_text(18, y as i32 + i as i32 * 17, secondary, 0, 13, line);
        }
        let by = h as i32 - 39;
        stop.set_position((width - if u.confirm { 210 } else { 103 }) as i32, by);
        stop.set_text(if u.done { anyos_std::i18n::t("Close") } else { anyos_std::i18n::t("Cancel") });
        accept.set_position((width - 106) as i32, by);
        accept.set_visible(u.confirm && !APPROVED.load(Ordering::Acquire));
        let edit = u.done && (u.title == anyos_std::i18n::t("Task Stopped") || u.title == anyos_std::i18n::t("Stopped"));
        trail.set_visible(true);
        trail.set_position(15, by);
        trail.set_text(if expanded { anyos_std::i18n::t("Less") } else { anyos_std::i18n::t("History") });
        back.set_visible(edit);
        back.set_position(94, by);
        more.set_position(94, by);
        more.set_visible(lines.len() > count && !u.confirm && !edit);
    });
    PANEL_TIMER.store(timer, Ordering::Release);
    let apps = s
        .apps
        .iter()
        // Both names are understood.
        .flat_map(|a| [Some(&a.original), Some(&a.name).filter(|n| **n != a.original)].into_iter().flatten()
            .map(|n| (n.clone(), a.path.clone())))
        .collect();
    INPUT.store(
        Box::into_raw(Box::new(Request { query, apps })),
        Ordering::Release,
    );
    match process::Thread::spawn_with_stack(worker, 512 * 1024, "runner-task") {
        Ok(t) => core::mem::forget(t),
        Err(_) => {
            drop(take(&INPUT));
            show(
                anyos_std::i18n::t("Task Stopped"),
                anyos_std::i18n::t("No free memory."),
                false,
                true,
            );
        }
    }
}

// Use actual font metrics. Long words, including addresses, are split only
// at UTF-8 boundaries. Never render an ellipsis in a confirmation.
fn wrap(text: &str, budget: u32, font: u16, size: u16) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut rest = paragraph.trim();
        while !rest.is_empty() {
            let mut end = rest.len();
            if ui::measure_text(rest, font, size).0 > budget {
                let mut last = 0;
                for (i, c) in rest.char_indices() {
                    if c.is_whitespace() {
                        last = i;
                    }
                    if i > 0 && ui::measure_text(&rest[..i + c.len_utf8()], font, size).0 > budget {
                        end = if last == 0 { i } else { last };
                        break;
                    }
                }
            }
            lines.push(String::from(&rest[..end]));
            rest = rest[end..].trim_start();
        }
    }
    lines
}
