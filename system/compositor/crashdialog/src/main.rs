#![no_std]
#![no_main]

use alloc::string::String;
use anyos_std::format;
use anyos_std::println;
use libanyui_client as anyui;

anyos_std::entry!(main);

const DIALOG_W: u32 = 560;
const PAD: i32 = 24;
const ICON: u32 = 64;
const TEXT_X: i32 = PAD + ICON as i32 + 18;
/// Icon and message above the details and the buttons.
const HEADER_H: u32 = 124;
const DETAILS_H: u32 = 260;
const FOOTER_H: u32 = 56;

#[repr(C)]
struct CrashReport {
    tid: u32,
    signal: u32,
    rip: u64,
    rsp: u64,
    rbp: u64,
    rax: u64,
    rbx: u64,
    rcx: u64,
    rdx: u64,
    rsi: u64,
    rdi: u64,
    r8: u64,
    r9: u64,
    r10: u64,
    r11: u64,
    r12: u64,
    r13: u64,
    r14: u64,
    r15: u64,
    cr2: u64,
    cs: u64,
    ss: u64,
    rflags: u64,
    err_code: u64,
    stack_frames: [u64; 16],
    num_frames: u32,
    name: [u8; 32],
    valid: bool,
}

impl CrashReport {
    const fn empty() -> Self {
        Self {
            tid: 0,
            signal: 0,
            rip: 0,
            rsp: 0,
            rbp: 0,
            rax: 0,
            rbx: 0,
            rcx: 0,
            rdx: 0,
            rsi: 0,
            rdi: 0,
            r8: 0,
            r9: 0,
            r10: 0,
            r11: 0,
            r12: 0,
            r13: 0,
            r14: 0,
            r15: 0,
            cr2: 0,
            cs: 0,
            ss: 0,
            rflags: 0,
            err_code: 0,
            stack_frames: [0; 16],
            num_frames: 0,
            name: [0; 32],
            valid: false,
        }
    }
}

fn signal_name(sig: u32) -> &'static str {
    match sig {
        134 => "SIGABRT",
        132 => "SIGILL",
        135 => "SIGBUS",
        136 => "SIGFPE",
        139 => "SIGSEGV",
        _ => anyos_std::i18n::t("Signal"),
    }
}

fn signal_detail(sig: u32) -> &'static str {
    match sig {
        134 => anyos_std::i18n::t("The app ended itself after an error"),
        132 => anyos_std::i18n::t("Invalid opcode"),
        135 => anyos_std::i18n::t("Device not available"),
        136 => anyos_std::i18n::t("Floating-point exception"),
        139 => anyos_std::i18n::t("Segmentation fault"),
        _ => anyos_std::i18n::t("Unknown fault"),
    }
}

fn trim_cstr(bytes: &[u8]) -> &str {
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    core::str::from_utf8(&bytes[..len]).unwrap_or("")
}

fn format_registers(report: Option<&CrashReport>) -> String {
    if let Some(r) = report {
        if r.valid {
            return format!(
                "    rax: {:#018x}    rbx: {:#018x}\n    rcx: {:#018x}    rdx: {:#018x}\n    rdi: {:#018x}    rsi: {:#018x}\n    rbp: {:#018x}    rsp: {:#018x}\n     r8: {:#018x}     r9: {:#018x}\n    r10: {:#018x}    r11: {:#018x}\n    r12: {:#018x}    r13: {:#018x}\n    r14: {:#018x}    r15: {:#018x}\n    rip: {:#018x} rflags: {:#018x}\n     cs: {:#018x}     ss: {:#018x}\n",
                r.rax,
                r.rbx,
                r.rcx,
                r.rdx,
                r.rdi,
                r.rsi,
                r.rbp,
                r.rsp,
                r.r8,
                r.r9,
                r.r10,
                r.r11,
                r.r12,
                r.r13,
                r.r14,
                r.r15,
                r.rip,
                r.rflags,
                r.cs,
                r.ss,
            );
        }
    }

    String::from("    No register dump was available for this crash.\n")
}

fn format_backtrace(report: Option<&CrashReport>) -> String {
    if let Some(r) = report {
        if !r.valid {
            return String::from("    No backtrace was available for this crash.\n");
        }
        if r.num_frames == 0 {
            return String::from("    No stack frames were captured.\n");
        }

        let mut out = String::new();
        let frames = (r.num_frames as usize).min(r.stack_frames.len());
        for i in 0..frames {
            out.push_str(&format!("    {:>2}  {:#018x}\n", i, r.stack_frames[i]));
        }
        return out;
    }

    String::from("    No backtrace was available for this crash.\n")
}

fn format_problem_details(
    report: Option<&CrashReport>,
    fallback_tid: u32,
    fallback_signal: u32,
    fallback_rip: u64,
    process_name: &str,
) -> String {
    let tid = report.map(|r| r.tid).unwrap_or(fallback_tid);
    let signal = report.map(|r| r.signal).unwrap_or(fallback_signal);
    let rip = report.map(|r| r.rip).unwrap_or(fallback_rip);
    let rsp = report.map(|r| r.rsp).unwrap_or(0);
    let fault_addr = report.map(|r| r.cr2).unwrap_or(0);
    let err_code = report.map(|r| r.err_code).unwrap_or(0);

    let mut out = String::new();
    out.push_str("----------------------------------------\n");
    out.push_str("Translated Report (Full Report Below)\n");
    out.push_str("----------------------------------------\n\n");
    out.push_str(&format!(
        "Incident Identifier: TID-{}-RIP-{:#x}\n",
        tid, rip
    ));
    out.push_str("CrashReporter Key:  anyOS CrashReporter\n");
    out.push_str("Hardware Model:     anyOS x86_64\n");
    out.push_str(&format!("Process:            {} [{}]\n", process_name, tid));
    out.push_str("Path:               not captured\n");
    out.push_str("Identifier:         anyOS.user-process\n\n");
    out.push_str(&format!(
        "Exception Type:     {} ({})\n",
        signal_name(signal),
        signal_detail(signal)
    ));
    out.push_str(&format!("Exception Codes:    error {:#018x}\n", err_code));
    if fault_addr != 0 {
        out.push_str(&format!("Fault Address:      {:#018x}\n", fault_addr));
    }
    out.push_str(&format!("Instruction:        {:#018x}\n", rip));
    if rsp != 0 {
        out.push_str(&format!("Stack Pointer:      {:#018x}\n", rsp));
    }
    out.push_str("\nThread State (x86_64):\n");
    out.push_str(&format_registers(report));
    out.push_str("\nBacktrace:\n");
    out.push_str(&format_backtrace(report));
    out
}

fn load_crash_report(path: &str) -> Option<CrashReport> {
    let data = anyos_std::fs::read_to_vec(path).ok()?;
    if data.len() < core::mem::size_of::<CrashReport>() {
        return None;
    }

    let mut report = CrashReport::empty();
    unsafe {
        core::ptr::copy_nonoverlapping(
            data.as_ptr(),
            (&mut report as *mut CrashReport).cast::<u8>(),
            core::mem::size_of::<CrashReport>(),
        );
    }
    Some(report)
}

fn format_missing_report(path: &str) -> String {
    format!(
        "----------------------------------------\nCrash Report File Missing\n----------------------------------------\n\nCrashDialog could not read the report file:\n{}\n\nThe process crash was detected, but the Sessionhost report handoff did not provide a readable CrashReport payload.\n",
        path,
    )
}

/// What an environment for foreign programs, such as MXE, says about one of them.
struct ForeignReport<'a> {
    status: u32,
    name: &'a str,
    path: &'a str,
}

/// `--text STATUS NAME`, then `|` and the path of a text file. `|` is in no name.
fn foreign_report(args: &str) -> Option<ForeignReport<'_>> {
    let (status, rest) = args.trim().strip_prefix("--text ")?.split_once(' ')?;
    let (name, path) = rest.split_once('|')?;
    Some(ForeignReport { status: status.parse().ok()?, name, path })
}

/// The reason in words, without what only programmers understand.
fn foreign_cause(status: u32, text: &str) -> String {
    if text.contains("needs a function that is not available") || text.contains("needs a class that is not available") {
        return anyos_std::i18n::t("It needs a part of its system that anyOS does not have yet.").into();
    }
    match status {
        129..=159 => format!("{} ({})", signal_detail(status), signal_name(status)),
        _ => anyos_std::i18n::t("The app ended itself after an error").into(),
    }
}

fn first_token(s: &str) -> Option<&str> {
    let s = s.trim();
    if s.is_empty() {
        None
    } else {
        s.split_whitespace().next()
    }
}

fn crash_log_arg<'a>(raw_args: &'a str, arg_tail: &'a str) -> Option<&'a str> {
    if let Some(path) = first_token(arg_tail) {
        return Some(path);
    }

    // Compatibility for the previous broken handoff where Sessionhost passed
    // only the report path. process::args() treats that single token as argv[0]
    // and strips it, so recover it from the raw argument string.
    let raw = raw_args.trim();
    if raw.starts_with("/tmp/crashlog_") {
        first_token(raw)
    } else {
        None
    }
}

fn main() {
    let mut raw_arg_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw_len = anyos_std::process::getargs(&mut raw_arg_buf);
    let raw_args = core::str::from_utf8(&raw_arg_buf[..raw_len]).unwrap_or("");

    let mut arg_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut arg_buf);

    if let Some(report) = foreign_report(args) {
        let text = anyos_std::fs::read_to_vec(report.path).ok();
        let text = text.as_deref().map(String::from_utf8_lossy);
        let text = text.as_deref().unwrap_or("");
        show(report.name, || foreign_cause(report.status, text), &format!("{}\n\n{}", report.path, text));
        return;
    }
    let crash_log_path = match crash_log_arg(raw_args, args) {
        Some(path) => path,
        _ => {
            println!(
                "crashdialog: usage: CrashDialog <crash_report_path> (raw_args='{}')",
                raw_args
            );
            return;
        }
    };
    println!(
        "crashdialog: raw_args='{}' args='{}' report='{}'",
        raw_args, args, crash_log_path
    );

    let crash_report = load_crash_report(crash_log_path);
    let report = crash_report.as_ref();
    let tid = report.map(|r| r.tid).unwrap_or(0);
    let signal = report.map(|r| r.signal).unwrap_or(0);
    let rip = report.map(|r| r.rip).unwrap_or(0);

    let thread_name = if let Some(r) = report {
        let from_report = trim_cstr(&r.name);
        if from_report.is_empty() {
            "unknown"
        } else {
            from_report
        }
    } else {
        "unknown"
    };

    let details_text = if report.is_some() {
        format_problem_details(report, tid, signal, rip, thread_name)
    } else {
        format_missing_report(crash_log_path)
    };
    show(thread_name, || format!("{} ({})", signal_detail(signal), signal_name(signal)), &details_text);
}

/// The dialog. The cause is asked for once the language is known.
fn show(name: &str, cause: impl Fn() -> String, details_text: &str) {
    if !anyui::init() {
        println!("crashdialog: failed to init anyui");
        return;
    }
    // The texts below need the language.
    anyos_std::i18n::init();
    let t = anyos_std::i18n::t;
    let title = anyos_std::i18n::tf("Problem Report for {}", &[&name]);
    let headline = anyos_std::i18n::tf("{} quit unexpectedly.", &[&name]);
    let cause = cause();

    let tc = anyui::theme::colors();
    // The longest line needs about 460; a small screen gets a narrower dialog.
    let width = DIALOG_W.min(anyui::screen_size().0.saturating_sub(16)).max(460);
    let text_w = width - TEXT_X as u32 - PAD as u32;
    let note = t("anyOS captured a diagnostic report for this process.");
    // Long texts continue on a second line and move the rest down.
    let second_line = |text: &str, font, size: u32, step| {
        if anyui::measure_text(text, font, size as u16).0 > text_w { step } else { 0 }
    };
    let headline_extra = second_line(&headline, 1, 17, 22);
    let note_extra = second_line(note, 0, 13, 18);
    let header_h = HEADER_H + headline_extra + note_extra;
    let win = anyui::Window::new_with_flags(
        &title,
        -1,
        -1,
        width,
        header_h + FOOTER_H,
        anyui::WIN_FLAG_ALWAYS_ON_TOP
            | anyui::WIN_FLAG_SKIP_TASKBAR
            | anyui::WIN_FLAG_SHADOW
            | anyui::WIN_FLAG_NO_MINIMIZE
            | anyui::WIN_FLAG_NO_MAXIMIZE
            | anyui::WIN_FLAG_NOT_RESIZABLE,
    );
    win.set_color(tc.window_bg);

    let footer = anyui::form::footer(&win);
    let ok = anyui::form::action(&footer, "OK", 104, anyui::DOCK_RIGHT);
    anyui::form::primary(&ok);
    ok.on_click(|_| anyui::quit());
    let toggle = anyui::form::action(&footer, t("Show Details"), 150, anyui::DOCK_LEFT);

    let header = anyui::View::new();
    header.set_dock(anyui::DOCK_TOP);
    header.set_size(width, header_h);
    header.set_color(tc.window_bg);
    win.add(&header);

    let size = anyui::dpi::scale_size(ICON, anyui::theme::get_scale_factor());
    if let Some(icon) = anyui::Icon::load_scaled(anyos_std::icons::WARNING_ICON, size) {
        let icon = icon.into_image_view(ICON, ICON);
        icon.set_position(PAD, 26);
        header.add(&icon);
    }
    for (text, y, h, size, bold, color) in [
        (headline.as_str(), 28, 24 + headline_extra, 17, true, tc.text),
        (note, 58 + headline_extra, 20 + note_extra, 13, false, tc.text),
        (cause.as_str(), 80 + headline_extra + note_extra, 24, 12, false, tc.text_secondary),
    ] {
        let label = anyui::Label::new(text);
        label.set_position(TEXT_X, y as i32);
        label.set_size(text_w, h);
        label.set_font_size(size);
        if bold {
            label.set_font(1);
        }
        label.set_text_color(color);
        header.add(&label);
    }

    let details = anyui::TextArea::new();
    details.set_dock(anyui::DOCK_FILL);
    details.set_margin(PAD, 0, PAD, 4);
    details.set_font(4);
    details.set_font_size(12);
    details.set_read_only(true);
    details.set_text(details_text);
    details.set_cursor(0);
    details.set_visible(false);
    win.add(&details);

    let mut open = false;
    toggle.on_click(move |_| {
        open = !open;
        details.set_visible(open);
        toggle.set_text(t(if open { "Hide Details" } else { "Show Details" }));
        win.resize(width, header_h + FOOTER_H + if open { DETAILS_H } else { 0 });
    });

    win.on_close(|_| anyui::quit());
    win.on_key_down(|e| {
        if e.keycode == anyui::KEY_ESCAPE {
            anyui::quit();
        }
    });
    // Enter confirms.
    ok.focus();

    anyui::run();
}
