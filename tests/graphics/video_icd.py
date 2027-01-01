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
from video_samples import header_reader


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


def avc_picture_reference(clip):
    """Pack DXVA_PicParams_H264 from the generated progressive IDR's trace."""
    field = header_reader(clip)
    if (field("frame_mbs_only_flag") != 1 or field("slice_type") % 5 != 2
            or field("pic_order_cnt_type") != 0 or field("pic_order_cnt_lsb") != 0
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
    # POC type 0 omits delta_pic_order_always_zero_flag. No slice group map.
    data += struct.pack("<H11B", field("frame_num"), field("log2_max_frame_num_minus4"),
                        field("pic_order_cnt_type"), field("log2_max_pic_order_cnt_lsb_minus4"),
                        0, field("direct_8x8_inference_flag"), field("entropy_coding_mode_flag"),
                        field("bottom_field_pic_order_in_frame_present_flag"),
                        field("num_slice_groups_minus1"), 0,
                        field("deblocking_filter_control_present_flag"),
                        field("redundant_pic_cnt_present_flag"))
    data += bytes(1 + 2 + 810)  # reserved byte, slice group change rate and map
    if len(data) != 1040:
        raise ValueError("Unexpected DXVA_PicParams_H264 size")
    return data


def build(work, fixtures):
    work.mkdir()
    (fixtures / "avc.picture").write_bytes(avc_picture_reference(fixtures / "avc.mp4"))
    for name in ("avc", "hevc", "main10"):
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
    service.program(service.compiler(), 4, work, work,
                    video_probe=work / "target" / target / "release/videoicd.lib",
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
    check(b"ICD model avc DXVA picture=1040 matrix=224 matched decoded=0" in model,
          "Missing AVC DXVA picture and flat matrix comparison")
    check(b"ICD model avcp gap rejected before enumeration" in model, "Missing AVC gap rejection")
    check(b"PROOF" not in model, "Model claimed hardware output")
    bad = guest.command(command + "/video og8 1234:5678 bad.json", expected_status=1)
    (output / "service-reject.log").write_bytes(bad)
    check(b"VIDEO invalid ICD manifest or library path" in bad and b"PROOF" not in bad,
          "Expected path rejection")
    unknown = guest.command(command + "/video avcx 1234:5678 bad.json", expected_status=1)
    check(b"VIDEO invalid profile" in unknown and b"PROOF" not in unknown,
          "Unknown profile reached the manifest loader")
    for name in ("avc", "og10", "avcp"):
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
