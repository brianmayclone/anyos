// SPDX-License-Identifier: MIT
//! Finite, contiguous MSE tracks. Remove whole data ranges or exact indexed
//! suffixes. Disjoint ranges require a sample queue rather than a byte prefix.
use super::{fail, mp4, notify, schedule_update, store, webm, JsValue, Vm};

pub(super) fn remove(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [start, end, ..] = args else {
        return fail(vm, "TypeError");
    };
    let (start, end) = (start.to_number(), end.to_number());
    if !start.is_finite() || end.is_nan() {
        return fail(vm, "TypeError");
    }
    let Some(store) = store(vm) else {
        return fail(vm, "InvalidStateError");
    };
    let mut store = store.borrow_mut();
    let Some((source, index)) = store.sources.iter_mut().find_map(|s| {
        let i = s
            .tracks
            .iter()
            .position(|t| t.object.strict_eq(&vm.current_this))?;
        Some((s, i))
    }) else {
        return fail(vm, "InvalidStateError");
    };
    let track = &mut source.tracks[index];
    if source.node.is_none() || track.updating {
        return fail(vm, "InvalidStateError");
    }
    let duration = source.object.get_property("duration").to_number();
    if duration.is_nan() || start < 0. || start > duration || end <= start {
        return fail(vm, "TypeError");
    }
    let keep = match track.range_end {
        None if track.bytes.is_empty() => Some(0),
        Some(until) if start >= until => Some(track.bytes.len()),
        Some(until) if end < until => None,
        _ if !track.initialized => None,
        _ if track.webm
            && start == 0.
            && (end.is_infinite()
                || (webm::complete(&track.bytes) && track.range_end.is_some())) =>
        {
            webm::first_cluster(&track.bytes)
        }
        _ if !track.webm => mp4::suffix(&track.bytes, start),
        _ => None,
    };
    let Some(keep) = keep else {
        return fail(vm, "NotSupportedError");
    };
    if source.ended {
        source.ended = false;
        source
            .object
            .set_property("readyState".into(), JsValue::String("open".into()));
        notify(vm, &source.object, "sourceopen");
    }
    track.remove_to = Some(keep);
    schedule_update(vm, track)
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::super::{indexed_tests::clip, MediaInput, WebView};
    use alloc::string::String;

    #[test]
    fn remove_is_asynchronous_and_validates_bounds() {
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[String::from(
            r#"
            const s=new MediaSource(), v=document.querySelector("video"), seq=[];
            s.onsourceopen=()=>{
                const t = s.addSourceBuffer('video/webm;codecs="vp9"');
                for (const f of [()=>t.remove(0,1),()=>s.duration=5,()=>t.remove(-1,1),
                    ()=>t.remove(1,1),()=>t.remove(6,7),()=>t.remove(0,Infinity),()=>t.abort()]) {
                    try { f(); seq.push(t.updating); } catch(e) { seq.push(e.name); }
                }
                t.onupdatestart=()=>seq.push('start');
                t.onupdate=()=>seq.push('update');
                t.onupdateend=()=>console.log(seq.concat('end').join(','));
            };
            v.src=URL.createObjectURL(s);
        "#,
        )]);
        assert_eq!(
            page.js_console().join(" "),
            "TypeError,false,TypeError,TypeError,TypeError,true,InvalidStateError,start,update,end"
        );
    }

    #[test]
    fn removes_complete_webm_clusters_but_keeps_init_and_ended_snapshot() {
        let header = b"\x1a\x45\xdf\xa3\x80\x18\x53\x80\x67\xa8\x15\x49\xa9\x66\x8e\x2a\xd7\xb1\x83\x0f\x42\x40\x44\x89\x84\x44\x7a\x00\x00\x16\x54\xae\x6b\x85\xae\x83\x83\x81\x01";
        let cluster = b"\x1f\x43\xb6\x75\x86\xe7\x81\x00\xa3\x81\x01";
        let bytes = [header.as_slice(), cluster.as_slice()].concat();
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[alloc::format!(
            r#"
            const s=new MediaSource(),v=document.querySelector("video");
            s.onsourceopen=()=>{{
                s.onsourceopen=null;
                const b=s.addSourceBuffer('video/webm;codecs="vp9"');
                b.appendBuffer(new Uint8Array({bytes:?}));
                v.play();
            }};
            v.src=URL.createObjectURL(s);
        "#
        )]);
        let id = page.take_video_commands()[0].0;
        let url = page.video_source(id).unwrap().to_string();
        let MediaInput::Ready {
            video: snapshot, ..
        } = page.media_snapshot(id, &url, false)
        else {
            panic!()
        };
        page.eval_js_for_devtools(
            "s.endOfStream();const b=s.sourceBuffers[0];console.log(s.duration);b.remove(0,1)",
        );
        page.eval_js_for_devtools(
            "console.log(s.readyState,b.buffered.length,s.activeSourceBuffers.length)",
        );
        let log = page.js_console().join(" ");
        assert!(log.contains("open 0 1"), "{log}");
        assert!(matches!(
            page.media_snapshot(id, &url, false),
            MediaInput::Pending
        ));
        page.eval_js_for_devtools(&alloc::format!(
            "b.appendBuffer(new Uint8Array({cluster:?}))"
        ));
        let MediaInput::Ready { video, .. } = page.media_snapshot(id, &url, false) else {
            panic!()
        };
        assert_eq!(video, snapshot);
        assert_eq!(&**video, &bytes);
    }

    #[test]
    fn removes_indexed_suffix_and_reappends_without_mutating_snapshot() {
        let (bytes, entry) = clip(1);
        let boundary = bytes.len() - (bytes.len() - entry - 48) / 4;
        let mut page = WebView::new(300, 200);
        page.set_html_no_js("<video></video>");
        page.enable_video_playback(true);
        page.execute_js(&[alloc::format!(
            r#"
            const s=new MediaSource(),v=document.querySelector("video");
            s.onsourceopen=()=>{{
                const b=s.addSourceBuffer('video/mp4;codecs="avc1.42C01E"');
                b.appendBuffer(new Uint8Array({bytes:?}));
                v.play();
            }};
            v.src=URL.createObjectURL(s);
        "#
        )]);
        let id = page.take_video_commands()[0].0;
        let url = page.video_source(id).unwrap().to_string();
        let MediaInput::Ready {
            video: snapshot, ..
        } = page.media_snapshot(id, &url, false)
        else {
            panic!()
        };
        page.eval_js_for_devtools(
            r#"
            const t=s.sourceBuffers[0], old=t.buffered;
            try { t.remove(1,2) } catch(e) { console.log(e.name); }
            t.remove(3,4);
        "#,
        );
        let MediaInput::Ready { video: prefix, .. } = page.media_snapshot(id, &url, false) else {
            panic!()
        };
        assert_eq!(&**prefix, &bytes[..boundary]);
        assert_eq!(&**snapshot, &bytes);
        assert_eq!(page.take_video_resets(), [id]);
        page.eval_js_for_devtools(&alloc::format!(
            "console.log(old.end(0),t.buffered.end(0));t.appendBuffer(new Uint8Array({:?}));",
            &bytes[boundary..]
        ));
        let MediaInput::Ready {
            video: restored, ..
        } = page.media_snapshot(id, &url, false)
        else {
            panic!()
        };
        assert_eq!(restored, snapshot);
        page.eval_js_for_devtools("t.remove(0, Infinity)");
        page.eval_js_for_devtools(
            "console.log(t.buffered.length,v.buffered.length,s.activeSourceBuffers.length)",
        );
        let log = page.js_console().join(" ");
        assert!(
            log.contains("NotSupportedError") && log.contains("4 3") && log.contains("0 0 1"),
            "{log}"
        );
        assert!(matches!(
            page.media_snapshot(id, &url, false),
            MediaInput::Pending
        ));
    }
}
