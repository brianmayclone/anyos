# SPDX-License-Identifier: MIT
"""Generate short MP4s and return guest files and ffprobe reference geometry."""
import json
import re
import struct
import subprocess


def header_reader(clip):
    """Read the encoded PPS and SPS values independently of the guest parser."""
    trace = subprocess.run([
        "ffmpeg", "-nostdin", "-nostats", "-v", "info", "-i", clip,
        "-map", "0:v:0", "-frames:v", "1", "-c:v", "copy",
        "-bsf:v", "trace_headers", "-f", "null", "-",
    ], check=True, stderr=subprocess.PIPE, text=True).stderr

    def value(field):
        # Match the entire field name so the two signed chroma offsets stay distinct.
        matches = set(re.findall(rf"\b{re.escape(field)}\s+[01]+\s*=\s*(-?\d+)\s*$", trace, re.MULTILINE))
        if len(matches) != 1:
            raise ValueError(f"Expected a single {field} value in {clip.name}, got {matches}")
        return int(matches.pop())

    return value


def reference_hevc_headers(clip):
    value = header_reader(clip)
    return tuple(map(value, (
        "general_profile_idc", "bit_depth_luma_minus8",
        "sps_max_dec_pic_buffering_minus1[0]", "sps_max_num_reorder_pics[0]",
        "log2_max_pic_order_cnt_lsb_minus4", "log2_min_luma_coding_block_size_minus3",
        "log2_diff_max_min_luma_coding_block_size", "vui_num_units_in_tick",
        "vui_time_scale", "init_qp_minus26", "weighted_pred_flag",
    )))


def reference_avc_headers(clip):
    value = header_reader(clip)
    pps = tuple(map(value, ("entropy_coding_mode_flag", "transform_8x8_mode_flag",
                            "pic_init_qp_minus26", "chroma_qp_index_offset",
                            "second_chroma_qp_index_offset")))
    # StdVideoH264LevelIdc stores the ordinal, while the bitstream carries level_idc.
    levels = (10, 11, 12, 13, 20, 21, 22, 30, 31, 32, 40, 41, 42, 50, 51, 52, 60, 61, 62)
    sps = (levels.index(value("level_idc")), value("max_num_ref_frames"),
           value("log2_max_frame_num_minus4"), value("pic_order_cnt_type"),
           value("frame_crop_right_offset"), value("frame_crop_bottom_offset"),
           value("num_units_in_tick"), value("time_scale"),
           value("max_num_reorder_frames"), value("max_dec_frame_buffering"))
    return pps, sps


def reference_slices(sample, avc):
    # The generated avc1 and hvc1 files use four-byte lengths. Keep every
    # original byte. In particular do not filter parameter sets out of a sample.
    idr = {5} if avc else {19, 20}
    expected = bytearray()
    kinds = []
    pos = 0
    while pos < len(sample):
        size = int.from_bytes(sample[pos:pos + 4], "big")
        pos += 4
        if not size or pos + size > len(sample):
            raise ValueError("Invalid generated MP4 NAL length")
        kinds.append(sample[pos] & 31 if avc else (sample[pos] >> 1) & 63)
        if kinds[-1] in idr:
            expected.extend(b"\x00\x00\x00\x01")
            expected.extend(sample[pos:pos + size])
        pos += size
    params = {7, 8, 13, 15} if avc else {32, 33, 34}
    if params.intersection(kinds) or not idr.intersection(kinds):
        raise ValueError(f"Expected IDR without inline parameter sets, got {kinds}")
    return expected


def reference_frame(clip, stream):
    """Two FFmpeg outputs from the first displayed picture, both CPU fixtures."""
    def first_frame(fmt):
        return subprocess.check_output([
            "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
            "-threads", "1", "-i", clip, "-map", "0:v:0", "-frames:v", "1",
            "-pix_fmt", fmt, "-threads", "1", "-f", "rawvideo", "pipe:1",
        ])

    pixels = stream["pix_fmt"]
    size = 2 if pixels == "yuv420p10le" else 1
    planar = first_frame(pixels)
    interleaved = first_frame("p010le" if size == 2 else "nv12")
    width, height = stream["width"], stream["height"]
    row = width * size
    length = row * (height + height // 2)
    if len(planar) != length or len(interleaved) != length:
        raise ValueError(f"Unexpected raw picture size for {clip.name}")

    # Pad the visible rows to the coded extent. Chroma begins immediately
    # after all 96 luma rows, including the two rows outside the crop.
    pitch = 128 * size
    planes = bytearray([0xa5]) * (pitch * (96 + 48))
    for src, dst, rows in ((0, 0, height), (row * height, pitch * 96, height // 2)):
        for y in range(rows):
            at = dst + y * pitch
            start = src + y * row
            planes[at:at + row] = interleaved[start:start + row]
    return planar, planes


def read_sample(clip, profile, pixels, frame_size, tag, avc):
    data = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_data",
        "-show_entries", "stream=profile,codec_tag_string,width,height,pix_fmt,"
        "extradata,extradata_size:packet=pos,size,flags",
        "-of", "json", clip,
    ]))
    stream = data["streams"][0]
    packet = data["packets"][0]
    if (stream["profile"] != profile or stream["codec_tag_string"] != tag
            or "K" not in packet["flags"]):
        raise ValueError(f"Unexpected MP4 profile, tag or first packet in {clip.name}")
    visible = f"{stream['width']}x{stream['height']}"
    if visible != frame_size or stream["pix_fmt"] != pixels:
        raise ValueError(f"Unexpected image in {clip.name}: {visible} {stream['pix_fmt']}")
    depth = {"yuv420p": 8, "yuv420p10le": 10}[stream["pix_fmt"]]
    # ffprobe prints a hex offset, 16 bytes grouped in pairs, then ASCII.
    cfg = bytes.fromhex("".join(line[10:49] for line in stream["extradata"].splitlines() if line))
    if (len(cfg) != stream["extradata_size"] or cfg[0] != 1
            or (cfg[4 if avc else 21] & 3) != 3):
        raise ValueError(f"Unexpected configuration record in {clip.name}")
    packet_size = int(packet["size"])
    with clip.open("rb") as source:
        source.seek(int(packet["pos"]))
        sample = source.read(packet_size)
    if len(sample) != packet_size:
        raise ValueError(f"Truncated first sample in {clip.name}")
    expected = reference_slices(sample, avc)
    return stream, (visible, depth), cfg, sample, expected


def wpp_samples(work):
    """Single-slice HEVC IDRs with four CTU rows. Only the guest parser consumes them."""
    files = []
    for name, profile, pixels in (("wpp8", "Main", "yuv420p"),
                                  ("wpp10", "Main 10", "yuv420p10le")):
        clip = work / f"{name}.mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
            "-f", "lavfi", "-i", "testsrc2=size=320x256:rate=5", "-frames:v", "3",
            "-c:v", "libx265", "-threads", "1", "-pix_fmt", pixels,
            "-profile:v", profile.lower().replace(" ", ""), "-tag:v", "hvc1",
            "-x265-params", "repeat-headers=0:ctu=64:pools=2:wpp=1:slices=1:frame-threads=1:log-level=error",
            clip,
        ], check=True)
        _, _, cfg, sample, idr = read_sample(clip, profile, pixels, "320x256", "hvc1", False)
        value = header_reader(clip)
        if (idr.count(b"\x00\x00\x00\x01") != 1
                or value("entropy_coding_sync_enabled_flag") != 1
                or value("num_entry_point_offsets") != 3):
            raise ValueError(f"Expected one WPP IDR slice with three entry points in {clip.name}")
        offsets = [value(f"entry_point_offset_minus1[{i}]") + 1 for i in range(3)]
        if sum(offsets) >= len(idr):
            raise ValueError(f"Invalid WPP entry point offsets in {clip.name}")
        print(f"{name} FFmpeg WPP substream sizes {offsets}", flush=True)
        for suffix, payload in (("cfg", cfg), ("nal", sample)):
            path = work / f"{name}.{suffix}"
            path.write_bytes(payload)
            files.append((path, "/System/bin/" + path.name))
    return files


def samples(work):
    files = []
    geometry = {}
    # Force cropping on both axes for the AVC and HEVC encoders.
    frame_size = "126x94"
    for name, profile, pixels in (("avc", "High", "yuv420p"),
                                  ("hevc", "Main", "yuv420p"),
                                  ("main10", "Main 10", "yuv420p10le")):
        avc = name == "avc"
        encoder = "x264" if avc else "x265"
        tag = "avc1" if avc else "hvc1"
        params = "repeat-headers=0"
        if not avc:
            params += ":pools=none:frame-threads=1:wpp=0:log-level=error"
        clip = work / f"{name}.mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
            "-f", "lavfi", "-i", f"testsrc2=size={frame_size}:rate=5", "-frames:v", "3",
            "-c:v", "lib" + encoder, "-threads", "1", "-pix_fmt", pixels,
            "-profile:v", profile.lower().replace(" ", ""), "-tag:v", tag,
            f"-{encoder}-params", params, clip,
        ], check=True)
        stream, geometry[name], cfg, sample, expected = read_sample(clip, profile, pixels, frame_size, tag, avc)
        planar, planes = reference_frame(clip, stream)
        for suffix, payload in (("cfg", cfg), ("nal", sample), ("idr", expected),
                                ("yuv", planar), ("planes", planes)):
            path = work / f"{name}.{suffix}"
            path.write_bytes(payload)
            files.append((path, "/System/bin/" + path.name))
    return files, geometry


def first_hevc_vcl(sample):
    """Check all four-byte lengths and reject in-band parameter sets."""
    first = None
    pos = 0
    while pos < len(sample):
        size = int.from_bytes(sample[pos:pos + 4], "big")
        pos += 4
        if size < 2 or pos + size > len(sample):
            raise ValueError("Invalid HEVC NAL size in open GOP")
        kind = (sample[pos] >> 1) & 63
        if kind in (32, 33, 34):
            raise ValueError("Unexpected inline HEVC parameter set in open GOP")
        if first is None and kind < 32:
            first = kind
        pos += size
    if first is None:
        raise ValueError("Missing HEVC picture in open GOP")
    return first


def reference_pocs(clip, order):
    """Read one explicit short-term reference set per single-slice picture."""
    trace = subprocess.run([
        "ffmpeg", "-nostdin", "-nostats", "-v", "info", "-i", clip,
        "-map", "0:v:0", "-frames:v", str(len(order)), "-c:v", "copy",
        "-bsf:v", "trace_headers", "-f", "null", "-",
    ], check=True, stderr=subprocess.PIPE, text=True).stderr
    slices = trace.split("] Slice Segment Header")[1:]
    if len(slices) != len(order):
        raise ValueError(f"Expected one slice per packet in {clip.name}")
    result = bytearray()
    rps = bytearray()
    seen = set()
    for index, header in enumerate(slices):
        entries = re.findall(
            r"\b([a-z0-9_]+(?:\[\d+\])?)\s+([01]+)\s*=\s*(\d+)\s*$", header, re.MULTILINE)
        fields = {key: int(value) for key, _, value in entries}
        lengths = {key: len(bits) for key, bits, _ in entries}
        refs = []
        kind = fields["nal_unit_type"]
        set_bits = 0
        if kind in (19, 20):
            poc = 0
        else:
            poc = fields["slice_pic_order_cnt_lsb"]
            if fields["short_term_ref_pic_set_sps_flag"]:
                raise ValueError(f"Expected slice-local references in {clip.name}")
            # Count the actual syntax bits reported by FFmpeg, excluding the
            # preceding SPS selector and including unused pictures.
            set_bits = lengths["num_negative_pics"] + lengths["num_positive_pics"]
            # Each group starts at the current POC. Even unused entries
            # contribute to the cumulative offset of subsequent pictures.
            for group, sign, count in (("s0", -1, fields["num_negative_pics"]),
                                       ("s1", 1, fields["num_positive_pics"])):
                ref = poc
                for i in range(count):
                    delta = f"delta_poc_{group}_minus1[{i}]"
                    used = f"used_by_curr_pic_{group}_flag[{i}]"
                    set_bits += lengths[delta] + lengths[used]
                    ref += sign * (fields[delta] + 1)
                    if fields[used]:
                        refs.append(ref)
        # These fixtures have consecutive POCs from zero without wrap.
        if poc != order.index(index) or not seen.issuperset(refs):
            raise ValueError(f"Unexpected POC or references in {clip.name} packet {index}")
        seen.add(poc)
        result.extend(struct.pack(f"<iB{len(refs)}i", poc, len(refs), *refs))
        rps.extend(struct.pack(f"<HBBi{len(refs)}i", set_bits, kind, len(refs), poc, *refs))
    return result, rps


def raw_frames(clip, fmt, count, frame_bytes):
    """Decode all frames in presentation order, without frame duplication."""
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
        "-threads", "1", "-i", clip, "-map", "0:v:0", "-fps_mode", "passthrough",
        "-pix_fmt", fmt, "-threads", "1", "-f", "rawvideo", "pipe:1",
    ])
    if len(raw) != count * frame_bytes:
        raise ValueError(f"Unexpected {fmt} frame count or size in {clip.name}")
    return [raw[i:i + frame_bytes] for i in range(0, len(raw), frame_bytes)]


def open_gop(work, *, cases=(("og8", "Main", "yuv420p", 128, 96),
                             ("og10", "Main 10", "yuv420p10le", 128, 96)),
             planar_only=False):
    """IDR through the packet preceding the second CRA, in decode order."""
    files = []
    for name, profile, pixels, width, height in cases:
        dimensions = f"{width}x{height}"
        clip = work / f"{name}.mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
            "-f", "lavfi", "-i", f"testsrc2=size={dimensions}:rate=8", "-frames:v", "21",
            "-c:v", "libx265", "-threads", "1", "-pix_fmt", pixels,
            "-profile:v", profile.lower().replace(" ", ""), "-tag:v", "hvc1",
            "-x265-params", "repeat-headers=0:pools=none:wpp=0:frame-threads=1:log-level=error:"
            "open-gop=1:keyint=8:min-keyint=8:scenecut=0:bframes=3:b-adapt=0", clip,
        ], check=True)
        _, _, cfg, _, _ = read_sample(clip, profile, pixels, dimensions, "hvc1", False)
        packets = json.loads(subprocess.check_output([
            "ffprobe", "-v", "error", "-select_streams", "v:0",
            "-show_entries", "packet=pos,size,pts,dts", "-of", "json", clip,
        ]))["packets"]
        gop = bytearray()
        cra_pts = cra_index = last_dts = None
        suppressed = 0
        with clip.open("rb") as source:
            for index, packet in enumerate(packets):
                dts, pts = int(packet["dts"]), int(packet["pts"])
                if last_dts is not None and dts <= last_dts:
                    raise ValueError(f"Unexpected decode order in {clip.name}")
                last_dts = dts
                size = int(packet["size"])
                source.seek(int(packet["pos"]))
                sample = source.read(size)
                if len(sample) != size:
                    raise ValueError(f"Truncated sample in {clip.name}")
                kind = first_hevc_vcl(sample)
                if index == 0 and kind not in (19, 20):
                    raise ValueError(f"Expected initial IDR in {clip.name}")
                if kind == 21:
                    if cra_pts is not None:
                        break
                    cra_pts, cra_index = pts, index
                # Use timestamps as an independent oracle for random access.
                skip = cra_pts is not None and pts < cra_pts
                if skip != (kind in (8, 9)):
                    raise ValueError(f"RASL and presentation order disagree in {clip.name}")
                suppressed += skip
                gop.extend((kind, int(skip)))
                gop.extend(size.to_bytes(4, "little"))
                gop.extend(sample)
            else:
                raise ValueError(f"Missing second CRA in {clip.name}")
        if not suppressed:
            raise ValueError(f"Missing RASL after CRA in {clip.name}")
        # Match decoded frames to packets by file position, independently
        # of the PTS-based suppression check. Ignore the second CRA onward.
        frames = json.loads(subprocess.check_output([
            "ffprobe", "-v", "error", "-threads", "1", "-select_streams", "v:0",
            "-show_frames", "-show_entries", "frame=pkt_pos", "-of", "json", clip,
        ]))["frames"]
        positions = {int(p["pos"]): i for i, p in enumerate(packets[:index])}
        selected = [(display, positions[pos]) for display, frame in enumerate(frames)
                    if (pos := int(frame["pkt_pos"])) in positions]
        order = bytes(decode for _, decode in selected)
        if (index != 13 or sorted(order) != list(range(index))
                or order == bytes(range(index))):
            raise ValueError(f"Expected 13 reordered frames in {clip.name}, got {list(order)}")
        seek = index - order.index(cra_index)
        if seek != index - cra_index - suppressed or seek != 5 or index - suppressed != 10:
            raise ValueError(f"Unexpected CRA presentation order in {clip.name}")
        print(f"{name} open GOP packets={index} suppressed={suppressed} seek={seek}", flush=True)
        refs, rps = reference_pocs(clip, order)
        # Decode the entire clip in presentation order. The packet preceding
        # a CRA need not correspond to the last displayed frame before it.
        frame_bytes = width * height * 3 // 2 * (2 if pixels == "yuv420p10le" else 1)
        if len(frames) != 21:
            raise ValueError(f"Unexpected frame count in {clip.name}")
        visible = raw_frames(clip, pixels, len(frames), frame_bytes)
        planar = b"".join(visible[display] for display, _ in selected)
        if len(planar) != 13 * frame_bytes:
            raise ValueError(f"Unexpected comparison fixture length in {clip.name}")
        outputs = [("cfg", cfg), ("gop", gop), ("order", order), ("planar", planar), ("rps", rps)]
        if not planar_only:
            converted = raw_frames(clip, "p010le" if pixels == "yuv420p10le" else "nv12",
                                   len(frames), frame_bytes)
            planes = b"".join(converted[display] for display, _ in sorted(selected, key=lambda p: p[1]))
            if len(planes) != len(planar):
                raise ValueError(f"Unexpected two-plane fixture length in {clip.name}")
            outputs.extend((("refs", refs), ("planes", planes)))
        for suffix, payload in outputs:
            path = work / f"{name}.{suffix}"
            path.write_bytes(payload)
            files.append((path, "/System/bin/" + path.name))
    return files


def avc_chain(work):
    """Guest-only AVC model fixture with one four-bit frame_num wrap."""
    clip = work / "avcp.mp4"
    subprocess.run([
        "ffmpeg", "-nostdin", "-v", "error", "-filter_threads", "1",
        "-f", "lavfi", "-i", "testsrc2=size=128x96:rate=8", "-frames:v", "19",
        "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p",
        "-profile:v", "high", "-tag:v", "avc1", "-x264-params",
        "repeat-headers=0:bframes=0:ref=1:weightp=0:scenecut=0:keyint=60", clip,
    ], check=True)
    _, _, cfg, _, _ = read_sample(clip, "High", "yuv420p", "128x96", "avc1", True)
    trace = subprocess.run([
        "ffmpeg", "-nostdin", "-nostats", "-v", "info", "-i", clip,
        "-map", "0:v:0", "-c:v", "copy", "-bsf:v", "trace_headers", "-f", "null", "-",
    ], check=True, stderr=subprocess.PIPE, text=True).stderr
    for field, expected in (
        ("log2_max_frame_num_minus4", [0]), ("pic_order_cnt_type", [2]),
        ("max_num_ref_frames", [1]), ("weighted_pred_flag", [0]),
        ("frame_num", [i % 16 for i in range(19)]),
        ("slice_type", [2] + [0] * 18),
    ):
        values = [int(n) for n in re.findall(rf"\b{field}\s+[01]+\s*=\s*(\d+)\s*$", trace, re.MULTILINE)]
        if field == "slice_type":
            values = [n % 5 for n in values]
        if values != expected:
            raise ValueError(f"Unexpected AVC {field} in {clip.name}: {values}")

    probe = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-threads", "1", "-select_streams", "v:0",
        "-show_entries", "packet=pos,size,pts:frame=pkt_pos,pict_type", "-of", "json", clip,
    ]))["packets_and_frames"]
    packets = [p for p in probe if p["type"] == "packet"]
    frames = [p for p in probe if p["type"] == "frame"]
    pts = [int(p["pts"]) for p in packets]
    if (len(packets) != 19 or pts != sorted(set(pts))
            or [f["pict_type"] for f in frames] != ["I"] + ["P"] * 18
            or [f["pkt_pos"] for f in frames] != [p["pos"] for p in packets]):
        raise ValueError("AVC display order differs from expected reference chain")

    gop = bytearray()
    with clip.open("rb") as source:
        for i, packet in enumerate(packets):
            size = int(packet["size"])
            source.seek(int(packet["pos"]))
            sample = source.read(size)
            if len(sample) != size:
                raise ValueError("Truncated AVC sample")
            # Verify each encoded VCL unit is a reference. Keep SEI in the MP4 sample.
            headers = []
            offset = 0
            while offset < size:
                length = int.from_bytes(sample[offset:offset + 4], "big")
                offset += 4
                if not length or offset + length > size:
                    raise ValueError("Invalid AVC NAL length")
                if sample[offset] & 31 != 6:
                    headers.append(sample[offset])
                offset += length
            if (len(headers) != 1 or headers[0] & 0x9f != (5 if i == 0 else 1)
                    or not headers[0] & 0x60):
                raise ValueError(f"Unexpected AVC reference headers at frame {i}: {headers}")
            gop.extend(struct.pack("<I", size))
            gop.extend(sample)
    files = []
    # No B pictures. The packet positions above confirm that display and
    # decode order coincide for both reference files.
    frame_bytes = 128 * 96 * 3 // 2
    planar = b"".join(raw_frames(clip, "yuv420p", 19, frame_bytes))
    planes = b"".join(raw_frames(clip, "nv12", 19, frame_bytes))
    for suffix, payload in (("cfg", cfg), ("gop", gop), ("planar", planar), ("planes", planes)):
        path = clip.with_suffix("." + suffix)
        path.write_bytes(payload)
        files.append((path, "/System/bin/" + path.name))
    return files
