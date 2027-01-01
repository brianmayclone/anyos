// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Timestamp-driven video playback with a Motion JPEG fallback.
#![no_std]
#![no_main]

mod clock;
use anyos_std::{audio, format, fs, sys::uptime_ms, Vec};
use anyui::Widget;
use clock::{frame_ms, Playback, Update};
use core::task::Poll;
use libanyui_client as anyui;
use libvideo::{sound::SoundTrack, AudioDecoder};

anyos_std::entry!(main);

const BG: u32 = 0xff101010;
/// The height of the toolbar of the Finder.
const CONTROLS_H: u32 = 46;
/// Small videos get a window in which the controls have room.
const MIN_W: u32 = 480;
const MIN_H: u32 = 270;
/// Sound waiting in the system, against pictures that take long to decode.
const SOUND_AHEAD: u64 = 120;

enum Source {
    Video(libvideo::Decoder),
    Mjv {
        data: Vec<u8>,
        scratch: Vec<u8>,
        next: u32,
        frames: u32,
    },
}

struct Clip {
    source: Source,
    width: u32,
    height: u32,
    fps_milli: u32,
    duration: u64,
}

fn buffer<T: Default + Clone>(len: usize) -> Option<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).ok()?;
    v.resize(len, T::default());
    Some(v)
}

fn read_mjv(mut file: fs::File) -> Option<Vec<u8>> {
    use fs::Read;
    if fs::lseek(file.fd(), 0, fs::SEEK_SET) != 0 {
        return None;
    }
    let size = file.metadata().ok()?[1] as usize;
    if size == 0 {
        return None;
    }
    // Read straight into the final allocation. EOF probes on a full Vec
    // would otherwise double capacity for large files.
    let mut bytes = buffer(size)?;
    let mut pos = 0;
    while pos < size {
        let n = file
            .read(&mut bytes[pos..(pos + 128 * 1024).min(size)])
            .ok()?;
        if n == 0 {
            return None;
        }
        pos += n;
    }
    Some(bytes)
}

impl Clip {
    fn open(file: fs::File) -> Option<Self> {
        let mut magic = [0; 4];
        if fs::read(file.fd(), &mut magic) != 4 {
            return None;
        }
        if &magic != b"MJV1" {
            let decoder = libvideo::Decoder::open(file)?;
            Some(Self {
                width: decoder.width(),
                height: decoder.height(),
                fps_milli: decoder.fps_milli(),
                duration: decoder.duration_ms(),
                source: Source::Video(decoder),
            })
        } else {
            let data = read_mjv(file)?;
            let info = libimage_client::video_probe(&data)?;
            let fps_milli = info.fps.checked_mul(1000)?;
            if fps_milli == 0 || info.num_frames == 0 {
                return None;
            }
            Some(Self {
                width: info.width,
                height: info.height,
                fps_milli,
                duration: frame_ms(info.num_frames, fps_milli),
                source: Source::Mjv {
                    data,
                    scratch: buffer(info.scratch_needed as usize)?,
                    next: 0,
                    frames: info.num_frames,
                },
            })
        }
    }

    fn poll_frame(&mut self, pixels: &mut [u32]) -> Result<Poll<Option<u64>>, ()> {
        match &mut self.source {
            Source::Video(decoder) => decoder.poll_frame(pixels),
            Source::Mjv {
                data,
                scratch,
                next,
                frames,
            } => {
                if *next >= *frames {
                    return Ok(Poll::Ready(None));
                }
                libimage_client::video_decode_frame(data, *frames, *next, pixels, scratch)
                    .map_err(|_| ())?;
                let pts = frame_ms(*next, self.fps_milli);
                *next += 1;
                Ok(Poll::Ready(Some(pts)))
            }
        }
    }

    fn seek(&mut self, ms: u64) -> bool {
        match &mut self.source {
            Source::Video(decoder) => decoder.seek_ms(ms),
            Source::Mjv { next, frames, .. } => {
                *next = (ms.saturating_mul(self.fps_milli as u64) / 1_000_000)
                    .min((*frames - 1) as u64) as u32;
                true
            }
        }
    }
}

/// The sound of the video, if it has any and the computer can play it.
fn open_sound(clip: &Clip, path: &str) -> Option<SoundTrack<AudioDecoder>> {
    if !matches!(clip.source, Source::Video(_)) || !audio::audio_is_available() {
        return None;
    }
    let mut decoder = AudioDecoder::open(fs::File::open(path).ok()?)?;
    // A file without sound only shows here.
    let mut probe = buffer(8192)?;
    (decoder.next_pcm(&mut probe).ok()?.is_some() && decoder.seek_ms(0)).then(|| SoundTrack::new(decoder))
}

struct AppState {
    clip: Clip,
    sound: Option<SoundTrack<AudioDecoder>>,
    volume: u32,
    muted: bool,
    max_skew: u64,
    btn_volume: anyui::IconButton,
    sld_volume: anyui::Slider,
    clock: Playback,
    pixels: [Vec<u32>; 2],
    canvas: anyui::Canvas,
    canvas_size: (usize, usize),
    columns: Vec<usize>,
    resize: bool,
    looping: bool,
    bench: bool,
    started: Option<u32>,
    decode_ms: u64,
    blit_ms: u64,
    decoded: u64,
    btn_play: anyui::IconButton,
    btn_loop: anyui::IconButton,
    lbl_time: anyui::Label,
    progress: anyui::Slider,
    last_second: u64,
    last_pct: u32,
}

anyos_std::global_app_state!(AppState);

fn error(bench: bool, why: &str) {
    if bench {
        anyos_std::println!("VIDEO_ERROR reason={}", why);
    } else {
        anyos_std::println!("videoplayer: {}", why);
        let text = anyos_std::i18n::t("This video could not be played.");
        anyui::MessageBox::show(anyui::MessageBoxType::Warning, text, None);
    }
}

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let args = anyos_std::process::args(&mut args_buf).trim();
    let bench = args.split_whitespace().next() == Some("--bench");
    let path = if bench { args[7..].trim_start() } else { args }.trim_matches('"');
    if !anyui::init() {
        return error(bench, "window system unavailable");
    }
    anyos_std::i18n::init();
    // Started without a video, for example from Applications: ask for one.
    let chosen;
    let path = if !path.is_empty() {
        path
    } else if bench {
        return error(bench, "videoplayer [--bench] <video>");
    } else {
        match anyui::FileDialog::open_file() {
            Some(file) => {
                chosen = file;
                chosen.as_str()
            }
            None => return,
        }
    };
    let Ok(file) = fs::File::open(path) else {
        return error(bench, "cannot read file");
    };
    let Some(clip) = Clip::open(file) else {
        return error(bench, "unsupported or corrupt video");
    };
    let sound = open_sound(&clip, path);
    let Some(len) = clip.width.checked_mul(clip.height).filter(|n| *n != 0) else {
        return error(bench, "invalid dimensions");
    };
    let (Some(front), Some(back)) = (buffer(len as usize), buffer(len as usize)) else {
        return error(bench, "insufficient memory");
    };
    let (scr_w, scr_h) = anyui::screen_size();
    let (scr_w, scr_h) = if scr_w == 0 || scr_h == 0 {
        (1024, 768)
    } else {
        (scr_w, scr_h)
    };
    // Preserve room for the titlebar, menu and dock even on small desktops.
    let (min_w, min_h) = if bench { (260, 150) } else { (MIN_W, MIN_H + CONTROLS_H) };
    let win_w = clip.width.max(min_w).min(scr_w.saturating_sub(24).max(1));
    let win_h = clip
        .height
        .saturating_add(CONTROLS_H)
        .max(min_h)
        .min(scr_h.saturating_sub(128).max(CONTROLS_H + 1));
    let filename = path.rsplit('/').next().unwrap_or(path);
    let win = anyui::Window::new(filename, -1, -1, win_w, win_h);
    win.set_min_size(320, 200);
    let tc = anyui::theme::colors();
    // Bottom controls bar (DOCK_BOTTOM, add before DOCK_FILL)
    let controls = anyui::View::new();
    controls.set_dock(anyui::DOCK_BOTTOM);
    controls.set_size(win_w, CONTROLS_H);
    controls.set_color(tc.toolbar_bg);
    controls.set_padding(9, 8, 9, 8);
    win.add(&controls);
    let tool = |dock, tip: &str, action: fn()| {
        let button = anyui::IconButton::new("");
        button.set_flat_style(true);
        button.set_dock(dock);
        button.set_size(32, 30);
        button.set_tooltip(anyos_std::i18n::t(tip));
        button.on_click(move |_| action());
        controls.add(&button);
        button
    };
    let btn_play = tool(anyui::DOCK_LEFT, "Play/Pause", || app().toggle());
    let btn_loop = tool(anyui::DOCK_RIGHT, "Loop", || app().set_loop(!app().looping));

    let sld_volume = anyui::Slider::new(100);
    sld_volume.set_dock(anyui::DOCK_RIGHT);
    sld_volume.set_size(76, 30);
    sld_volume.set_margin(2, 0, 8, 0);
    sld_volume.set_tooltip(anyos_std::i18n::t("Volume"));
    sld_volume.on_value_changed(|e| app().set_volume(e.value.min(100), false));
    controls.add(&sld_volume);
    let btn_volume = tool(anyui::DOCK_RIGHT, "Mute", || app().set_volume(app().volume, !app().muted));
    if sound.is_none() {
        sld_volume.set_visible(false);
        btn_volume.set_visible(false);
    }

    let lbl_time = anyui::Label::new("0:00 / 0:00");
    lbl_time.set_dock(anyui::DOCK_RIGHT);
    lbl_time.set_size(104, 30);
    lbl_time.set_padding(0, 7, 0, 0);
    lbl_time.set_font_size(12);
    lbl_time.set_text_align(anyui::TEXT_ALIGN_CENTER);
    lbl_time.set_text_color(tc.text_secondary);
    controls.add(&lbl_time);

    let progress = anyui::Slider::new(0);
    progress.set_dock(anyui::DOCK_FILL);
    progress.set_margin(8, 0, 4, 0);
    progress.on_value_changed(|e| {
        let a = app();
        if a.last_pct != e.value && a.clip.duration > 0 {
            a.seek(a.clip.duration * e.value as u64 / 100, a.clock.playing);
        }
    });
    controls.add(&progress);

    // Canvas for video frames (DOCK_FILL, add last)
    let canvas = anyui::Canvas::new(win_w, win_h.saturating_sub(CONTROLS_H));
    canvas.set_dock(anyui::DOCK_FILL);
    canvas.set_color(BG);
    win.add(&canvas);
    unsafe {
        APP = Some(AppState {
            clock: Playback::new(clip.fps_milli, clip.duration),
            clip,
            sound,
            volume: 100,
            muted: false,
            max_skew: 0,
            btn_volume,
            sld_volume,
            pixels: [front, back],
            canvas,
            canvas_size: (0, 0),
            columns: Vec::new(),
            resize: true,
            looping: !bench,
            bench,
            started: None,
            decode_ms: 0,
            blit_ms: 0,
            decoded: 0,
            btn_play,
            btn_loop,
            lbl_time,
            progress,
            last_second: u64::MAX,
            last_pct: u32::MAX,
        });
    }
    app().show_playing(true);
    app().set_loop(!bench);
    app().set_volume(100, false);
    let mut mb = anyui::MenuBarBuilder::new()
        .menu(anyos_std::i18n::t("File"))
        .item(1, anyos_std::i18n::t("Quit"), 0)
        .end_menu()
        .menu(anyos_std::i18n::t("Playback"))
        .item(10, anyos_std::i18n::t("Play/Pause"), 0)
        .item(11, anyos_std::i18n::t("Stop"), 0)
        .separator()
        .item(12, anyos_std::i18n::t("Loop"), 0)
        .end_menu();
    let menu_data = mb.build();
    let menu = anyui::MenuBar::set(win.id(), menu_data);
    menu.on_item(|e| match e.item_id {
        1 => anyui::quit(),
        10 => app().toggle(),
        11 => app().seek(0, false),
        12 => app().set_loop(!app().looping),
        _ => {}
    });
    win.on_key_down(|ke| {
        let a = app();
        let pos = a.clock.position;
        match ke.keycode {
            anyui::KEY_ESCAPE => anyui::quit(),
            anyui::KEY_SPACE => a.toggle(),
            anyui::KEY_HOME => a.seek(0, a.clock.playing),
            anyui::KEY_LEFT => a.seek(pos.saturating_sub(1000), a.clock.playing),
            anyui::KEY_RIGHT => a.seek(pos.saturating_add(1000), a.clock.playing),
            anyui::KEY_UP => a.set_volume((a.volume + 5).min(100), false),
            anyui::KEY_DOWN => a.set_volume(a.volume.saturating_sub(5), a.muted),
            _ => {}
        }
    });
    win.on_resize(|_| app().resize = true);
    win.on_theme_changed(|_| {
        let a = app();
        a.show_playing(a.clock.playing);
        a.set_loop(a.looping);
        a.set_volume(a.volume, a.muted);
    });
    win.on_close(|_| anyui::quit());
    anyui::set_timer(4, || {
        let a = app();
        if let Err(why) = a.tick() {
            error(a.bench, why);
            anyui::quit();
        }
    });
    anyui::run();
    audio::audio_stop();
    // Global state does not run Drop at process exit.
    unsafe {
        APP = None;
    }
}

impl AppState {
    fn playing(&mut self, playing: bool) {
        self.clock.set_playing(uptime_ms(), playing);
        self.show_playing(playing);
        if !playing {
            self.restart_sound();
        }
    }

    /// Nothing that waits in the system is heard any more. The sound goes on
    /// where the picture is.
    fn restart_sound(&mut self) {
        let Some(sound) = &mut self.sound else { return };
        audio::audio_stop();
        if !sound.seek(self.clock.position + self.clock.origin()) {
            self.sound = None;
        }
    }

    fn play_sound(&mut self) {
        let Some(sound) = &mut self.sound else { return };
        if !self.clock.playing || !self.clock.visible() {
            return;
        }
        let now = self.clock.position + self.clock.origin();
        let write = |pcm: &[i16]| {
            // The output format is little-endian i16, the layout of the slice.
            let bytes = unsafe { core::slice::from_raw_parts(pcm.as_ptr().cast(), core::mem::size_of_val(pcm)) };
            audio::audio_write(bytes) as usize / 4
        };
        if sound.pump(now, now + SOUND_AHEAD, write).is_err() {
            anyos_std::println!("videoplayer: the sound cannot be decoded");
            self.sound = None;
            return;
        }
        if let Some(heard) = sound.heard(audio::audio_pending_frames() as usize) {
            let heard = heard.saturating_sub(self.clock.origin());
            if self.clock.position > 1000 {
                self.max_skew = self.max_skew.max(self.clock.position.abs_diff(heard));
            }
            self.clock.follow(heard);
        }
    }

    fn set_volume(&mut self, volume: u32, muted: bool) {
        self.volume = volume;
        self.muted = muted;
        let shown = if muted { 0 } else { volume };
        if let Some(sound) = &mut self.sound {
            sound.gain = shown as f32 / 100.;
        }
        self.sld_volume.set_state(shown);
        let glyph = match shown {
            0 => "volume-off",
            1..=50 => "volume-2",
            _ => "volume",
        };
        self.btn_volume.set_system_icon(glyph, anyui::IconType::Outline, anyui::theme::colors().text, 19);
    }

    fn show_playing(&self, playing: bool) {
        let glyph = if playing { "player-pause" } else { "player-play" };
        let color = anyui::theme::colors().text;
        self.btn_play.set_system_icon(glyph, anyui::IconType::Filled, color, 19);
    }

    /// The button has the accent colour while the video repeats, like the
    /// chosen view in the Finder.
    fn set_loop(&mut self, on: bool) {
        self.looping = on;
        let tc = anyui::theme::colors();
        let color = if on { tc.accent } else { tc.text };
        self.btn_loop.set_system_icon("repeat", anyui::IconType::Outline, color, 19);
    }

    fn toggle(&mut self) {
        if self.clock.ended {
            self.seek(0, true);
        } else {
            self.playing(!self.clock.playing);
        }
    }

    fn seek(&mut self, ms: u64, play: bool) {
        let target = self.clock.seek_target(ms);
        if !self.clip.seek(target) {
            error(self.bench, "seek failed");
            self.playing(false);
            if self.bench {
                anyui::quit();
            }
            return;
        }
        self.clock.seek(target);
        self.playing(play);
        if play {
            self.restart_sound();
        }
    }

    fn tick(&mut self) -> Result<(), &'static str> {
        let now = uptime_ms();
        let start = *self.started.get_or_insert(now);
        let action = self
            .clock
            .tick_poll(now, |slot| {
                let time = uptime_ms();
                let result = self.clip.poll_frame(&mut self.pixels[slot]);
                self.decode_ms += uptime_ms().wrapping_sub(time) as u64;
                if matches!(result, Ok(Poll::Ready(Some(_)))) {
                    self.decoded += 1;
                }
                result
            })
            .map_err(|_| "decode failed or empty stream")?;
        self.play_sound();

        if action == Update::Present || (self.resize && self.clock.visible()) {
            let time = uptime_ms();
            self.draw()?;
            self.blit_ms += uptime_ms().wrapping_sub(time) as u64;
            self.update_controls();
        }
        if action == Update::End {
            self.update_controls();
            if self.bench {
                anyos_std::println!(
                    "VIDEO_OK frames={} dropped={} elapsed_ms={} decoded={} width={} height={} fps_milli={} duration_ms={} last_pts_ms={} decode_ms={} blit_ms={} sound={} max_skew_ms={}",
                    self.clock.displayed, self.clock.dropped, uptime_ms().wrapping_sub(start), self.decoded,
                    self.clip.width, self.clip.height, self.clip.fps_milli, self.clip.duration,
                    self.clock.pts.unwrap_or(0), self.decode_ms, self.blit_ms,
                    self.sound.is_some() as u32, self.max_skew
                );
                anyui::quit();
            } else if self.looping {
                self.seek(0, true);
            } else {
                self.playing(false);
            }
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<(), &'static str> {
        let w = self.canvas.get_stride() as usize;
        let h = self.canvas.get_height() as usize;
        if w == 0 || h == 0 {
            self.resize = true;
            return Ok(());
        }
        let src = &self.pixels[self.clock.front];
        let (sw, sh) = (self.clip.width as usize, self.clip.height as usize);
        let (rw, rh) = clock::fit(sw, sh, w, h);
        let changed = self.canvas_size != (w, h) || self.resize;
        if changed {
            self.canvas_size = (w, h);
            self.resize = false;
            self.columns.resize(rw, 0);
            clock::columns(sw, &mut self.columns);
        }
        if (w, h) == (sw, sh) {
            self.canvas.copy_pixels_from(src);
        } else {
            let len = w
                .checked_mul(h)
                .filter(|n| *n <= 16384 * 16384)
                .ok_or("invalid canvas dimensions")?;
            let ptr = self.canvas.get_buffer();
            if ptr.is_null() {
                return Err("canvas unavailable");
            }
            // Canvas::set_size allocates stride*height pixels. The UI thread
            // owns the buffer until the next widget call. Never cache ptr.
            let dst = unsafe { core::slice::from_raw_parts_mut(ptr, len) };
            if changed {
                dst.fill(BG);
            }
            clock::scale(src, sw, dst, w, &self.columns, rh);
            // A changed control state marks the canvas dirty without copying
            // an extra full frame through a staging buffer.
            self.canvas.set_state((self.clock.displayed as u32 & 1) + 1);
        }
        Ok(())
    }

    fn update_controls(&mut self) {
        let ms = self.clock.position;
        let sec = ms / 1000;
        if self.last_second != sec {
            let total = self.clip.duration.div_ceil(1000);
            let label = if self.clip.duration > 0 {
                format!(
                    "{}:{:02} / {}:{:02}",
                    sec / 60,
                    sec % 60,
                    total / 60,
                    total % 60
                )
            } else {
                format!("{}:{:02} / --:--", sec / 60, sec % 60)
            };
            self.lbl_time.set_text(&label);
            self.last_second = sec;
        }
        let pct = if self.clock.ended {
            100
        } else {
            ms.saturating_mul(100)
                .checked_div(self.clip.duration)
                .unwrap_or(0)
                .min(100) as u32
        };
        if self.last_pct != pct {
            self.last_pct = pct;
            self.progress.set_state(pct);
        }
    }
}
