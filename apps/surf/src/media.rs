// SPDX-License-Identifier: MIT
//! Top-level video documents. Both decoders share the navigation body without
//! ever trusting a remote URL as a local pathname.
use crate::{http, state, ui};
use alloc::{string::String, sync::Arc, vec, vec::Vec};
use anyos_std::{audio, fs::File, sys::uptime_ms};
use libanyui_client::{Canvas, Widget};
use libvideo::{AudioDecoder, Decoder};
use libwebview::js::media::source::{Growing, MediaInput};
use libwebview::{
    js::media::{VideoEvent, VideoUpdate},
    WebView,
};

#[path = "../../videoplayer/src/clock.rs"]
mod clock;
pub(crate) mod fullscreen;
mod preroll;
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
    Embedded(usize, String, bool),
}

pub struct Player {
    target: Target,
    overlay: Option<Canvas>,
    page_scroll: Option<(i32, i32)>,
    growing: Option<Growing>,
    mse_sizes: Option<(usize, usize)>,
    resuming_prefix: bool,
    resume_pts: Option<u64>,
    decoder: Decoder,
    audio: Option<AudioDecoder>,
    pending: Vec<i16>,
    gain: f64,
    audio_authorized: bool,
    pcm_start: u64,
    consumed: usize,
    available: usize,
    samples: u64,
    seeking: bool,
    awaiting_seek_data: bool,
    seek_ticket: Option<u64>,
    looping: bool,
    audio_floor: u64,
    audio_eof: bool,
    frame: [Vec<u32>; 2],
    clock: Playback,
    columns: Vec<usize>,
    last_size: (usize, usize),
    timer: u32,
    paused: bool,
    visible: bool,
    max_gap: u32,
    last_present: Option<u32>,
    last_update: u64,
}

impl Player {
    pub(crate) fn has_overlay(&self) -> bool {
        self.overlay.is_some()
    }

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
            overlay: None,
            page_scroll: None,
            growing: None,
            mse_sizes: None,
            resuming_prefix: false,
            resume_pts: None,
            clock: Playback::new(decoder.fps_milli(), decoder.duration_ms()),
            decoder,
            audio,
            frame,
            pending: vec![0; 2048],
            gain: 1.,
            audio_authorized: false,
            pcm_start: 0,
            consumed: 0,
            available: 0,
            samples: 0,
            seeking: false,
            awaiting_seek_data: false,
            seek_ticket: None,
            looping: false,
            audio_floor: 0,
            audio_eof: false,
            columns: Vec::new(),
            last_size: (0, 0),
            timer: 0,
            visible: false,
            paused: false,
            max_gap: 0,
            last_present: None,
            last_update: 0,
        }
    }

    pub fn visible(&mut self, visible: bool) {
        self.visible = visible;
        if let Target::Document(canvas) = &self.target {
            canvas.set_visible(visible);
        }
        self.clock
            .set_playing(uptime_ms(), visible && !self.seeking && !self.awaiting_seek_data && !self.paused && !self.clock.ended);
        let running = !self.awaiting_seek_data && (self.clock.playing || (visible && self.seeking));
        if running && self.timer == 0 {
            self.timer = libanyui_client::set_timer(8, tick);
        } else if !running {
            crate::defer_kill_timer(core::mem::take(&mut self.timer));
        }
        self.last_present = None;
    }

    fn notify(&self, view: &mut WebView, event: VideoEvent) {
        if let Target::Embedded(id, _, _) = self.target {
            view.queue_video_update(VideoUpdate {
                id,
                event,
                position_ms: self.clock.position,
                duration_ms: self.clock.duration,
                frames: libwebview::js::media::VideoFrames {
                    width: self.decoder.width(),
                    height: self.decoder.height(),
                    displayed: self.clock.displayed,
                    dropped: self.clock.dropped,
                    growing_until_ms: self.growing.map(|g| g.buffered_ms),
                },
            });
        }
    }

    // Refresh only between JS runs. Neither decoder can observe a partially
    // appended chunk, and no seek can reach an unavailable cue at the tail.
    fn refresh_prefix(&mut self, view: &WebView) -> Result<(), ()> {
        let Some(previous) = self.mse_sizes else { return Ok(()) };
        if self.clock.ended { return Ok(()); }
        let Target::Embedded(node, ref src, _) = self.target else { return Err(()) };
        let (video, audio, growing) = match view.media_snapshot(node, src, false) {
            MediaInput::Ready { video, audio, growing } => (video, audio, growing),
            MediaInput::Pending => return Ok(()),
            MediaInput::Missing => return Err(()),
        };
        let sizes = (video.len(), audio.as_ref().map_or(video.len(), |a| a.len()));
        let Some(old) = self.growing else {
            // A clean endOfStream may have been reopened and closed again in
            // one JS turn. FFmpeg has already cached the old finite length;
            // it cannot see an extended buffer via extend_prefix alone.
            if sizes == previous { return Ok(()); }
            if sizes.0 < previous.0 || sizes.1 < previous.1 { return Err(()); }
            let target = self.clock.position;
            // Separate SourceBuffers can append in different JS turns. Once
            // growing, both decoders must accept the next extension, even
            // if only the other track has received new bytes so far.
            if self.audio.is_some() && (growing.is_some() || sizes.1 != previous.1) {
                let body = audio.unwrap_or_else(|| video.clone());
                let size = growing.map_or(body.len(), |p| p.audio_size);
                let mut next = AudioDecoder::from_prefix(body, size).ok_or(())?;
                // Never replay PCM already delivered to the sound device.
                let floor = target.max(self.pcm_start.saturating_add((self.consumed / 48) as u64));
                if !next.seek_ms(floor) { return Err(()); }
                self.audio = Some(next);
                self.available = 0;
                self.consumed = 0;
                self.audio_floor = floor;
                self.audio_eof = false;
            }
            if growing.is_some() || sizes.0 != previous.0 {
                let size = growing.map_or(video.len(), |p| p.video_size);
                let mut next = Decoder::from_prefix(video, size).ok_or(())?;
                if next.width() != self.decoder.width() || next.height() != self.decoder.height()
                    || !next.seek_ms(target)
                {
                    return Err(());
                }
                self.clock.duration = view.finished_media_duration_ms(node, src)
                    .unwrap_or_else(|| next.duration_ms());
                self.decoder = next;
                // Reuse bounded keyframe preroll, without inventing a DOM seek
                // or presenting the same picture again at the handoff.
                if !self.seeking {
                    self.resuming_prefix = true;
                    self.resume_pts = self.clock.pts;
                }
                self.clock.seek(target);
                self.seeking = true;
                let last = self.last_present;
                self.visible(self.visible);
                self.last_present = last;
            }
            self.mse_sizes = Some(sizes);
            self.growing = growing;
            return Ok(());
        };
        if let Some(next) = growing {
            if next.video_size != old.video_size || next.audio_size != old.audio_size {
                return Err(());
            }
            if next.buffered_ms <= old.buffered_ms {
                return Ok(());
            }
        } else if (old.video_size != 0 && video.len() != old.video_size)
            || (old.audio_size != 0 && audio.as_ref().unwrap_or(&video).len() != old.audio_size) {
            return Err(());
        }
        let audio = audio.unwrap_or_else(|| video.clone());
        if !self.decoder.extend_prefix(video)
            || self.audio.as_mut().is_some_and(|track| !track.extend_prefix(audio)) {
            return Err(());
        }
        if growing.is_none() {
            if old.video_size == 0 {
                if let Some(ms) = view.finished_media_duration_ms(node, src) {
                    self.clock.duration = ms;
                }
            }
            self.decoder.finish_prefix();
            if let Some(track) = self.audio.as_mut() {
                track.finish_prefix();
            }
        }
        self.mse_sizes = Some(sizes);
        self.growing = growing;
        if !self.seeking && !self.awaiting_seek_data && !self.clock.playing && !self.paused && self.visible {
            self.clock.set_playing(uptime_ms(), true);
        }
        Ok(())
    }

    fn apply_seek(&mut self, view: &mut WebView) {
        let Target::Embedded(node, ref src, _) = self.target else { return };
        if view.video_source(node) != Some(src.as_str()) {
            return;
        }
        let end = match self.growing {
            None => None,
            // Sequential fragmented MP4 has no end-of-file cues. Keep
            // the same headroom as tick() on both audio and video.
            Some(p) if p.video_size == 0 && p.audio_size == 0 => {
                Some(p.buffered_ms.saturating_sub(450))
            }
            // Never make a partial indexed file seek into unavailable data.
            Some(_) => return,
        };
        let next = view.begin_video_seek(node, end);
        let waiting = end.is_some() && next.is_none() && view.video_seek_waiting(node);
        if waiting != self.awaiting_seek_data {
            // Suspend the old frame and PCM pump while the script loads
            // more fragments. Keep the user's pause state independent.
            self.awaiting_seek_data = waiting;
            self.visible(self.visible);
            if waiting {
                crate::schedule_js_runtime_timer();
            }
        }
        let Some((ticket, ms)) = next else { return };
        // An explicit seek after playback completed stays paused. A loop
        // rewinds the same video and audio decoders while still playing.
        self.paused |= self.clock.ended;
        self.seek_ticket = Some(ticket);
        self.seek_to(view, ms);
    }

    fn seek_to(&mut self, view: &mut WebView, ms: u64) {
        self.resuming_prefix = false;
        let target = self.clock.seek_target(ms);
        if !self.decoder.seek_ms(target)
            || self.audio.as_mut().is_some_and(|track| !track.seek_ms(target))
        {
            self.paused = true;
            self.seeking = false;
            let failure = self.seek_ticket.take().map_or(VideoEvent::Failed, VideoEvent::SeekFailed);
            self.visible(self.visible);
            self.notify(view, failure);
            return;
        }
        // Both FFmpeg streams may land on earlier packets. Suppress video
        // preroll and discard audio samples preceding the requested time.
        self.available = 0;
        self.consumed = 0;
        self.audio_floor = target;
        self.audio_eof = false;
        self.last_update = target;
        self.clock.seek(target);
        self.seeking = true;
        self.visible(self.visible);
    }

    fn next_audio_packet(&mut self) -> Result<(), ()> {
        let Some(track) = &mut self.audio else {
            return Ok(());
        };
        let Some((frames, pts)) = track.next_pcm(&mut self.pending)? else {
            self.audio_eof = true;
            return Ok(());
        };
        // Advance the decoder even while muted so unmuting resumes at
        // the video clock. Scale once, including across short writes.
        if self.gain != 1. {
            for sample in &mut self.pending[..frames * 2] {
                *sample = (*sample as f64 * self.gain) as i16;
            }
        }
        self.available = frames;
        let skip = self.audio_floor.saturating_sub(pts).saturating_mul(48);
        self.consumed = skip.min(frames as u64) as usize;
        self.pcm_start = pts;
        Ok(())
    }

    // Decode and trim without sending PCM or exposing intermediate pictures.
    // Once either track reaches the target, keep it parked for the other.
    fn prime_track(&mut self, track: preroll::Track, now: u32, video_pending: &mut bool) -> Result<bool, ()> {
        match track {
            preroll::Track::Audio => {
                if self.audio.is_none() { return Ok(true); }
                for _ in 0..8 {
                    if self.audio_eof || self.consumed < self.available { return Ok(true); }
                    if self.next_audio_packet().is_err() {
                        self.audio = None;
                        crate::surf_log!("[surf-media] audio decode failed during seek");
                        return Ok(true);
                    }
                }
                Ok(self.audio_eof || self.consumed < self.available)
            }
            preroll::Track::Video => {
                if !self.clock.visible() && !*video_pending {
                    let dropped = self.clock.dropped;
                    self.clock.tick_poll(now, |i| {
                        let frame = self.decoder.poll_frame(&mut self.frame[i])?;
                        *video_pending = frame.is_pending();
                        Ok(frame)
                    })?;
                    self.clock.dropped = dropped;
                }
                Ok(self.clock.visible())
            }
        }
    }

    fn pump(&mut self) -> Result<(), ()> {
        if self.audio_eof || self.paused || !self.clock.visible() {
            return Ok(());
        }
        if self.audio.is_none() { return Ok(()); }
        let now = self.clock.position;
        // Limit decoded audio queued ahead of the displayed video. A short
        // device write leaves its unconsumed samples for the next UI tick.
        for _ in 0..8 {
            if self.consumed == self.available {
                self.next_audio_packet()?;
                if self.audio_eof { break; }
                if self.consumed == self.available { continue; }
            }
            let start = self.pcm_start + self.consumed as u64 / 48;
            // Drain the audio lead as we approach a buffering pause. Otherwise
            // the device runs ahead of the frozen clock and restarts with a
            // single packet instead of the usual queue of several packets.
            if start > now + 65
                || self.growing.is_some_and(|p| start + 450 >= p.buffered_ms)
            {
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
        if self.awaiting_seek_data || !self.visible || (self.paused && !self.seeking) || self.clock.ended {
            return Ok(());
        }
        let now = uptime_ms();
        if self.growing.is_some_and(|p| self.clock.position + 450 >= p.buffered_ms) {
            self.clock.set_playing(now, false);
            return Ok(());
        }
        let change = if self.seeking {
            // Preroll can run several batches. Retry a pending video request
            // only on the next UI tick while still allowing audio to advance.
            let mut video_pending = false;
            if !preroll::step(uptime_ms, |track| self.prime_track(track, now, &mut video_pending))? {
                return Ok(());
            }
            self.clock.set_playing(uptime_ms(), !self.paused);
            if self.resuming_prefix && self.resume_pts.is_some() && self.resume_pts == self.clock.pts {
                self.clock.displayed = self.clock.displayed.saturating_sub(1);
                self.resuming_prefix = false;
                self.seeking = false;
                if self.paused {
                    self.visible(self.visible);
                }
                return Ok(());
            }
            Update::Present
        } else {
            self.clock.tick_poll(now, |i| self.decoder.poll_frame(&mut self.frame[i]))?
        };
        if self.pump().is_err() {
            self.audio = None;
            crate::surf_log!("[surf-media] audio decode failed");
        }
        if change == Update::End {
            // The final picture has had its full display interval. Only
            // rewind complete sources, never a partial streaming prefix.
            if self.looping && !self.paused && !self.seeking && self.growing.is_none() {
                self.seek_to(view, 0);
                if self.seeking {
                    self.notify(view, VideoEvent::LoopSeek);
                }
                return Ok(());
            }
            self.notify(view, VideoEvent::Ended);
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
        if let Target::Embedded(node, src, controls) = &self.target {
            if view.dom().is_some() && view.video_source(*node) != Some(src.as_str()) {
                return Err(());
            }
            if change == Update::Present {
                if self.overlay.is_none() {
                    view.present_video_frame(
                        *node,
                        *controls,
                        &mut self.frame[self.clock.front],
                        self.decoder.width(),
                        self.decoder.height(),
                    );
                }
                if self.seeking {
                    self.seeking = false;
                    let paused = self.paused;
                    let event = if core::mem::take(&mut self.resuming_prefix) {
                        VideoEvent::TimeUpdate
                    } else {
                        match self.seek_ticket.take() {
                            Some(ticket) => VideoEvent::SeekComplete { ticket, paused },
                            None => VideoEvent::Seeked { paused },
                        }
                    };
                    self.notify(view, event);
                    if self.paused {
                        self.visible(self.visible);
                    }
                } else if self.last_present.is_none() {
                    self.notify(view, VideoEvent::Playing);
                } else if self.clock.position >= self.last_update + 250 {
                    self.last_update = self.clock.position;
                    self.notify(view, VideoEvent::TimeUpdate);
                }
            }
        }
        self.paint_canvas(change == Update::Present)?;
        if change == Update::Present {
            if let Some(last) = self.last_present.replace(now) {
                self.max_gap = self.max_gap.max(now.wrapping_sub(last));
            }
        }
        Ok(())
    }

    fn paint_canvas(&mut self, force: bool) -> Result<(), ()> {
        let canvas = match &self.target {
            Target::Document(canvas) => canvas,
            Target::Embedded(..) => match &self.overlay {
                Some(canvas) => canvas,
                None => return Ok(()),
            },
        };
        let size = (canvas.get_stride() as usize, canvas.get_height() as usize);
        if size.0 == 0 || size.1 == 0 || self.seeking || !self.clock.visible() {
            return Ok(());
        }
        if !force && size == self.last_size {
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
        Ok(())
    }
}

pub fn clear(index: usize) {
    let st = state();
    st.tabs[index].pending_video = None;
    st.tabs[index].deferred_video = None;
    st.tabs[index].video_activation = None;
    release_player(index);
}

fn release_player(index: usize) {
    if index == state().active_tab { fullscreen::leave(); }
    let st = state();
    if let Some(player) = st.tabs[index].media.take() {
        crate::defer_kill_timer(player.timer);
        if let Some(canvas) = player.overlay { canvas.remove(); }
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
            let failure = p.seek_ticket.take().map_or(VideoEvent::Failed, VideoEvent::SeekFailed);
            p.notify(&mut tab.webview, failure);
            p.seeking = false;
            p.paused = true;
            p.visible(true);
            st.tabs[i].status_text = crate::tab::status("Video decoding failed");
            ui::update_status();
        }
        crate::schedule_js_runtime_timer();
    }
}

pub enum Source<'a> {
    File(&'a str),
    Response(Vec<u8>),
    Tracks(Arc<Vec<u8>>, Option<Arc<Vec<u8>>>, Option<Growing>),
}

impl Source<'_> {
    fn decode(self) -> Option<(Decoder, Option<AudioDecoder>, [Vec<u32>; 2])> {
        let (decoder, audio) = match self {
            Self::Response(bytes) => return Self::Tracks(Arc::new(bytes), None, None).decode(),
            Self::Tracks(body, audio_track, growing) => {
                let size = growing.map_or(body.len(), |p| p.video_size);
                let decoder = Decoder::from_prefix(body.clone(), size)?;
                let audio = if audio::audio_is_available() {
                    let audio = audio_track.unwrap_or(body);
                    let size = growing.map_or(audio.len(), |p| p.audio_size);
                    AudioDecoder::from_prefix(audio, size)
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
    tab.start_at_top();
    tab.clear_document_images_and_view();
    tab.is_loading = false;
    let text = ui::format_url(&url);
    tab.record_history(&text);
    tab.show_place(false);
    tab.url_text = libwebview::url_privacy::display_url(&text);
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
        tab.status_text = crate::tab::status("Video · Click to pause or resume");
    } else {
        tab.load_state.mark_failed();
        tab.status_text = crate::tab::status("Unsupported video");
    }
    if index == st.active_tab {
        let text = tab.url_text.clone();
        ui::follow_address(&text);
        ui::update_title();
        ui::update_status();
    }
    ui::update_tab_labels();
}

fn signal(view: &mut WebView, id: usize, event: VideoEvent) {
    view.queue_video_update(VideoUpdate {
        id,
        event,
        position_ms: 0,
        duration_ms: 0,
        frames: Default::default(),
    });
}

pub struct PendingVideo {
    node: usize,
    src: String,
    // Preserve the activation that started this request across slow downloads.
    audio_authorized: bool,
}

pub struct DeferredVideo {
    generation: u32,
    node: usize,
    src: String,
    response: Option<http::Response>,
}

pub(crate) const VIDEO_ACTIVATION_MS: u32 = 5000;

fn recent_activation(time: Option<u32>) -> bool {
    time.is_some_and(|time| uptime_ms().wrapping_sub(time) < VIDEO_ACTIVATION_MS)
}

pub fn drain_commands(index: usize) {
    let Some(tab) = state().tabs.get_mut(index) else {
        return;
    };
    if tab.js_worker_busy || tab.webview.dom().is_none() {
        return;
    }
    // A reset cancels the previous source before any deferred response
    // or a new play() from the same script turn can start a decoder.
    for id in tab.webview.take_video_resets() {
        let tab = &mut state().tabs[index];
        if tab.pending_video.as_ref().is_some_and(|p| p.node == id) {
            tab.pending_video = None;
        }
        if tab.deferred_video.as_ref().is_some_and(|p| p.node == id) {
            tab.deferred_video = None;
        }
        if tab.media.as_ref().is_some_and(|p| {
            matches!(p.target, Target::Embedded(node, _, _) if node == id)
        }) {
            release_player(index);
        }
    }
    let tab = &mut state().tabs[index];
    if let Some((node, enter)) = tab.webview.take_video_fullscreen_request() {
        fullscreen::request(index, node, enter);
    }
    let commands = tab.webview.take_video_commands();
    if let Some(waiting) = tab.deferred_video.take() {
        received(
            index,
            waiting.generation,
            waiting.node,
            &waiting.src,
            waiting.response,
        );
    }
    let tab = &mut state().tabs[index];
    if let Some(player) = tab.media.as_mut() {
        if let Target::Embedded(node, _, _) = &player.target {
            player.looping = tab.webview.video_loops(*node);
            player.audio_authorized |= recent_activation(tab.video_activation);
            player.gain = if player.audio_authorized {
                tab.webview.video_volume(*node)
            } else {
                0.
            };
        }
        if player.refresh_prefix(&tab.webview).is_err() {
            player.growing = None;
            player.mse_sizes = None;
            player.awaiting_seek_data = false;
            player.seeking = false;
            player.seek_ticket = None;
            player.paused = true;
            player.visible(player.visible);
            player.notify(&mut tab.webview, VideoEvent::Failed);
        } else {
            player.apply_seek(&mut tab.webview);
        }
    }
    if commands.is_empty() {
        return;
    }
    for (id, play) in commands {
        let tab = &mut state().tabs[index];
        if !play {
            if tab.webview.cancel_media_wait(id) {
                signal(&mut tab.webview, id, VideoEvent::Paused);
            }
            if tab
                .pending_video
                .as_ref()
                .is_some_and(|pending| pending.node == id)
            {
                tab.pending_video = None;
                signal(&mut tab.webview, id, VideoEvent::Paused);
            }
            if let Some(p) = tab.media.as_mut() {
                if matches!(p.target,Target::Embedded(node,_,_) if node==id)
                    && !p.paused
                    && !p.clock.ended
                {
                    p.paused = true;
                    p.visible(p.visible);
                    p.notify(&mut tab.webview, VideoEvent::Paused);
                }
            }
            continue;
        }
        let Some(src) = tab.webview.video_source(id).map(String::from) else {
            signal(&mut tab.webview, id, VideoEvent::Failed);
            continue;
        };
        let active = recent_activation(tab.video_activation);
        if !active && !tab.webview.video_muted(id) {
            signal(&mut tab.webview, id, VideoEvent::PlayDenied);
            continue;
        }
        start(index, id, src, false);
    }
    crate::schedule_js_runtime_timer();
}

pub fn play_embedded(index: usize, node_id: usize, src: String) {
    start(index, node_id, src, true);
    crate::schedule_js_runtime_timer();
}

fn start(index: usize, node_id: usize, src: String, toggle: bool) {
    let tab = &mut state().tabs[index];
    if let Some(p) = tab.media.as_mut() {
        if matches!(&p.target, Target::Embedded(node, current,_) if *node == node_id && *current == src)
            && !p.clock.ended
        {
            if toggle || p.paused {
                p.paused = !p.paused;
                p.visible(p.visible);
            }
            if p.paused || p.last_present.is_some() {
                p.notify(
                    &mut tab.webview,
                    if p.paused {
                        VideoEvent::Paused
                    } else {
                        VideoEvent::Playing
                    },
                );
            }
            return;
        }
    }
    if src.starts_with("blob:") {
        match tab.webview.media_input(node_id, &src) {
            MediaInput::Ready { video, audio, growing } => {
                let authorized = recent_activation(tab.video_activation);
                mount(index, node_id, &src, Some(Source::Tracks(video, audio, growing)), authorized);
            }
            MediaInput::Missing => signal(&mut tab.webview, node_id, VideoEvent::Failed),
            MediaInput::Pending => (),
        }
        return;
    }
    let Some(base) = &tab.current_url else {
        signal(&mut tab.webview, node_id, VideoEvent::Failed);
        return;
    };
    if src
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|part| part.contains(':'))
        && !src.starts_with("https://")
        && !src.starts_with("http://")
    {
        signal(&mut tab.webview, node_id, VideoEvent::Failed);
        return;
    }
    let url = http::resolve_url(&tab.base_url().unwrap_or_else(|| base.clone()), &src);
    if !matches!(url.scheme.as_str(), "http" | "https")
        || (base.scheme == "https" && url.scheme != "https")
    {
        signal(&mut tab.webview, node_id, VideoEvent::Failed);
        return;
    }
    let authorized = recent_activation(tab.video_activation);
    if let Some(pending) = tab.pending_video.as_mut() {
        if pending.node == node_id && pending.src == src {
            pending.audio_authorized |= authorized;
            return;
        }
        signal(&mut tab.webview, pending.node, VideoEvent::Failed);
    }
    tab.webview.select_video_source(node_id, ui::format_url(&url));
    tab.pending_video = Some(PendingVideo {
        node: node_id,
        src: src.clone(),
        audio_authorized: authorized,
    });
    crate::net_worker::submit(crate::net_worker::FetchRequest::Video {
        tab_index: index,
        node_id,
        src,
        url,
        generation: tab.load_state.generation,
    });
    crate::ensure_net_poll_timer();
    tab.status_text = crate::tab::status("Loading video…");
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
    let Some(tab) = st.tabs.get_mut(index) else {
        return;
    };
    if !tab.load_state.generation_matches(generation)
        || !tab
            .pending_video
            .as_ref()
            .is_some_and(|pending| pending.node == node_id && pending.src == src)
    {
        return;
    }
    // A JS worker temporarily owns the DOM. Revalidate the element and URL
    // when it returns instead of misclassifying the missing DOM as a failure.
    if tab.js_worker_busy || tab.webview.dom().is_none() {
        tab.deferred_video = Some(DeferredVideo {
            generation,
            node: node_id,
            src: String::from(src),
            response,
        });
        return;
    }
    let authorized = tab.pending_video.take().is_some_and(|p| p.audio_authorized);
    let source = response
        .filter(|r| {
            r.status == 200
                && video_response(&r.headers)
                && tab.webview.video_source(node_id) == Some(src)
        })
        .map(|r| Source::Response(r.body));
    mount(index, node_id, src, source, authorized);
}

fn mount(index: usize, node_id: usize, src: &str, source: Option<Source<'_>>, authorized: bool) {
    let st = state();
    let tab = &mut st.tabs[index];
    let controls = tab.webview.video_controls_source(node_id).is_some();
    let volume = tab.webview.video_volume(node_id);
    let (growing, sizes) = match &source {
        Some(Source::Tracks(video, audio, progress)) =>
            (*progress, Some((video.len(), audio.as_ref().map_or(video.len(), |a| a.len())))),
        _ => (None, None),
    };
    if let Some((decoder, audio, frame)) = source.and_then(Source::decode) {
        if let Some(player) = tab.media.as_ref() {
            player.notify(&mut tab.webview, VideoEvent::Paused);
        }
        let activation = tab.video_activation;
        clear(index);
        st.tabs[index].video_activation = activation;
        let mut player = Player::new(
            Target::Embedded(node_id, String::from(src), controls),
            decoder,
            audio,
            frame,
        );
        player.audio_authorized = authorized || recent_activation(activation);
        player.gain = if player.audio_authorized { volume } else { 0. };
        player.looping = st.tabs[index].webview.video_loops(node_id);
        player.growing = growing;
        player.mse_sizes = sizes;
        player.visible(index == st.active_tab);
        st.tabs[index].media = Some(player);
        st.tabs[index].status_text = crate::tab::status(if controls {
            "Video · Click to pause or resume"
        } else {
            "Playing video"
        });
    } else {
        signal(&mut tab.webview, node_id, VideoEvent::Failed);
        st.tabs[index].status_text = crate::tab::status("Could not play video");
    }
    if index == st.active_tab {
        ui::update_status();
    }
    crate::schedule_js_runtime_timer();
}
