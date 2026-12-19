// SPDX-License-Identifier: MIT
//! Top-level video documents. Both decoders share the navigation body without
//! ever trusting a remote URL as a local pathname.
use crate::{http, state, ui};
use alloc::{rc::Rc, string::String, vec, vec::Vec};
use anyos_std::{audio, fs::File, sys::uptime_ms};
use libanyui_client::{Canvas, Widget};
use libvideo::{AudioDecoder, Decoder};

#[path = "../../videoplayer/src/clock.rs"]
mod clock;
use clock::{Playback, Update};

pub fn video_response(headers: &str) -> bool {
    let mime = http::find_header_value(headers, "Content-Type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    let disposition = http::find_header_value(headers, "Content-Disposition")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim();
    !disposition.eq_ignore_ascii_case("attachment")
        && (mime.eq_ignore_ascii_case("video/webm") || mime.eq_ignore_ascii_case("video/mp4"))
}

enum Target {
    Document(Canvas),
    Embedded(usize, String),
}

pub struct Player {
    target: Target,
    decoder: Decoder,
    audio: Option<AudioDecoder>,
    pending: Vec<i16>,
    pcm_start: u64,
    consumed: usize,
    available: usize,
    samples: u64,
    frame: [Vec<u32>; 2],
    clock: Playback,
    columns: Vec<usize>,
    last_size: (usize, usize),
    timer: u32,
    paused: bool,
    visible: bool,
    max_gap: u32,
    last_present: Option<u32>,
}

impl Player {
    pub fn full_tab(&self) -> bool {
        matches!(self.target, Target::Document(_))
    }

    fn new(
        target: Target,
        decoder: Decoder,
        audio: Option<AudioDecoder>,
        frame: [Vec<u32>; 2],
    ) -> Self {
        Self {
            target,
            clock: Playback::new(decoder.fps_milli(), decoder.duration_ms()),
            decoder,
            audio,
            frame,
            pending: vec![0; 2048],
            pcm_start: 0,
            consumed: 0,
            available: 0,
            samples: 0,
            columns: Vec::new(),
            last_size: (0, 0),
            timer: 0,
            visible: false,
            paused: false,
            max_gap: 0,
            last_present: None,
        }
    }

    pub fn visible(&mut self, visible: bool) {
        self.visible = visible;
        if let Target::Document(canvas) = &self.target {
            canvas.set_visible(visible);
        }
        self.clock
            .set_playing(uptime_ms(), visible && !self.paused && !self.clock.ended);
        if self.clock.playing && self.timer == 0 {
            self.timer = libanyui_client::set_timer(8, tick);
        } else if !self.clock.playing {
            crate::defer_kill_timer(core::mem::take(&mut self.timer));
        }
        self.last_present = None;
    }

    fn pump(&mut self) -> Result<(), ()> {
        let Some(track) = &mut self.audio else {
            return Ok(());
        };
        let now = self.clock.position;
        // Limit decoded audio queued ahead of the displayed video. A short
        // device write leaves its unconsumed samples for the next UI tick.
        for _ in 0..8 {
            if self.consumed == self.available {
                let Some((frames, pts)) = track.next_pcm(&mut self.pending)? else {
                    self.audio = None;
                    break;
                };
                self.available = frames;
                self.consumed = 0;
                self.pcm_start = pts;
            }
            let start = self.pcm_start + self.consumed as u64 / 48;
            if start > now + 65 {
                break;
            }
            if start + 120 < now {
                self.consumed = self.available;
                continue;
            }
            let data = &self.pending[self.consumed * 2..self.available * 2];
            let bytes = unsafe {
                core::slice::from_raw_parts(data.as_ptr().cast(), core::mem::size_of_val(data))
            };
            let n = audio::audio_write(bytes) as usize;
            if n > bytes.len() || n % 4 != 0 {
                return Err(());
            }
            self.samples += (n / 4) as u64;
            self.consumed += n / 4;
            if n < bytes.len() {
                break;
            }
        }
        Ok(())
    }

    fn tick(&mut self, view: &mut libwebview::WebView) -> Result<(), ()> {
        if !self.visible || self.paused || self.clock.ended {
            return Ok(());
        }
        let now = uptime_ms();
        let change = self
            .clock
            .tick(now, |i| self.decoder.next_frame(&mut self.frame[i]))?;
        if self.pump().is_err() {
            self.audio = None;
            crate::surf_log!("[surf-media] audio decode failed");
        }
        if change == Update::End {
            self.visible(true);
            crate::surf_log!(
                "[surf-media] ended presented={} dropped={} ms={} pcm_frames={} max_gap_ms={}",
                self.clock.displayed,
                self.clock.dropped,
                self.clock.position,
                self.samples,
                self.max_gap
            );
            return Ok(());
        }
        let canvas = match &self.target {
            Target::Document(canvas) => canvas,
            Target::Embedded(node, src) => {
                if view.dom().is_some() && view.video_controls_source(*node) != Some(src.as_str()) {
                    return Err(());
                }
                if change == Update::Present {
                    view.present_video_frame(
                        *node,
                        &mut self.frame[self.clock.front],
                        self.decoder.width(),
                        self.decoder.height(),
                    );
                    if let Some(last) = self.last_present.replace(now) {
                        self.max_gap = self.max_gap.max(now.wrapping_sub(last));
                    }
                }
                return Ok(());
            }
        };
        let size = (canvas.get_stride() as usize, canvas.get_height() as usize);
        if size.0 == 0 || size.1 == 0 || !self.clock.visible() {
            return Ok(());
        }
        if change != Update::Present && size == self.last_size {
            return Ok(());
        }
        let (sw, sh) = (
            self.decoder.width() as usize,
            self.decoder.height() as usize,
        );
        let (rw, rh) = clock::fit(sw, sh, size.0, size.1);
        let len = size
            .0
            .checked_mul(size.1)
            .filter(|n| *n <= 16384 * 16384)
            .ok_or(())?;
        let ptr = canvas.get_buffer();
        if ptr.is_null() {
            return Err(());
        }
        // As in Video Player, never retain a canvas pointer across UI calls.
        let dest = unsafe { core::slice::from_raw_parts_mut(ptr, len) };
        if size != self.last_size {
            dest.fill(0xff000000);
            self.columns.resize(rw, 0);
            clock::columns(sw, &mut self.columns);
            self.last_size = size;
        }
        clock::scale(
            &self.frame[self.clock.front],
            sw,
            dest,
            size.0,
            &self.columns,
            rh,
        );
        canvas.set_state((self.clock.displayed as u32 & 1) + 1);
        if let Some(last) = self.last_present.replace(now) {
            self.max_gap = self.max_gap.max(now.wrapping_sub(last))
        }
        Ok(())
    }
}

pub fn clear(index: usize) {
    let st = state();
    if let Some(player) = st.tabs[index].media.take() {
        crate::defer_kill_timer(player.timer);
        if let Target::Document(canvas) = player.target {
            canvas.remove();
        }
        st.tabs[index]
            .webview
            .scroll_view()
            .set_visible(st.active_tab == index);
    }
}

fn tick() {
    let st = state();
    let i = st.active_tab;
    let Some(tab) = st.tabs.get_mut(i) else {
        return;
    };
    if let Some(p) = tab.media.as_mut() {
        if p.tick(&mut tab.webview).is_err() {
            p.paused = true;
            p.visible(true);
            st.tabs[i].status_text = String::from("Video decoding failed");
            ui::update_status();
        }
    }
}

pub enum Source<'a> {
    File(&'a str),
    Response(Vec<u8>),
}

impl Source<'_> {
    fn decode(self) -> Option<(Decoder, Option<AudioDecoder>, [Vec<u32>; 2])> {
        let (decoder, audio) = match self {
            Self::Response(bytes) => {
                let body = Rc::new(bytes);
                let decoder = Decoder::from_bytes(body.clone())?;
                let audio = if audio::audio_is_available() {
                    AudioDecoder::from_bytes(body)
                } else {
                    None
                };
                (decoder, audio)
            }
            Self::File(path) => {
                let decoder = Decoder::open(File::open(path).ok()?)?;
                let audio = if audio::audio_is_available() {
                    File::open(path).ok().and_then(AudioDecoder::open)
                } else {
                    None
                };
                (decoder, audio)
            }
        };
        let len = (decoder.width() as usize).checked_mul(decoder.height() as usize)?;
        let mut frames = [Vec::new(), Vec::new()];
        for frame in &mut frames {
            frame.try_reserve_exact(len).ok()?;
            frame.resize(len, 0);
        }
        Some((decoder, audio, frames))
    }
}

pub fn open(index: usize, url: http::Url, source: Source<'_>) {
    clear(index);
    let st = state();
    let tab = &mut st.tabs[index];
    tab.webview.navigate_clear();
    tab.is_loading = false;
    let text = ui::format_url(&url);
    if tab.history.get(tab.history_pos) != Some(&text) {
        tab.history.truncate(tab.history_pos + 1);
        tab.history.push(text.clone());
        tab.history_pos = tab.history.len() - 1;
    }
    tab.url_text = text;
    tab.current_url = Some(url);
    tab.page_title = String::from("Video");
    if let Some((decoder, audio, frame)) = source.decode() {
        let (w, h) = (decoder.width(), decoder.height());
        let canvas = Canvas::new(w, h);
        canvas.set_dock(libanyui_client::DOCK_FILL);
        canvas.set_color(0xff000000);
        canvas.on_click(|_| {
            let st = state();
            if let Some(p) = st.tabs[st.active_tab].media.as_mut() {
                if p.clock.ended {
                    return;
                }
                p.paused = !p.paused;
                p.visible(true);
            }
        });
        tab.webview.scroll_view().set_visible(false);
        st.content_view.add(&canvas);
        let mut player = Player::new(Target::Document(canvas), decoder, audio, frame);
        player.visible(index == st.active_tab);
        tab.media = Some(player);
        tab.load_state.mark_interactive();
        tab.status_text = String::from("Video · Click to pause or resume");
    } else {
        tab.load_state.mark_failed();
        tab.status_text = String::from("Unsupported video");
    }
    if index == st.active_tab {
        st.url_field.set_text(&tab.url_text);
        ui::update_title();
        ui::update_status();
    }
    ui::update_tab_labels();
}

pub fn play_embedded(index: usize, node_id: usize, src: String) {
    let tab = &mut state().tabs[index];
    if let Some(p) = tab.media.as_mut() {
        if matches!(&p.target, Target::Embedded(node, current) if *node == node_id && *current == src)
            && !p.clock.ended
        {
            p.paused = !p.paused;
            p.visible(true);
            return;
        }
    }
    let Some(base) = &tab.current_url else { return };
    if src
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|part| part.contains(':'))
        && !src.starts_with("https://")
        && !src.starts_with("http://")
    {
        return;
    }
    let url = http::resolve_url(base, &src);
    if !matches!(url.scheme.as_str(), "http" | "https")
        || (base.scheme == "https" && url.scheme != "https")
    {
        return;
    }
    crate::net_worker::submit(crate::net_worker::FetchRequest::Video {
        tab_index: index,
        node_id,
        src,
        url,
        generation: tab.load_state.generation,
    });
    crate::ensure_net_poll_timer();
    tab.status_text = String::from("Loading video…");
    ui::update_status();
}

pub fn received(
    index: usize,
    generation: u32,
    node_id: usize,
    src: &str,
    response: Option<http::Response>,
) {
    let st = state();
    let Some(tab) = st.tabs.get(index) else {
        return;
    };
    if !tab.load_state.generation_matches(generation)
        || tab.webview.video_controls_source(node_id) != Some(src)
    {
        return;
    }
    let decoded = response
        .filter(|r| r.status == 200 && video_response(&r.headers))
        .and_then(|r| Source::Response(r.body).decode());
    if let Some((decoder, audio, frame)) = decoded {
        clear(index);
        let mut player = Player::new(
            Target::Embedded(node_id, String::from(src)),
            decoder,
            audio,
            frame,
        );
        player.visible(index == st.active_tab);
        st.tabs[index].media = Some(player);
        st.tabs[index].status_text = String::from("Video · Click to pause or resume");
    } else {
        st.tabs[index].status_text = String::from("Could not play video");
    }
    if index == st.active_tab {
        ui::update_status();
    }
}
