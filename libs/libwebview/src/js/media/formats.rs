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
    !matches!(classify(mime, streaming, av1, frame_height), Support::No)
}

enum Support {
    No,
    Maybe,
    Probably,
}

pub(super) fn can_play_type(mime: &str, av1: Option<fn() -> bool>) -> &'static str {
    match classify(mime, false, av1, 0.) {
        Support::No => "",
        Support::Maybe => "maybe",
        Support::Probably => "probably",
    }
}

fn classify(mime: &str, streaming: bool, av1: Option<fn() -> bool>, frame_height: f64) -> Support {
    if mime.len() > 1024 {
        return Support::No;
    }
    let lower = mime.to_ascii_lowercase();
    let mut parts = lower.split(';').map(str::trim);
    let media = parts.next().unwrap_or("");
    let video = match media {
        "video/webm" | "video/mp4" => true,
        "audio/webm" | "audio/mp4" if streaming => false,
        _ => return Support::No,
    };

    let mut codecs = None;
    let (mut width, mut height) = (1, 1);
    let mut seen = 0;
    for param in parts {
        let Some((key, raw)) = param.split_once('=') else {
            return Support::No;
        };
        let value = raw.trim();
        let value = if let Some(quoted) = value.strip_prefix('"') {
            let Some(inner) = quoted.strip_suffix('"') else {
                return Support::No;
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
            _ => return Support::No,
        };
        if seen & field != 0 {
            return Support::No;
        }
        seen |= field;
    }
    // Keep requests within the decoder pixel budget and a 4K edge.
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width * height > 4096 * 2304 {
        return Support::No;
    }
    let Some(codecs) = codecs else {
        return if streaming { Support::No } else { Support::Maybe };
    };
    if !video {
        return match (media, codecs) {
            ("audio/webm", "opus") | ("audio/mp4", "mp4a.40.2") => Support::Probably,
            _ => Support::No,
        };
    }
    let mut has_video = false;
    let mut confidence = Support::Probably;
    for codec in codecs.split(',').map(str::trim) {
        let family = codec.split('.').next().unwrap_or("");
        match (media, family) {
            ("video/webm", _) if !has_video && webm_video(codec) => has_video = true,
            ("video/mp4", "av01") if !has_video && height <= 2304 && frame_height <= 2304.
                && av1_main(codec) && av1.is_some_and(|f| f()) => {
                has_video = true;
            }
            ("video/mp4", "avc1" | "avc3") if !has_video => {
                if codec == family && !streaming {
                    confidence = Support::Maybe;
                } else if !avc_profile(codec) {
                    return Support::No;
                }
                has_video = true;
            }
            // The direct FFmpeg provider has HEVC. The MSE metadata
            // reader does not parse hvcC, so do not advertise it for MSE.
            ("video/mp4", "hvc1" | "hev1") if !streaming && !has_video && hevc_profile(codec) => {
                confidence = Support::Maybe;
                has_video = true;
            }
            ("video/webm", _) if codec == "opus" => (),
            ("video/mp4", "mp4a") if codec == "mp4a.40.2" => (),
            ("video/mp4", "mp4a") if !streaming && matches!(codec, "mp4a.40.5" | "mp4a.40.29") => {
                confidence = Support::Maybe;
            }
            _ => return Support::No,
        }
    }
    if has_video { confidence } else { Support::No }
}

// AVC codec strings carry profile_idc, constraint flags and level_idc
// in precisely three hexadecimal bytes (RFC 6381).
fn avc_profile(codec: &str) -> bool {
    let Some((_, fields)) = codec.split_once('.') else { return false };
    if fields.len() != 6 || !fields.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Ok(bytes) = u32::from_str_radix(fields, 16) else { return false };
    matches!(bytes >> 16, 66 | 77 | 88 | 100 | 110 | 122 | 244)
        && bytes & 0x300 == 0
        && matches!(bytes & 255, 9..=13 | 20..=22 | 30..=32 | 40..=42 | 50..=52 | 60..=62)
}

// Only identify explicit Main/Main 10 HEVC descriptions for native files.
fn hevc_profile(codec: &str) -> bool {
    let mut parts = codec.split('.').skip(1);
    let (Some("1" | "2"), Some(flags), Some(tier)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if flags.is_empty() || flags.len() > 8 || !flags.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Some(level) = tier.strip_prefix(['l', 'h']) else { return false };
    if !matches!(level, "30" | "60" | "63" | "90" | "93" | "120" | "123" | "150" |
                 "153" | "156" | "180" | "183" | "186") {
        return false;
    }
    parts.enumerate().all(|(i, part)| {
        i < 6 && (1..=2).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_hexdigit())
    })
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
            && (family != "vp09" || (profile % 2 == 0) == (chroma <= 1))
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
