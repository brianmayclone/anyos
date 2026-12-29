// SPDX-License-Identifier: MIT
use super::*;

fn player() -> (WebView, usize) {
    let mut page = WebView::new_headless(320, 180);
    page.set_html_no_js("<video src='clip.webm'></video>");
    page.enable_video_playback(true);
    page.execute_js(&[r#"
        const v = document.querySelector("video");
        function report(e) {
            console.log(e.type, Math.round(v.currentTime * 1000), v.duration, v.ended, v.paused);
        }
        v.addEventListener("timeupdate", report);
        v.addEventListener("ended", report);
        v.play();
    "#.into()]);
    let id = page.take_video_commands()[0].0;
    (page, id)
}

fn deliver(page: &mut WebView, id: usize, event: VideoEvent, position_ms: u64, duration_ms: u64) {
    page.queue_video_update(VideoUpdate {
        id,
        event,
        position_ms,
        duration_ms,
        frames: VideoFrames {
            width: 320,
            height: 180,
            displayed: if position_ms == 0 { 1 } else { 180 },
            ..Default::default()
        },
    });
    let mut worker = page.take_js_execution_state().unwrap();
    worker.run_timers_with_budget(5, 8);
    page.finish_js_execution_state(worker);
}

#[test]
fn late_timeupdate_stops_at_duration_but_waits_for_ended() {
    let (mut page, id) = player();
    deliver(&mut page, id, VideoEvent::TimeUpdate, 6569, 6000);
    assert_eq!(page.js_console().join("|"), "timeupdate 6000 6 false false");
    deliver(&mut page, id, VideoEvent::Ended, 6569, 6000);
    assert_eq!(
        page.js_console().join("|"),
        "timeupdate 6000 6 false false|ended 6000 6 true true"
    );
}

#[test]
fn unknown_duration_leaves_the_reported_position_intact() {
    let (mut page, id) = player();
    deliver(&mut page, id, VideoEvent::TimeUpdate, 6569, 0);
    assert_eq!(page.js_console().join("|"), "timeupdate 6569 NaN false false");
}

#[test]
fn missing_duration_uses_the_previous_decoder_duration() {
    let (mut page, id) = player();
    deliver(&mut page, id, VideoEvent::Playing, 0, 6000);
    deliver(&mut page, id, VideoEvent::TimeUpdate, 6569, 0);
    assert_eq!(page.js_console().join("|"), "timeupdate 6000 6 false false");
}
