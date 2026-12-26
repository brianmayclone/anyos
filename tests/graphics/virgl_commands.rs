//! Exercise the real VirGL encoder using a synchronous mock control queue.
extern crate alloc;
extern crate self as libsyscall;

#[allow(dead_code)]
#[path = "../../libs/libgpu/src/abi.rs"]
mod abi;
use std::cell::{Cell, RefCell};
const VIRGL_CCMD_RESOURCE_INLINE_WRITE: u32 = 9;
const VIRGL_CCMD_SET_SUB_CTX: u32 = 28;
const VIRGL_OBJECT_SURFACE: u32 = 8;
const VIRGL_CCMD_DESTROY_SUB_CTX: u32 = 30;
const PIPE_BUFFER: u32 = 0;
const PIPE_FORMAT_R8_UNORM: u32 = 64;
#[path = "../../drivers/gpu/virgl/src/buffers.rs"]
mod buffers;
#[path = "../../libs/libgpu_abi/src/texture.rs"]
#[allow(dead_code)]
mod texture_abi;
use texture_abi::SurfaceWrite;
fn virgl_texel_bytes(_: u32, _: u32) -> Option<u32> { Some(4) }
#[path = "../../drivers/gpu/virgl/src/commands.rs"]
mod commands;
#[path = "../../drivers/gpu/virgl/src/targets.rs"]
mod targets;
use commands::{inline_write, CmdBuf, SUBMIT_WORDS};

thread_local! {
    static BATCHES: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
    static FAIL: Cell<bool> = const { Cell::new(false) };
}

fn gpu_3d_submit(words: &[u32]) -> u32 {
    assert!(!words.is_empty() && words.len() <= SUBMIT_WORDS);
    let mut rest = words;
    while let Some(header) = rest.first() {
        let n = 1 + (*header >> 16) as usize;
        assert!(n <= rest.len(), "split packet");
        rest = &rest[n..];
    }
    BATCHES.with_borrow_mut(|b| b.push(words.to_vec()));
    if FAIL.replace(false) {
        u32::MAX
    } else {
        0
    }
}

#[test]
fn exact_limit_and_next_draw() {
    let mut cmd = CmdBuf::new();
    cmd.push_cmd(1, 0, SUBMIT_WORDS as u32 - 1);
    cmd.words.resize(SUBMIT_WORDS, 0);
    BATCHES.with_borrow(|b| assert!(b.is_empty()));
    cmd.push_cmd(2, 0, 1);
    cmd.push_f32(3.0);
    assert_eq!(cmd.submit(), 0);
    assert_eq!(cmd.submit(), 0);
    BATCHES.with_borrow(|b| {
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].len(), SUBMIT_WORDS);
        assert_eq!(b[1], [0x10002, 3f32.to_bits()]);
    });
}

#[test]
fn unaligned_uploads_reassemble_and_keep_the_draw_last() {
    for length in [1, 7, 49152, 49153, 65536, 65537, 327681] {
        let mut cmd = CmdBuf::new();
        let data: Vec<_> = (0..=length).map(|i| i as u8).collect();
        assert!(inline_write(&mut cmd, 81, &data[1..]));
        cmd.push_cmd(8, 0, 0);
        assert_eq!(cmd.submit(), 0);
        let batches = BATCHES.take();
        if length <= 49152 {
            assert_eq!(batches.len(), 1);
        }
        let mut words = batches.concat();
        assert_eq!(words.pop(), Some(8));
        let mut output = Vec::new();
        let mut rest = words.as_slice();
        while !rest.is_empty() {
            let (packet, next) = rest.split_at((rest[0] >> 16) as usize + 1);
            assert_eq!(packet[0] & 0xFFFF, 9);
            assert_eq!(packet[1], 81);
            assert_eq!(packet[6] as usize, output.len());
            let bytes: Vec<_> = packet[12..].iter().flat_map(|x| x.to_le_bytes()).collect();
            let n = packet[9] as usize;
            output.extend_from_slice(&bytes[..n]);
            assert!(bytes[n..].iter().all(|byte| *byte == 0));
            rest = next;
        }
        assert_eq!(output, data[1..]);
    }
}

#[test]
fn submission_error_survives_implicit_split_flush_and_present() {
    let mut cmd = CmdBuf::new();
    FAIL.set(true);
    assert!(!inline_write(&mut cmd, 81, &vec![1; 100000]));
    assert!(!cmd.flush());
    assert!(!cmd.flush());
    assert_eq!(cmd.submit(), u32::MAX);
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 1));
    cmd.push_cmd(0, 0, 0);
    assert_eq!(cmd.submit(), 0);
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 2));
}

#[test]
fn relinking_after_many_object_allocations_keeps_both_handles() {
    let mut programs = commands::Programs::default();
    let first = programs.link(1, 2);
    let next = programs.link(0x10001, 0x20002);
    assert_ne!(first, next);
    assert_eq!(programs.link(1, 2), first);
    assert_eq!(programs.shaders(first), Some((1, 2)));
    assert_eq!(programs.shaders(next), Some((0x10001, 0x20002)));
    programs.remove_shader(1);
    assert_eq!(programs.shaders(first), None);
    assert_eq!(programs.shaders(next), Some((0x10001, 0x20002)));
    assert_eq!(programs.shaders(0), Some((0, 0)));
    assert_eq!(programs.link(0, 2), 0);
}

const VIRGL_CCMD_CREATE_OBJECT: u32 = 1;
const VIRGL_CCMD_DESTROY_OBJECT: u32 = 3;
const VIRGL_CCMD_SET_SAMPLER_VIEWS: u32 = 10;
const VIRGL_CCMD_BIND_SAMPLER_STATES: u32 = 18;
const VIRGL_OBJECT_SAMPLER_VIEW: u32 = 6;
const PIPE_FORMAT_B8G8R8A8_UNORM: u32 = 1;
const PIPE_TEXTURE_2D: u32 = 2;
const PIPE_SHADER_FRAGMENT: u32 = 1;

#[path = "../../drivers/gpu/virgl/src/samplers.rs"]
mod samplers;

#[test]
fn texture_is_retained_across_draws_slots_and_filter_changes() {
    let mut cmd = CmdBuf::new();
    let mut slots = samplers::Bindings::default();
    let mut next = 41;
    let mut texture = samplers::Texture::new(1, 200, 4, 2);
    assert_eq!((texture.width, texture.height), (4, 2));
    assert_eq!(texture.id, 1);
    let view = texture.view(&mut cmd, &mut next);
    slots.bind(&mut cmd, 0, view, 51);
    assert_eq!(cmd.submit(), 0);
    for _ in 0..64 {
        slots.bind(&mut cmd, 0, view, 51);
    }
    assert!(cmd.words.is_empty());
    slots.bind(&mut cmd, 0, view, 52);
    assert_eq!(cmd.words, [0x30012, 1, 0, 52]);
    assert_eq!(texture.view(&mut cmd, &mut next), view);
    slots.bind(&mut cmd, 3, view, 51);
    assert_eq!(next, 42);
    assert_eq!(cmd.submit(), 0);
    texture.release(&mut cmd, &mut slots);
    // Unbind all slots first. Object destruction is the last packet.
    assert_eq!(
        cmd.words,
        [0x6000a, 1, 0, 0, 0, 0, 41, 0x3000a, 1, 3, 0, 0x10603, 41]
    );
}

#[test]
fn shadow_detach_preserves_color_that_replaced_an_older_binding() {
    let mut cmd = CmdBuf::new();
    let mut slots = samplers::Bindings::default();
    let (depth, color) = (70, 71);
    for i in [1, 7] {
        slots.bind(&mut cmd, i, depth, 13);
    }
    slots.bind(&mut cmd, 1, color, 12);
    assert_eq!(cmd.submit(), 0);
    assert!(slots.detach(&mut cmd, depth));
    assert_eq!(cmd.words, [0x3000a, 1, 7, 0]);
    assert!(!slots.detach(&mut cmd, depth));
    assert_eq!(cmd.submit(), 0);
    slots.bind(&mut cmd, 1, color, 12);
    assert!(cmd.words.is_empty());
    slots.bind(&mut cmd, 1, depth, 13);
    assert_eq!(cmd.words, [0x3000a, 1, 1, depth, 0x30012, 1, 1, 13]);
}

#[test]
fn failed_unbind_stays_visible_until_the_readback_boundary() {
    let mut cmd = CmdBuf::new();
    let mut slots = samplers::Bindings::default();
    slots.bind(&mut cmd, 2, 17, 81);
    assert_eq!(cmd.submit(), 0);
    FAIL.set(true);
    assert!(slots.detach(&mut cmd, 17));
    assert!(!cmd.flush());
    cmd.push_cmd(8, 0, 0);
    assert!(!cmd.flush());
    assert_eq!(cmd.submit(), u32::MAX);
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 2));
}

#[test]
fn failed_draw_does_not_discard_subcontext_teardown() {
    let mut cmd = CmdBuf::new();
    FAIL.set(true);
    cmd.push_cmd(8, 0, 0);
    assert!(!cmd.flush());
    cmd.push_cmd(3, 6, 1);
    cmd.push(42);
    assert!(cmd.destroy_subcontext(1));
    BATCHES.with_borrow(|b| {
        assert_eq!(b.len(), 2);
        assert_eq!(b[1], [0x1001c, 0, 0x1001e, 1]);
    });
    FAIL.set(true);
    assert!(!cmd.destroy_subcontext(1));
}

#[test]
fn patch_packs_only_changed_texels_across_packet_boundaries() {
    let r = abi::Update2d {
        width: 900,
        height: 628,
        x: 16,
        y: 61,
        w: 192,
        h: 112,
    };
    let pixels: Vec<_> = (0..r.width * r.height).collect();
    let mut cmd = CmdBuf::new();
    assert!(commands::inline_pixels(&mut cmd, 73, &pixels, &r));
    assert_eq!(cmd.submit(), 0);
    BATCHES.with_borrow(|b| {
        assert_eq!(b.len(), 2);
        let mut y = r.y;
        for packet in b {
            let rows = packet[10];
            assert_eq!(
                packet[0],
                ((11 + rows * r.w) << 16) | VIRGL_CCMD_RESOURCE_INLINE_WRITE
            );
            assert_eq!(
                &packet[1..12],
                &[73, 0, 0, 768, rows * 768, 16, y, 0, 192, rows, 1]
            );
            assert_eq!(packet.len(), 12 + (rows * r.w) as usize);
            for row in packet[12..].chunks_exact(r.w as usize) {
                let start = (y * r.width + r.x) as usize;
                assert_eq!(row, &pixels[start..start + r.w as usize]);
                y += 1;
            }
        }
        assert_eq!(y, r.y + r.h);
    });
}

#[test]
fn invalid_patch_cannot_modify_the_command_stream() {
    let mut cmd = CmdBuf::new();
    let r = abi::Update2d {
        width: 4,
        height: 2,
        x: 1,
        y: 1,
        w: 3,
        h: 1,
    };
    for bad in [
        abi::Update2d { w: 0, ..r },
        abi::Update2d { h: 0, ..r },
        abi::Update2d { x: 2, ..r },
        abi::Update2d { y: u32::MAX, ..r },
        abi::Update2d { w: u32::MAX, ..r },
        abi::Update2d {
            height: 0x40000002,
            ..r
        },
    ] {
        assert!(!commands::inline_pixels(&mut cmd, 1, &[0; 8], &bad));
    }
    assert!(!commands::inline_pixels(&mut cmd, 0, &[0; 8], &r));
    assert!(!commands::inline_pixels(&mut cmd, 1, &[0; 7], &r));
    assert!(cmd.words.is_empty());
    assert!(commands::inline_pixels(&mut cmd, 1, &[0; 8], &r));
}

#[test]
fn failed_patch_submission_cannot_reach_the_draw() {
    let r = abi::Update2d {
        width: 256,
        height: 96,
        x: 0,
        y: 0,
        w: 256,
        h: 96,
    };
    let mut cmd = CmdBuf::new();
    FAIL.set(true);
    assert!(!commands::inline_pixels(&mut cmd, 2, &[0; 256 * 96], &r));
    assert_eq!(cmd.submit(), u32::MAX);
    assert!(cmd.words.is_empty());
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 1));
}

#[test]
fn packet_budget_reserves_virtio_header_and_accounts_for_row_rounding() {
    assert_eq!(SUBMIT_WORDS * 4 + 32, 65536);
    assert!(commands::prefer_rect(900, 628, 384, 144));
    assert!(!commands::prefer_rect(900, 628, 900, 160));
    assert!(!commands::prefer_rect(32, 32, 16, 17));
    assert!(!commands::prefer_rect(32, 32, 33, 1));
    assert!(!commands::prefer_rect(32, 32, 1, 0));
    // Complete rows, not just the total byte count, constrain a packet.
    assert!(commands::prefer_rect(10000, 128, 8200, 4));
    assert!(!commands::prefer_rect(10000, 128, 8200, 5));
    let rect = abi::Update2d {
        width: 900,
        height: 628,
        x: 16,
        y: 61,
        w: 384,
        h: 144,
    };
    let pixels: Vec<_> = (0..rect.width * rect.height).collect();
    let mut cmd = CmdBuf::new();
    assert!(commands::inline_pixels(&mut cmd, 81, &pixels, &rect));
    assert_eq!(cmd.submit(), 0);
    let batches = BATCHES.take();
    assert_eq!(batches.len(), 4);
    let mut row = rect.y;
    for batch in batches {
        assert!(batch.len() * 4 + 32 <= 65536);
        assert_eq!(batch[6], rect.x);
        assert_eq!(batch[7], row);
        assert_eq!(batch[9], rect.w);
        for values in batch[12..].chunks_exact(rect.w as usize) {
            let start = (row * rect.width + rect.x) as usize;
            assert_eq!(values, &pixels[start..start + rect.w as usize]);
            row += 1;
        }
    }
    assert_eq!(row, rect.y + rect.h);
}

#[test]
fn replacing_first_texture_keeps_the_higher_sampler_views() {
    let mut cmd = CmdBuf::new();
    let mut bindings = samplers::Bindings::default();
    bindings.bind(&mut cmd, 0, 141, 13);
    bindings.bind(&mut cmd, 1, 142, 13);
    bindings.bind(&mut cmd, 2, 143, 13);
    assert_eq!(cmd.submit(), 0);
    bindings.bind(&mut cmd, 0, 144, 13);
    assert_eq!(cmd.words, [0x5000a, 1, 0, 144, 142, 143]);
    let len = cmd.words.len();
    bindings.bind(&mut cmd, 1, 142, 13);
    assert_eq!(cmd.words.len(), len);
}

#[test]
fn compute_mode_routes_explicit_and_implicit_submissions() {
    let mut cmd = CmdBuf::new();
    cmd.submitter = |words| {
        assert_eq!(words[0] & 0xffff, 8);
        gpu_3d_submit(words)
    };
    cmd.push_cmd(8, 0, SUBMIT_WORDS as u32 - 1);
    cmd.words.resize(SUBMIT_WORDS, 0);
    cmd.push_cmd(8, 0, 0);
    assert_eq!(cmd.submit(), 0);
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 2));
}

#[test]
fn compute_input_coordinates_are_texels_and_strides_are_bytes() {
    let mut cmd = CmdBuf::new();
    let data: Vec<u32> = (0..384 * 8 * 4)
        .map(|v| (v as f32 - 3.25).to_bits())
        .collect();
    assert!(commands::inline_input(&mut cmd, 22, &data, 384, 8));
    assert_eq!(
        &cmd.words[1..12],
        &[22, 0, 0, 6144, 49152, 0, 0, 0, 384, 8, 1]
    );
    assert_eq!(&cmd.words[12..], &data);
    BATCHES.with_borrow(|b| assert!(b.is_empty()));
    assert_eq!(cmd.submit(), 0);
    for (w, h) in [(0, 0), (384, 7), (384, 9), (u32::MAX, u32::MAX)] {
        assert!(!commands::inline_input(&mut cmd, 22, &data, w, h));
    }
    assert!(!commands::inline_input(
        &mut cmd,
        22,
        &vec![0; 4 * 4096],
        4096,
        1
    ));
    assert!(cmd.words.is_empty());
}

#[test]
fn textures_with_levels_name_all_of_them_and_release_their_surface() {
    let mut cmd = CmdBuf::new();
    let mut next = 40;
    let mut texture = samplers::Texture::new(1, 9, 64, 64);
    texture.levels = 4;
    assert_eq!(texture.view(&mut cmd, &mut next), 40);
    assert_eq!(texture.view(&mut cmd, &mut next), 40);
    assert_eq!(cmd.words.len(), 7);
    assert_eq!(cmd.words[5], 3 << 8, "last level");
    cmd.words.clear();
    texture.surface = 41;
    texture.release(&mut cmd, &mut samplers::Bindings::default());
    assert_eq!(cmd.words, [0x10000 | VIRGL_OBJECT_SAMPLER_VIEW << 8 | VIRGL_CCMD_DESTROY_OBJECT, 40,
        0x10000 | VIRGL_OBJECT_SURFACE << 8 | VIRGL_CCMD_DESTROY_OBJECT, 41]);
}

#[test]
fn sampler_words_follow_the_gl_modes() {
    let word = samplers::sampler_word;
    // Repeat, nearest, no levels.
    assert_eq!(word(0x2600, 0, 0x2600, 0x2901, 0x2901), 2 << 6 | 2 << 11);
    // Clamp on both axes, linear, no levels.
    assert_eq!(word(0x2601, 1, 0x2601, 0x812F, 0x812F), 2 | 2 << 3 | 2 << 6 | 1 << 9 | 2 << 11 | 1 << 13);
    // Blended levels are sharp at flat angles.
    assert_eq!(word(0x2703, 0x2703, 0x2601, 0x2901, 0x8370), 4 << 3 | 2 << 6 | 1 << 9 | 1 << 11 | 1 << 13 | 8 << 20);
}

#[derive(Default)]
struct Card {
    created: u32,
    live: std::collections::BTreeMap<u32, Vec<u8>>,
    refuse: bool,
}

thread_local! {
    static CARD: RefCell<Card> = RefCell::default();
}

fn gpu_3d_resource_create(_: u32, _: u32, _: u32, width: u32, _: u32) -> u32 {
    CARD.with_borrow_mut(|c| {
        c.created += 1;
        c.live.insert(c.created, vec![0; width as usize]);
        c.created
    })
}

fn gpu_3d_resource_destroy(id: u32) -> u32 {
    CARD.with_borrow_mut(|c| assert!(c.live.remove(&id).is_some(), "destroyed twice"));
    0
}

fn gpu_3d_surface_write(w: &SurfaceWrite, data: &[u8]) -> bool {
    assert_eq!((w.w as usize, w.h, w.stride), (data.len(), 1, w.w));
    CARD.with_borrow_mut(|c| {
        if !c.refuse {
            c.live.get_mut(&w.resource).unwrap()[w.x as usize..][..data.len()].copy_from_slice(data);
        }
        !c.refuse
    })
}

#[test]
fn a_buffer_for_each_picture_uses_three_resources_in_turn() {
    let (mut cmd, mut buffers) = (CmdBuf::new(), buffers::Buffers::default());
    let mut ids = Vec::new();
    for picture in 0..30u32 {
        // The length differs a bit, as when things come and go.
        let data: Vec<u8> = (0..2_800_000 + picture * 40).map(|i| (i ^ picture) as u8).collect();
        let id = buffers.upload(&mut cmd, &data, 16);
        CARD.with_borrow(|c| assert_eq!(c.live[&id][..data.len()], data));
        assert!(!ids.iter().rev().take(2).any(|&old| old == id), "the last two may still be drawn");
        ids.push(id);
        cmd.push_cmd(8, 0, 1);
        cmd.push(id);
        buffers.release(&mut cmd, id);
        assert_eq!(cmd.words.len(), 2, "releasing sends nothing");
        cmd.flush();
    }
    CARD.with_borrow(|c| assert_eq!((c.created, c.live.len()), (3, 3)));
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 30));
    buffers.destroy_idle();
    CARD.with_borrow(|c| assert!(c.live.is_empty()));
}

#[test]
fn waiting_commands_keep_their_buffers() {
    let (mut cmd, mut buffers) = (CmdBuf::new(), buffers::Buffers::default());
    let mut ids = std::collections::BTreeSet::new();
    for i in 0..40 {
        let id = buffers.upload(&mut cmd, &[i; 100_000], 16);
        cmd.push_cmd(8, 0, 1);
        cmd.push(id);
        let waiting = cmd.words.chunks(2).map(|c| c[1]).collect::<Vec<_>>();
        buffers.release(&mut cmd, id);
        if !cmd.words.is_empty() {
            CARD.with_borrow(|c| assert!(waiting.iter().all(|id| c.live[id][0] <= i)));
            assert!(ids.insert(id), "written while a command waits for it");
        } else {
            ids.clear();
        }
    }
    CARD.with_borrow(|c| assert!(c.live.len() <= 8));
}

#[test]
fn limits_kinds_and_a_refused_transfer() {
    let (mut cmd, mut buffers) = (CmdBuf::new(), buffers::Buffers::default());
    // Small ones travel as commands and go at once.
    let small = buffers.upload(&mut cmd, &[1; 4096], 16);
    BATCHES.with_borrow(|b| assert_eq!(b.len(), 1));
    buffers.release(&mut cmd, small);
    CARD.with_borrow(|c| assert!(c.live.is_empty()));
    // At most 32 MiB stay.
    let ids: Vec<_> = (0..5).map(|_| buffers.upload(&mut cmd, &[2; 10 << 20], 16)).collect();
    ids.iter().for_each(|&id| buffers.release(&mut cmd, id));
    CARD.with_borrow(|c| assert_eq!(c.live.len(), 3));
    // Vertices never land in a buffer for indices.
    let index = buffers.upload(&mut cmd, &[3; 10 << 20], 32);
    assert!(!ids.contains(&index));
    CARD.with_borrow_mut(|c| c.refuse = true);
    let before = BATCHES.with_borrow(|b| b.len());
    assert_ne!(buffers.upload(&mut cmd, &[4; 100_000], 16), 0);
    assert!(BATCHES.with_borrow(|b| b.len()) > before);
    let live = CARD.with_borrow(|c| c.live.len());
    FAIL.set(true);
    assert_eq!(buffers.upload(&mut cmd, &[5; 100_000], 16), 0);
    CARD.with_borrow(|c| assert_eq!(c.live.len(), live));
}
