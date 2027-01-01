// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Asks the search engine, without cookies and beside the window's thread.
//! Only the latest question counts: older ones that wait are dropped, and
//! their answers are not shown.

use alloc::{string::String, vec::Vec};
use anyos_std::json::Value;
use libstd::sync::Mutex;

/// A slow answer must not hold up the next question.
const THREADS: u32 = 3;
const STACK: usize = 256 * 1024;
const MOST: usize = 10;

#[derive(Debug)]
struct Questions {
    next: Option<(u32, String)>,
    threads: u32,
}

static QUESTIONS: Mutex<Questions> = Mutex::new(Questions { next: None, threads: 0 });
static ANSWER: Mutex<Option<(u32, Vec<String>)>> = Mutex::new(None);

/// `ready` runs on the thread of the window.
pub(super) fn ask(number: u32, url: String) {
    let start = {
        let mut questions = QUESTIONS.lock().unwrap();
        questions.next = Some((number, url));
        let start = questions.threads < THREADS;
        questions.threads += start as u32;
        start
    };
    if start {
        match anyos_std::process::Thread::spawn_with_stack(work, STACK, "surf-suggest") {
            Ok(thread) => crate::track_worker(thread, STACK),
            Err(_) => QUESTIONS.lock().unwrap().threads -= 1,
        }
    }
}

fn work() {
    loop {
        let (number, url) = {
            let mut questions = QUESTIONS.lock().unwrap();
            match questions.next.take() {
                Some(question) => question,
                None => {
                    questions.threads -= 1;
                    return;
                }
            }
        };
        let Some((200, body)) = crate::http::script_get(&url) else { continue };
        let Ok(text) = String::from_utf8(body) else { continue };
        let words = words(&text);
        {
            let mut answer = ANSWER.lock().unwrap();
            // A slow answer must not replace that of a later question.
            if answer.as_ref().is_some_and(|(other, _)| number.wrapping_sub(*other) as i32 <= 0) {
                continue;
            }
            *answer = Some((number, words));
        }
        libanyui_client::marshal_dispatch(super::answered, 0);
    }
}

pub(super) fn answer() -> Option<(u32, Vec<String>)> {
    ANSWER.lock().unwrap().take()
}

/// `["typed", ["one", "two"]]`, or the XML of the toolbars.
fn words(text: &str) -> Vec<String> {
    let mut words: Vec<String> = if text.trim_start().starts_with('<') {
        text.split("<suggestion data=\"").skip(1).filter_map(|rest| rest.split('"').next())
            .map(|word| word.replace("&#39;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
            .collect()
    } else {
        Value::parse(text).ok().and_then(|answer| {
            Some(answer.as_array()?.get(1)?.as_array()?.iter().filter_map(|word| word.as_str().map(String::from)).collect())
        }).unwrap_or_default()
    };
    words.retain(|word| !word.trim().is_empty() && word.chars().count() <= 120 && !word.contains(char::is_control));
    words.truncate(MOST);
    words
}
