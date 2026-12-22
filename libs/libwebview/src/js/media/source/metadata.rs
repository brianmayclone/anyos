// SPDX-License-Identifier: MIT
//! An attached MSE player may wait for loadedmetadata before ever calling
//! play(). Parse intrinsic dimensions from the initialization segment, but
//! leave loadeddata, canplay and promise settlement to the native decoder.
use super::{mp4, webm, Source};
use crate::{
    dom::Dom,
    js::{
        media::{Queue, VideoFrames},
        EventData, JsRuntime,
    },
};
use libjs::JsValue;

impl Queue {
    pub(in crate::js) fn metadata_pending(&self) -> bool {
        self.store
            .borrow()
            .sources
            .iter()
            .any(|s| s.metadata_pending)
    }
}

impl Source {
    fn take_metadata(&mut self) -> Option<(i64, VideoFrames, f64)> {
        self.metadata_pending = false;
        let key = self.node?;
        if self.tracks.iter().any(|t| !t.initialized) {
            return None;
        }
        let video = self.tracks.iter().find(|t| !t.audio)?;
        let (width, height) = if video.webm {
            webm::dimensions(&video.bytes)?
        } else {
            mp4::dimensions(&video.bytes)?
        };
        let duration = self.object.get_property("duration").to_number();
        let frames = VideoFrames {
            width,
            height,
            ..VideoFrames::default()
        };
        Some((key, frames, duration))
    }
}

impl JsRuntime {
    pub(in crate::js) fn dispatch_metadata(&mut self, dom: &Dom) -> bool {
        let entry = {
            let queue = self.media.borrow();
            let mut store = queue.store.borrow_mut();
            let Some(source) = store.sources.iter_mut().find(|s| s.metadata_pending) else {
                return false;
            };
            source.take_metadata()
        };
        let Some((key, frames, duration)) = entry else {
            return true;
        };
        let Some(id) = self.resolve_style_node(key) else {
            return true;
        };
        if id >= dom.nodes.len() || dom.tag(id) != Some(crate::dom::Tag::Video) {
            return true;
        }
        let Some(video) = self.element_wrappers.get(&(id as i64)) else {
            return true;
        };
        if video.get_property("readyState").to_number() != 0.
            || !matches!(video.get_property("error"), JsValue::Null)
        {
            return true;
        }
        frames.apply(video);
        if duration >= 0. {
            video.set_property("duration".into(), JsValue::Number(duration));
        }
        video.set_property("readyState".into(), JsValue::Number(1.));
        self.dispatch_event(dom, id, "loadedmetadata", &EventData::None);
        true
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::{
        js::media::{VideoEvent, VideoUpdate},
        WebView,
    };
    use alloc::{vec, vec::Vec};

    fn atom(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut out = ((8 + bytes.len()) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(bytes);
        out
    }

    fn init() -> Vec<u8> {
        visual_init(b"avc1", b"avcC", &[1, 66, 0, 30, 255, 224, 0])
    }

    fn visual_init(codec: &[u8; 4], config: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut entry = vec![0; 78];
        entry[24..28].copy_from_slice(&[1, 224, 1, 14]);
        entry.extend(atom(config, data));
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(atom(codec, &entry));
        let mut media = atom(b"hdlr", b"\0\0\0\0\0\0\0\0vide");
        media.extend(atom(b"minf", &atom(b"stbl", &atom(b"stsd", &stsd))));
        atom(b"moov", &atom(b"trak", &atom(b"mdia", &media)))
    }

    #[test]
    fn av1_metadata_requires_a_valid_decoder_configuration_record() {
        let mut view = WebView::new(300, 240);
        view.set_html_no_js("<video></video>");
        view.enable_video_playback(true);
        view.set_av1_decoder_probe(|| true);
        view.execute_js(&[alloc::format!(r#"
            const s=new MediaSource(), v=document.querySelector('video');
            v.onloadedmetadata=()=>{{ console.log(v.readyState,v.videoWidth,v.videoHeight); v.play(); }};
            s.onsourceopen=()=>{{
                const b=s.addSourceBuffer('video/mp4; codecs="av01.0.01M.08"');
                b.appendBuffer(new Uint8Array({:?}));
            }};
            v.src=URL.createObjectURL(s);
        "#, visual_init(b"av01", b"av1C", &[0x81, 1, 12, 0]))]);
        view.run_timers_with_budget(5, 8);
        assert_eq!(view.js_console().join(" "), "1 480 270");
        assert_eq!(view.take_video_commands().len(), 1);
        for bad in [&[][..], &[0x81, 1, 12], &[1, 1, 12, 0], &[0x81, 1, 12, 1]] {
            assert!(mp4::dimensions(&visual_init(b"av01", b"av1C", bad)).is_none());
        }
    }

    fn page(remove: bool) -> WebView {
        let mut view = WebView::new(300, 240);
        view.set_html_no_js("<video></video>");
        view.enable_video_playback(true);
        view.execute_js(&[alloc::format!(
            r#"
            const s=new MediaSource(), v=document.querySelector('video');
            v.addEventListener("loadedmetadata",()=>{{
                console.log("meta",v.readyState,v.videoWidth,v.videoHeight,v.paused,v.duration);
                v.play().then(()=>console.log("resolved"));
            }});
            v.addEventListener("loadeddata",()=>console.log("data",v.duration));
            s.onsourceopen=()=>{{
                const b=s.addSourceBuffer('video/mp4; codecs="avc1.42C01E"');
                s.duration=14;
                b.onupdateend=()=>{{ if ({remove}) v.src='other.mp4'; }};
                b.appendBuffer(new Uint8Array({:?}));
            }};
            v.src=URL.createObjectURL(s);
        "#,
            init()
        )]);
        view.run_timers_with_budget(5, 8);
        view
    }

    #[test]
    fn metadata_can_trigger_play_before_the_first_frame() {
        let mut view = page(false);
        assert_eq!(view.js_console().join(" "), "meta 1 480 270 true 14");
        let commands = view.take_video_commands();
        assert_eq!(commands.len(), 1);
        assert!(commands[0].1);
        view.queue_video_update(VideoUpdate {
            id: commands[0].0,
            event: VideoEvent::Playing,
            position_ms: 0,
            duration_ms: 0,
            frames: VideoFrames {
                width: 480,
                height: 270,
                displayed: 1,
                dropped: 0,
                growing_until_ms: Some(3000),
            },
        });
        view.run_timers_with_budget(5, 8);
        assert_eq!(
            view.js_console().join(" "),
            "meta 1 480 270 true 14 data 14 resolved"
        );
    }

    #[test]
    fn replacing_source_before_metadata_dispatch_cancels_the_event() {
        let mut view = page(true);
        assert!(view.js_console().is_empty());
        assert!(view.take_video_commands().is_empty());
        let bytes = init();
        assert!(mp4::dimensions(&bytes[..bytes.len() - 1]).is_none());
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn webm_live_metadata_waits_for_both_tracks_before_play() {
    let mut page = crate::WebView::new_headless(300, 240);
    page.set_html_no_js("<video></video>");
    page.enable_video_playback(true);
    page.execute_js(&[r#"
        const s=new MediaSource(), v=document.querySelector('video');
        const init=[26,69,223,163,128,24,83,128,103,1,255,255,255,255,255,255,255,22,84,174,107];
        v.onloadedmetadata=()=>{
            console.log("meta",v.readyState,v.videoWidth,v.videoHeight,s.activeSourceBuffers.length);
            v.play();
        };
        s.onsourceopen=()=>{
            const b=s.addSourceBuffer('video/webm; codecs="vp9"');
            const a=s.addSourceBuffer('audio/webm; codecs="opus"');
            b.appendBuffer(new Uint8Array(init.concat([150,174,148,131,129,1,134,133,86,95,86,80,57,224,136,176,130,1,224,186,130,1,14])));
            window.audio=a;
        };
        v.src=URL.createObjectURL(s);
    "#.into()]);
    page.run_timers_with_budget(5, 8);
    assert!(page.js_console().is_empty());
    page.execute_js(&[r#"
        window.audio.appendBuffer(new Uint8Array(init.concat([141,174,139,131,129,2,134,134,65,95,79,80,85,83])));
    "#.into()]);
    page.run_timers_with_budget(5, 8);
    assert_eq!(page.js_console().join(" "), "meta 1 480 270 2");
    assert_eq!(page.take_video_commands().len(), 1);
}
