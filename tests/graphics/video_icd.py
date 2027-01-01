# SPDX-License-Identifier: MIT
"""Build a diagnostic Windows graphics service for the standard VGA test."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import build_windows_graphics_service as service
from run import check
from video_samples import header_reader, reference_avc_headers


def dxva_reference(annex_b):
    """Derive short-slice records from the host's four-byte Annex B reference."""
    prefix = b"\x00\x00\x00\x01"
    if not annex_b.startswith(prefix):
        raise ValueError("Missing Annex B start code")
    slices = annex_b[len(prefix):].split(prefix)
    data = bytearray()
    controls = bytearray()
    for i, nal in enumerate(slices):
        if not nal:
            raise ValueError("Empty Annex B slice")
        start = len(data)
        data.extend(b"\x00\x00\x01")
        data.extend(nal)
        if i == len(slices) - 1:
            # Even a packet ending on the boundary gets a full padding block.
            data.extend(bytes(128 - len(data) % 128))
        controls.extend(struct.pack("<IIH", start, len(data) - start, 0))
    return data, controls


def avc_picture_reference(clip, poc_type=0):
    """Pack DXVA_PicParams_H264 from the generated progressive IDR's trace."""
    field = header_reader(clip)
    if (field("frame_mbs_only_flag") != 1 or field("slice_type") % 5 != 2
            or field("pic_order_cnt_type") != poc_type or poc_type not in (0, 2)
            or (poc_type == 0 and field("pic_order_cnt_lsb") != 0)
            or field("bottom_field_pic_order_in_frame_present_flag")
            or field("num_slice_groups_minus1") or field("seq_scaling_matrix_present_flag")
            or field("pic_scaling_matrix_present_flag")):
        raise ValueError("Expected progressive AVC IDR with zero POC and flat scaling lists")

    # Single reference IDR, consecutive macroblocks, intra picture. The
    # progressive 4:2:0 fixture omits field, MBAFF and separate-plane fields.
    flags = ((field("chroma_format_idc") << 4) | (1 << 6)
             | (field("constrained_intra_pred_flag") << 7)
             | (field("weighted_pred_flag") << 8) | (field("weighted_bipred_idc") << 9)
             | (1 << 11) | (field("frame_mbs_only_flag") << 12)
             | (field("transform_8x8_mode_flag") << 13)
             | ((field("level_idc") >= 31) << 14) | (1 << 15))
    # Surface 0, Reserved16Bits 3, feedback number 1. No previous references.
    data = struct.pack("<HHBBHBBHI", field("pic_width_in_mbs_minus1"),
                       field("pic_height_in_map_units_minus1"), 0, field("max_num_ref_frames"),
                       flags, field("bit_depth_luma_minus8"), field("bit_depth_chroma_minus8"), 3, 1)
    data += bytes([0xff]) * 16 + bytes(8 + 16 * 8)  # RefFrameList and field order counts
    data += struct.pack("<bbbBbBBx", field("pic_init_qs_minus26"), field("chroma_qp_index_offset"),
                        field("second_chroma_qp_index_offset"), 1, field("pic_init_qp_minus26"),
                        field("num_ref_idx_l0_default_active_minus1"),
                        field("num_ref_idx_l1_default_active_minus1"))
    data += bytes(32 + 4 + 2)  # FrameNumList, UsedForReferenceFlags, NonExistingFrameFlags
    # Neither type signals delta_pic_order_always_zero_flag. Type 2 also
    # omits log2_max_pic_order_cnt_lsb_minus4 and derives POC from frame_num.
    poc_bits = field("log2_max_pic_order_cnt_lsb_minus4") if poc_type == 0 else 0
    data += struct.pack("<H11B", field("frame_num"), field("log2_max_frame_num_minus4"),
                        poc_type, poc_bits,
                        0, field("direct_8x8_inference_flag"), field("entropy_coding_mode_flag"),
                        field("bottom_field_pic_order_in_frame_present_flag"),
                        field("num_slice_groups_minus1"), 0,
                        field("deblocking_filter_control_present_flag"),
                        field("redundant_pic_cnt_present_flag"))
    data += bytes(1 + 2 + 810)  # reserved byte, slice group change rate and map
    if len(data) != 1040:
        raise ValueError("Unexpected DXVA_PicParams_H264 size")
    return data


def avc_chain_reference(clip):
    """Build per-picture DXVA bytes from the trace and length-prefixed samples."""
    # avc_chain() checked the trace of all 19 slices against i % 16, one
    # active reference and I followed by P. SPS and PPS stay unchanged.
    template = avc_picture_reference(clip, poc_type=2)
    if template[5] != 1 or template[216] != 0:
        raise ValueError("Expected one AVC reference and four-bit frame numbers")
    gop = clip.with_suffix(".gop").read_bytes()
    result = bytearray()
    original = gop
    for job in range(38):
        i = job % 19
        if job == 19:
            if gop:
                raise ValueError("Unexpected trailing AVC chain samples")
            gop = original
        if len(gop) < 4:
            raise ValueError("Missing AVC chain sample")
        size = int.from_bytes(gop[:4], "little")
        if not size or size > len(gop) - 4:
            raise ValueError("Truncated AVC chain sample")
        sample, gop = gop[4:4 + size], gop[4 + size:]
        annex_b = bytearray()
        while sample:
            n = int.from_bytes(sample[:4], "big")
            if not n or n > len(sample) - 4:
                raise ValueError("Truncated AVC NAL")
            nal, sample = sample[4:4 + n], sample[4 + n:]
            if nal[0] & 31 == 6:  # skip SEI
                continue
            if nal[0] & 0x9f != (5 if i == 0 else 1) or not nal[0] & 0x60:
                raise ValueError("Expected a reference IDR or P slice")
            annex_b.extend(b"\x00\x00\x00\x01")
            annex_b.extend(nal)
        data, controls = dxva_reference(annex_b)

        picture = bytearray(template)
        picture[4] = job % 2  # CurrPic alternates between two surfaces.
        struct.pack_into("<I", picture, 12, job + 1)
        struct.pack_into("<ii", picture, 32, 2 * i, 2 * i)
        struct.pack_into("<H", picture, 214, i % 16)
        if i:
            prev = i - 1
            picture[7] &= 0x7f  # clear IntraPicFlag
            picture[16] = (job - 1) % 2
            struct.pack_into("<ii", picture, 40, 2 * prev, 2 * prev)
            struct.pack_into("<H", picture, 176, prev % 16)
            struct.pack_into("<I", picture, 208, 3)  # both reference fields
        result.extend(picture)
        result.extend(struct.pack("<II", len(controls), len(data)))
        result.extend(controls)
        result.extend(data)
    if gop:
        raise ValueError("Unexpected trailing AVC chain samples")
    return result


def hevc_picture_reference(clip):
    """Pack DXVA_PicParams_HEVC for the x265 single-layer IDR fixtures."""
    field = header_reader(clip)
    if (field("chroma_format_idc") != 1 or field("slice_type") != 2
            or field("sps_max_sub_layers_minus1") or field("pcm_enabled_flag")
            or field("long_term_ref_pics_present_flag") or field("tiles_enabled_flag")
            or field("deblocking_filter_control_present_flag")):
        raise ValueError(f"Unexpected HEVC IDR settings in {clip.name}")
    block = 8 << field("log2_min_luma_coding_block_size_minus3")
    width, height = field("pic_width_in_luma_samples"), field("pic_height_in_luma_samples")
    if width % block or height % block:
        raise ValueError("Invalid HEVC minimum block dimensions")

    # Separate colour planes are absent for 4:2:0. Leave NoPicReorderingFlag
    # and NoBiPredFlag clear even though this particular picture is intra.
    fmt = (field("chroma_format_idc") | (field("bit_depth_luma_minus8") << 3)
           | (field("bit_depth_chroma_minus8") << 6)
           | (field("log2_max_pic_order_cnt_lsb_minus4") << 9))
    data = struct.pack("<HHHB", width // block, height // block, fmt, 0)
    data += struct.pack("<11Bb5x", field("sps_max_dec_pic_buffering_minus1[0]"),
                        field("log2_min_luma_coding_block_size_minus3"),
                        field("log2_diff_max_min_luma_coding_block_size"),
                        field("log2_min_luma_transform_block_size_minus2"),
                        field("log2_diff_max_min_luma_transform_block_size"),
                        field("max_transform_hierarchy_depth_inter"),
                        field("max_transform_hierarchy_depth_intra"),
                        field("num_short_term_ref_pic_sets"), 0,  # no long-term references
                        field("num_ref_idx_l0_default_active_minus1"),
                        field("num_ref_idx_l1_default_active_minus1"), field("init_qp_minus26"))

    # No PCM syntax, tile grid or PPS deblocking overrides in these clips.
    tools = (field("scaling_list_enabled_flag") | (field("amp_enabled_flag") << 1)
             | (field("sample_adaptive_offset_enabled_flag") << 2)
             | (field("sps_temporal_mvp_enabled_flag") << 18)
             | (field("strong_intra_smoothing_enabled_flag") << 19)
             | (field("dependent_slice_segments_enabled_flag") << 20)
             | (field("output_flag_present_flag") << 21)
             | (field("num_extra_slice_header_bits") << 22)
             | (field("sign_data_hiding_enabled_flag") << 25)
             | (field("cabac_init_present_flag") << 26))
    flags = (field("constrained_intra_pred_flag") | (field("transform_skip_enabled_flag") << 1)
             | (field("cu_qp_delta_enabled_flag") << 2)
             | (field("pps_slice_chroma_qp_offsets_present_flag") << 3)
             | (field("weighted_pred_flag") << 4) | (field("weighted_bipred_flag") << 5)
             | (field("transquant_bypass_enabled_flag") << 6)
             | (field("entropy_coding_sync_enabled_flag") << 8)
             | (field("pps_loop_filter_across_slices_enabled_flag") << 11)
             | (field("lists_modification_present_flag") << 14)
             | (field("slice_segment_header_extension_present_flag") << 15)
             | (7 << 16))  # IRAP, IDR and intra
    data += struct.pack("<IIbb82x", tools, flags, field("pps_cb_qp_offset"), field("pps_cr_qp_offset"))
    depth = field("diff_cu_qp_delta_depth") if field("cu_qp_delta_enabled_flag") else 0
    data += struct.pack("<B2xB4x", depth, field("log2_parallel_merge_level_minus2"))
    # Missing reference pictures and all three unused reference sets use 0xff.
    data += bytes([0xff]) * 15 + bytes(1 + 15 * 4) + bytes([0xff]) * 24
    data += struct.pack("<4xI", 1)  # status report feedback number
    if len(data) != 232:
        raise ValueError("Unexpected DXVA_PicParams_HEVC size")
    return data


def build(work, fixtures):
    from video_hevc_large import generate
    work.mkdir()
    generate(fixtures, picture_reference=hevc_picture_reference)
    (fixtures / "avcp.dxchain").write_bytes(avc_chain_reference(fixtures / "avcp.mp4"))
    for name in ("hevc", "main10"):
        (fixtures / f"{name}.picture").write_bytes(hevc_picture_reference(fixtures / f"{name}.mp4"))
    _, sps = reference_avc_headers(fixtures / "avc.mp4")
    (fixtures / "avc.level").write_bytes(bytes([sps[0]]))
    (fixtures / "avc.picture").write_bytes(avc_picture_reference(fixtures / "avc.mp4"))
    for name in ("avc", "hevc", "main10"):
        # Strip the coded right/bottom padding from the FFmpeg reference.
        step = 2 if name == "main10" else 1
        planes = (fixtures / f"{name}.planes").read_bytes()
        if len(planes) != 128 * 144 * step:
            raise ValueError("Unexpected coded frame size")
        tight = b"".join(planes[y*128*step:(y*128+126)*step]
                         for y in (*range(94), *range(96, 96+47)))
        (fixtures / f"{name}.tight").write_bytes(tight)
    for name in ("avc", "hevc", "main10", "still8", "still10"):
        data, controls = dxva_reference((fixtures / f"{name}.idr").read_bytes())
        (fixtures / f"{name}.dxva").write_bytes(data)
        (fixtures / f"{name}.short").write_bytes(controls)
    (work / "Cargo.toml").write_text(f'''[workspace]
[package]
name="videoicd"
edition="2021"
version="0.1.0"
[lib]
crate-type=["staticlib"]
path="{HERE / 'video_icd/main.rs'}"
[dependencies]
ash={{version="=0.38.0",default-features=false}}
libvideo_gpu={{path="{ROOT / 'libs/libvideo_gpu'}"}}
[profile.release]
panic="abort"
opt-level="s"
''')
    target = "x86_64-pc-windows-msvc"
    env = dict(os.environ, VIDEO_FIXTURES=str(fixtures),
               RUSTFLAGS=f"--remap-path-prefix={ROOT}=/src --remap-path-prefix={Path.home()}=/home/build --remap-path-prefix={work}=/fixtures")
    subprocess.run(["cargo", "build", "--release", "--offline", "--target", target,
                    "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
                    "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem"],
                   check=True, cwd=ROOT, env=env)
    # Add the COM model to a private copy, leaving Cargo's cached archive untouched.
    archive = work / "diagnostic.lib"
    shutil.copyfile(work / "target" / target / "release/videoicd.lib", archive)
    obj = work / "submit.obj"
    subprocess.run([*service.compiler(), "-std=c11", "-Os", "-Wall", "-Wextra", "-Werror",
                    "-Wno-unused-function", "-c", HERE / "video_icd/submit.c", "-o", obj], check=True)
    direct = work / "direct.obj"
    subprocess.run([*service.compiler(), "-std=c11", "-Os", "-Wall", "-Wextra", "-Werror",
                    "-Wno-unused-function", "-DANYOS_D3D11_IDR", "-c",
                    HERE / "windows_video_decode.c", "-o", direct], check=True)
    subprocess.run(["llvm-ar", "rcs", archive, obj, direct], check=True)
    service.program(service.compiler(), 4, work, work,
                    video_probe=archive,
                    local_source=os.environ.get("ANYOS_VIRGL_SOURCE"))
    return work / "graphics-service.exe"


def cpu_fixture(work):
    """Only for the private overlay. Never package this DLL with the probe."""
    dll = work / "cpu.dll"
    manifest = work / "cpu.json"
    subprocess.run([*service.compiler(), "-shared", "-static", "-O2", "-s",
                    "-I", work / "virglrenderer/src/venus", HERE / "video_icd/cpu.c",
                    "-o", dll], check=True)
    manifest.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {
        "library_path": r".\cpu.dll", "api_version": "1.3.0"}}))
    return [(path, "/System/var/wxe/drive_c/video-test/" + path.name) for path in (manifest, dll)]


def check_guest(guest, output, exe):
    command = "wxe run /system/bin/graphics-video.exe "
    model = guest.command(command + "/video-check")
    (output / "service-model.log").write_bytes(model)
    for name in ("avc", "hevc", "main10", "og8", "og10", "avcp"):
        check(f"ICD model {name} rejected decoded=0".encode() in model, "Missing model rejection")
    for name in ("avc", "hevc", "main10"):
        marker = f"ICD model {name} DXVA bytes=matched controls=matched decoded=0"
        check(marker.encode() in model, f"Missing DXVA packet comparison for {name}")
        marker = f"ICD model {name} DXVA Vulkan slices=matched decoded=0"
        check(marker.encode() in model, f"Missing DXVA to Vulkan comparison for {name}")
        marker = f"ICD model {name} D3D11 submission=matched short=aborted decoded=0"
        check(marker.encode() in model, f"Missing D3D11 transfer or cleanup check for {name}")
    for name in ("hevc", "main10"):
        marker = f"ICD model {name} DXVA picture=232 matched decoded=0"
        check(marker.encode() in model, f"Missing HEVC DXVA picture comparison for {name}")
    check(b"ICD model avc DXVA picture=1040 matrix=224 matched decoded=0" in model,
          "Missing AVC DXVA picture and flat matrix comparison")
    check(b"ICD model avcp DXVA frames=19 wrap=1 gap=rejected decoded=0" in model,
          "Missing AVC DXVA chain and gap comparison")
    check(b"ICD model avcp replay frames=38 eos=2 feedback=continuous decoded=0" in model,
          "Missing AVC replay and end marker checks")
    check(b"ICD model avcp gap rejected before enumeration" in model, "Missing AVC gap rejection")
    check(b"PROOF" not in model, "Model claimed hardware output")
    for name in ("hevc", "main10", "og8", "og10"):
        check(f"ICD model {name} D3D11 320x192 samples=92160 decoded=0".encode() in model,
              f"Missing large D3D11 verification for {name}")
    for name in ("og8", "og10"):
        marker = f"ICD model {name} D3D11 frames=13 order=matched short=aborted decoded=0"
        check(marker.encode() in model, f"Missing HEVC sequence transfer for {name}")
        seek = f"ICD model {name} CRA frames=5 skipped=3 eos=drained decoded=0"
        check(seek.encode() in model, f"Missing CRA and end-of-stream check for {name}")
        replay = f"ICD model {name} replay frames=18 feedback=continuous decoded=0"
        check(replay.encode() in model, f"Missing HEVC in-session restart for {name}")
    for name in ("avc", "hevc", "main10", "avcp", "og8", "og10", "og8-seek", "og10-seek",
                 "og8-replay", "og10-replay", "avcp-replay"):
        negative = guest.command(command + f"/video-d3d11 {name} 1414:008c", expected_status=1)
        (output / f"d3d11-{name}.log").write_bytes(negative)
        check(b"D3D11 FAIL decoded=0" in negative and b"decoded=1" not in negative
              and b"VIDEO11 no unique hardware adapter" in negative,
              f"D3D11 {name} did not reject standard VGA")
    for name in ("dxva-avc", "hd8", "og8x", "avcp-seek", "og10-seek-seek", "avc-replay", "og8-seek-replay"):
        wrong = guest.command(command + f"/video-d3d11 {name} 1414:008c", expected_status=1)
        check(b"D3D11 invalid fixture" in wrong and b"VIDEO11" not in wrong,
              f"D3D11 accepted invalid selector {name}")
    bad = guest.command(command + "/video-d3d11 avc 1414:008c extra", expected_status=1)
    check(b"D3D11 invalid arguments" in bad, "D3D11 accepted trailing arguments")
    bad = guest.command(command + "/video og8 1234:5678 bad.json", expected_status=1)
    (output / "service-reject.log").write_bytes(bad)
    check(b"VIDEO invalid ICD manifest or library path" in bad and b"PROOF" not in bad,
          "Expected path rejection")
    unknown = guest.command(command + "/video avcx 1234:5678 bad.json", expected_status=1)
    check(b"VIDEO invalid profile" in unknown and b"PROOF" not in unknown,
          "Unknown profile reached the manifest loader")
    for name in ("og8", "og10", "hd8"):
        check(f"ICD model {name} HEVC rps=matched frames=13 decoded=0".encode() in model,
              f"Missing FFmpeg reference set comparison for {name}")
        marker = f"ICD model {name} Vulkan HEVC commands=26 distinct=13 coincide=13 decoded=0".encode()
        check(model.count(marker) == 1, f"Expected exactly one Vulkan HEVC command check for {name}")
    for name in ("hevc", "main10", "og8", "og10", "hd8"):
        check(f"ICD model {name} large validated decoded=0".encode() in model,
              f"Missing large HEVC model verification for {name}")
    check(b"ICD model avc NV12 visible=17766 padding=zero decoded=0" in model,
          "Missing AVC NV12 export and margin check")
    check(b"ICD model dxva-avc parameters=matched decoded=0" in model,
          "Missing AVC DXVA to Vulkan parameter verification")
    for name in ("avc", "og10", "avcp", "hd8", "dxva-avc"):
        result = guest.command(command + f"/video {name} 1234:5678 C:/video-test/cpu.json",
                               expected_status=1)
        (output / f"service-cpu-{name}.log").write_bytes(result)
        check(f"ICD {name} selected 1234:5678".encode() in result
              and b"VIDEO fixture CPU inspected and instance destroyed" in result
              and b"ICD FAIL no matching hardware adapter" in result and b"PROOF" not in result,
              f"{name} did not reject and release the CPU through the manifest loader")
    print("PASS service manifest, ICD negotiation, matching CPU rejection and cleanup")
    shutil.copyfile(exe, output / "graphics-video.exe")
    shutil.copyfile(exe.parent / "virglrenderer.txt", output / "virglrenderer.txt")
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    (output / "service.sha256").write_text(f"{digest}  graphics-video.exe\n")
    print("PASS graphics service ICD model and relative path rejection", digest)
