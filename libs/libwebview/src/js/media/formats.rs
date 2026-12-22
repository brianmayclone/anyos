// SPDX-License-Identifier: MIT
//! Clear track formats shared by HTML media and MediaSource. A container
//! alone is enough for canPlayType("...") to return "maybe", but streaming
//! needs an explicit codec before we can create the correct SourceBuffer.

pub(super) fn supported(mime: &str, streaming: bool, av1: Option<fn() -> bool>) -> bool {
    supports_height(mime, streaming, av1, 0.)
}

/// decodingInfo supplies a height outside the MIME string. Check both
/// independently, including portrait streams within the overall pixel budget.
pub(super) fn supports_height(mime: &str, streaming: bool, av1: Option<fn() -> bool>, frame_height: f64) -> bool {
    if mime.len() > 1024 {
        return false;
    }
    let lower = mime.to_ascii_lowercase();
    let mut parts = lower.split(';').map(str::trim);
    let media = parts.next().unwrap_or("");
    let video = match media {
        "video/webm" | "video/mp4" => true,
        "audio/webm" | "audio/mp4" if streaming => false,
        _ => return false,
    };

    let mut codecs = None;
    let (mut width, mut height) = (1, 1);
    let mut seen = 0;
    for param in parts {
        let Some((key, raw)) = param.split_once('=') else {
            return false;
        };
        let value = raw.trim();
        let value = if let Some(quoted) = value.strip_prefix('"') {
            let Some(inner) = quoted.strip_suffix('"') else {
                return false;
            };
            inner
        } else {
            value
        };
        let field = match key.trim() {
            "codecs" => {
                codecs = Some(value);
                1
            }
            "width" if video => {
                width = value.parse::<u32>().unwrap_or(0);
                2
            }
            "height" if video => {
                height = value.parse::<u32>().unwrap_or(0);
                4
            }
            "framerate" if video && value.parse::<f64>().is_ok_and(|v| v > 0. && v <= 240.) => 8,
            "channels" if !video && matches!(value.parse::<u8>(), Ok(1..=8)) => 16,
            "bitrate" if value.parse::<u32>().is_ok_and(|v| v > 0) => 32,
            // Unknown hints cannot opt in to encryption or hardware paths.
            _ => return false,
        };
        if seen & field != 0 {
            return false;
        }
        seen |= field;
    }
    // Keep requests within the decoder pixel budget and a 4K edge.
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 4096 * 2304 {
        return false;
    }
    let Some(codecs) = codecs else {
        return !streaming;
    };
    if !video {
        return matches!(
            (media, codecs),
            ("audio/webm", "opus") | ("audio/mp4", "mp4a.40.2")
        );
    }
    let mut has_video = false;
    for codec in codecs.split(',').map(str::trim) {
        let family = codec.split('.').next().unwrap_or("");
        match (media, family) {
            ("video/webm", _) if !has_video && webm_video(codec) => has_video = true,
            ("video/mp4", "av01") if !has_video && height <= 2304 && frame_height <= 2304.
                && av1_main(codec) && av1.is_some_and(|f| f()) => {
                has_video = true;
            }
            ("video/mp4", "avc1" | "avc3" | "hvc1" | "hev1") if !has_video => has_video = true,
            ("video/webm", _) if codec == "opus" => (),
            ("video/mp4", "mp4a") if codec.starts_with("mp4a.40.") => (),
            _ => return false,
        }
    }
    has_video
}

// VP codec binding, "Codecs Parameter String" (webmproject.org/vp9/mp4).
// Optional colour fields must be supplied as a complete group.
fn webm_video(codec: &str) -> bool {
    match codec {
        "vp8" | "vp8.0" | "vp9" | "vp9.0" => return true,
        _ => {}
    }
    let Some((family, desc)) = codec.split_once('.') else {
        return false;
    };
    if !matches!(family, "vp08" | "vp09") || !matches!(desc.len(), 8 | 23) {
        return false;
    }
    let mut fields = [0; 8];
    let mut count = 0;
    for part in desc.split('.') {
        if count >= fields.len() || part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        let bytes = part.as_bytes();
        fields[count] = 10 * (bytes[0] - b'0') + (bytes[1] - b'0');
        count += 1;
    }
    let [profile, level, depth, chroma, primaries, transfer, matrix, full] = fields;
    if !matches!(level, 10 | 11 | 20 | 21 | 30 | 31 | 40 | 41 | 50..=52 | 60..=62)
        || !matches!((profile, depth), (0..=1, 8) | (2..=3, 10 | 12))
        || (family == "vp08" && depth != 8)
    {
        return false;
    }
    count == 3
        || (count == 8
            && chroma <= 3
            && matches!(primaries, 1 | 2 | 4..=12 | 22)
            && matches!(transfer, 1 | 2 | 4..=18)
            && matches!(matrix, 0..=2 | 4..=14)
            && (matrix != 0 || chroma == 3)
            && full <= 1)
}

// AV1 in ISO BMFF. Only advertise the tested Main profile, 8-bit, 4:2:0
// short codec string. Keep level and tier within this decoder's 4K limit.
fn av1_main(codec: &str) -> bool {
    let Some(level) = codec.strip_prefix("av01.0.").and_then(|s| s.strip_suffix("m.08")) else {
        return false;
    };
    level.len() == 2 && level.bytes().all(|b| b.is_ascii_digit())
        && level.parse::<u8>().is_ok_and(|v| v <= 15)
}
