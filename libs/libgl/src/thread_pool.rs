//! Tile-based parallel rasterization thread pool.
//!
//! Frame-level batching: draw calls collect triangles + render state into
//! sub-batches during the frame. At `gl_swap_buffers`, all sub-batches are
//! submitted to workers in one go — ONE wake-up per frame, not per draw call.
//!
//! Fully transparent to client applications — the pool is initialized
//! automatically at `gl_init` and workers are cleaned up at `gl_deinit`
//! (or when the process exits, if the kernel supports it).

use crate::geometry::{Fate, Stage};
use crate::rasterizer::raster::ResolvedTexture;
use crate::rasterizer::ClipVertex;
use crate::rasterizer::FastPathInfo;
use crate::state::MAX_TEXTURE_UNITS;
use crate::syscall;
use core::sync::atomic::{AtomicU32, Ordering};

/// Maximum number of worker threads (hard cap).
const MAX_WORKERS: usize = 7;

/// The drawing thread works along with the workers under this number.
const CALLER: usize = MAX_WORKERS;

/// Strips the target is cut into. Whoever is free takes the next one, so an
/// empty sky does not leave a core idle while another draws all the ground.
const BANDS: usize = 24;

/// Maximum triangles per frame (screen-space, after clipping).
const MAX_TRIS: usize = 16384;

/// Maximum sub-batches per frame (one per draw call).
const MAX_SUB_BATCHES: usize = 64;

/// Usable stack size per worker thread.
///
/// The parallel raster worker path keeps several fairly large fixed-size local
/// arrays plus a `ShaderExec` on the stack while walking triangles. 64 KiB was
/// too optimistic and produced reliable user-mode page faults in larger scenes
/// (Forger fullscreen / first heavy frame).
const WORKER_STACK_SIZE: usize = 512 * 1024;

/// Extra mapped slack above the initial worker `RSP`.
///
/// Some Rust-generated entry/prologue paths touch a small amount of stack
/// memory above the initial `RSP`. Give them a whole page instead of relying on
/// a tiny byte cushion.
const WORKER_STACK_TOP_SLACK: usize = 4096;

/// Total anonymous mapping size for each worker stack.
const WORKER_STACK_MAPPING_SIZE: usize = WORKER_STACK_SIZE + WORKER_STACK_TOP_SLACK;

// ── Shared work data ─────────────────────────────────────────────────────

/// A screen-space triangle ready for rasterization.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct ScreenTri {
    pub v0: ClipVertex,
    pub v1: ClipVertex,
    pub v2: ClipVertex,
    pub s0: [f32; 3],
    pub s1: [f32; 3],
    pub s2: [f32; 3],
}

/// Per-draw-call render state + triangle range.
#[repr(C)]
struct SubBatch {
    /// Vertices still to compute, triangle by triangle.
    stage: Option<Stage>,
    tri_start: u32,
    tri_end: u32,

    // Rasterization parameters
    depth_test: bool,
    depth_func: u32,
    depth_mask: bool,
    blend_enabled: bool,
    blend_src: u32,
    blend_dst: u32,

    // Fast path texture
    fast_tex_data: *const u32,
    fast_tex_w: u32,
    fast_tex_h: u32,
    fast_tex_len: usize,
    fast_mat_r: f32,
    fast_mat_g: f32,
    fast_mat_b: f32,
    terrain: crate::rasterizer::terrain::Terrain,
    fast_mode: u32,
    use_fast_path: bool,

    // General path shader data
    fs_ir_ptr: *const crate::compiler::ir::Program,
    /// The fragment program may leave out pixels, even without a color.
    discards: bool,
    uniforms: [[f32; 4]; crate::rasterizer::MAX_UNIFORM_SLOTS],
    uniforms_len: usize,
    num_varyings: usize,
    fs_jit: Option<crate::compiler::backend_jit::JitFn>,
    bound_textures: [u32; MAX_TEXTURE_UNITS],
}

unsafe impl Send for SubBatch {}
unsafe impl Sync for SubBatch {}

/// Worker state machine.
const WORKER_IDLE: u32 = 0;
const WORKER_WORK: u32 = 1;
const WORKER_BUSY: u32 = 2;
const WORKER_EXIT: u32 = 3;
/// Idle, and only a wake-up brings it back.
const WORKER_ASLEEP: u32 = 4;

/// Per-worker control block.
#[repr(C)]
struct WorkerCtl {
    state: AtomicU32,
}

impl WorkerCtl {
    /// Work or the end, for a worker that may be asleep.
    fn call(&self, state: u32) {
        if self.state.swap(state, Ordering::AcqRel) == WORKER_ASLEEP {
            syscall::wake_word(&self.state);
        }
    }

    /// Sleeps until `call`. May return early.
    fn sleep(&self) {
        let _ = self.state.compare_exchange(WORKER_IDLE, WORKER_ASLEEP, Ordering::AcqRel, Ordering::Acquire);
        syscall::wait_word(&self.state, WORKER_ASLEEP);
    }
}

/// Global thread pool state.
static mut POOL: Option<ThreadPool> = None;

struct ThreadPool {
    num_workers: usize,
    workers: [WorkerCtl; MAX_WORKERS],

    // Framebuffer pointers (set once at flush, read by workers)
    color_ptr: *mut u32,
    depth_ptr: *mut f32,
    fb_w: u32,
    fb_h: u32,
    has_color: bool,
    has_depth: bool,

    // Triangle buffer (filled during draw calls)
    tri_buf: [ScreenTri; MAX_TRIS],
    tri_count: usize,

    // Sub-batch list (filled during draw calls, processed at flush)
    sub_batches: [SubBatch; MAX_SUB_BATCHES],
    sub_batch_count: usize,

    /// Draw calls among the sub-batches whose vertices are not computed yet.
    deferred: usize,
    /// Triangles to cut, whoever finds one adds it.
    clip_list: [AtomicU32; MAX_CLIP],

    /// Sub-batch and nearest depth of every triangle in `tri_buf`.
    tri_batch: [u8; MAX_TRIS],
    tri_depth: [f32; MAX_TRIS],

    // Triangles that touch a strip, by their index in `tri_buf`.
    band_h: u32,
    band_refs: [[u16; MAX_TRIS]; BANDS],
    band_counts: [usize; BANDS],
}

/// Slot without a visible triangle.
const EMPTY: u8 = u8::MAX;

/// Slots the cut triangles of a flush can take beyond their own.
const MAX_CLIP: usize = 1024;

/// Triangles one thread computes at a time.
const JOB: usize = 64;

/// Computing triangles, and the last job of it has ended.
static NEXT_JOB: AtomicU32 = AtomicU32::new(0);
static JOBS_DONE: AtomicU32 = AtomicU32::new(0);
/// Jobs of this flush. Cutting adds triangles that need no computing.
static JOBS: AtomicU32 = AtomicU32::new(0);
static TRIS: AtomicU32 = AtomicU32::new(0);
static CLIPS: AtomicU32 = AtomicU32::new(0);
/// Set while the strips may be drawn.
static FILL: AtomicU32 = AtomicU32::new(0);

/// The next strip nobody has taken yet.
static NEXT_BAND: AtomicU32 = AtomicU32::new(BANDS as u32);
const _: () = assert!(MAX_TRIS <= 1 << 16 && MAX_SUB_BATCHES <= 1 << 8);

fn band_height(fb_h: u32) -> u32 {
    fb_h.div_ceil(BANDS as u32).max(1)
}

// Worker thread IDs and stacks
static mut WORKER_TIDS: [u32; MAX_WORKERS] = [0; MAX_WORKERS];
static mut WORKER_STACKS: [u64; MAX_WORKERS] = [0; MAX_WORKERS];
static CURRENT_SUB_BATCH: [AtomicU32; MAX_WORKERS + 1] = [
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
    AtomicU32::new(u32::MAX),
];

fn worker_exit_stub() {
    let tid = syscall::getpid();
    let _ = syscall::kill(tid, 9);
    loop {
        syscall::sleep_us(1000);
    }
}

/// Initialize the thread pool with `n` workers.
fn init_pool(n: usize, fb_h: u32) {
    let n = n.min(MAX_WORKERS);
    if n == 0 {
        return;
    }

    unsafe {
        let pool = POOL.get_or_insert_with(|| ThreadPool {
            num_workers: n,
            workers: core::array::from_fn(|_| WorkerCtl {
                state: AtomicU32::new(WORKER_IDLE),
            }),
            color_ptr: core::ptr::null_mut(),
            depth_ptr: core::ptr::null_mut(),
            fb_w: 0,
            fb_h: 0,
            has_color: false,
            has_depth: false,
            tri_buf: core::mem::zeroed(),
            tri_count: 0,
            sub_batches: core::mem::zeroed(),
            sub_batch_count: 0,
            deferred: 0,
            clip_list: core::array::from_fn(|_| AtomicU32::new(0)),
            tri_batch: [0; MAX_TRIS],
            tri_depth: [0.0; MAX_TRIS],
            band_h: 1,
            band_refs: core::mem::zeroed(),
            band_counts: [0; BANDS],
        });
        pool.num_workers = n;

        pool.band_h = band_height(fb_h);
        for i in 0..n {
            pool.workers[i].state.store(WORKER_IDLE, Ordering::Relaxed);
        }

        // Spawn worker threads
        static WORKER_ENTRIES: [fn(); MAX_WORKERS] = [
            worker_entry_0,
            worker_entry_1,
            worker_entry_2,
            worker_entry_3,
            worker_entry_4,
            worker_entry_5,
            worker_entry_6,
        ];

        for i in 0..n {
            let stack_addr = syscall::mmap(WORKER_STACK_MAPPING_SIZE as u32);
            if stack_addr == u64::MAX || stack_addr == 0 {
                crate::serial_println!("[libgl] thread_pool: mmap failed for worker {}", i);
                pool.num_workers = i;
                return;
            }
            WORKER_STACKS[i] = stack_addr;
            let stack_end = (stack_addr as usize) + WORKER_STACK_MAPPING_SIZE;
            let stack_top = stack_end - WORKER_STACK_TOP_SLACK - 8;
            unsafe {
                *(stack_top as *mut usize) = worker_exit_stub as usize;
            }
            let tid = syscall::thread_create(WORKER_ENTRIES[i], stack_top, "gl_worker");
            if tid == 0 {
                crate::serial_println!(
                    "[libgl] thread_pool: thread_create failed for worker {}",
                    i
                );
                syscall::munmap(stack_addr, WORKER_STACK_MAPPING_SIZE as u32);
                WORKER_STACKS[i] = 0;
                pool.num_workers = i;
                return;
            }
            WORKER_TIDS[i] = tid;
        }

        crate::serial_println!("[libgl] thread_pool: spawned {} workers, fb_h={}", n, fb_h);
    }
}

// Worker entry points
fn worker_entry_0() {
    worker_main(0);
}
fn worker_entry_1() {
    worker_main(1);
}
fn worker_entry_2() {
    worker_main(2);
}
fn worker_entry_3() {
    worker_main(3);
}
fn worker_entry_4() {
    worker_main(4);
}
fn worker_entry_5() {
    worker_main(5);
}
fn worker_entry_6() {
    worker_main(6);
}

/// Worker main loop. Sleeps until work arrives and draws strips until none
/// are left.
fn worker_main(id: usize) {
    loop {
        // SAFETY: the pool lives until this thread was told to exit.
        let ctl = unsafe { &(*core::ptr::addr_of!(POOL)).as_ref().unwrap().workers[id] };

        // Wait for work — tight spin first, then sleep
        let mut idle_spins: u32 = 0;
        loop {
            // The caller takes the order back if it finishes first.
            match ctl.state.compare_exchange(WORKER_WORK, WORKER_BUSY, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(WORKER_EXIT) => return,
                Err(_) => {}
            }
            if idle_spins < 2000 {
                core::hint::spin_loop();
                idle_spins += 1;
            } else {
                ctl.sleep();
            }
        }

        compute_triangles();
        let mut spins: u32 = 0;
        while FILL.load(Ordering::Acquire) == 0 {
            spins += 1;
            if spins < 2000 {
                core::hint::spin_loop();
            } else {
                syscall::yield_cpu();
            }
        }
        draw_bands(id);
        ctl.state.store(WORKER_IDLE, Ordering::Release);
    }
}

/// Run vertex programs until all triangles are known.
fn compute_triangles() {
    // SAFETY: as in `draw_bands`. A job owns its slots of the triangle lists.
    let pool = unsafe { (*core::ptr::addr_of!(POOL)).as_ref().unwrap() };
    let jobs = JOBS.load(Ordering::Relaxed) as usize;
    let tris = TRIS.load(Ordering::Relaxed) as usize;
    let mut exec: Option<crate::compiler::backend_sw::ShaderExec> = None;
    loop {
        let job = NEXT_JOB.fetch_add(1, Ordering::Relaxed) as usize;
        if job >= jobs {
            return;
        }
        for slot in job * JOB..((job + 1) * JOB).min(tris) {
            let batch = pool.tri_batch[slot];
            let sb = &pool.sub_batches[batch as usize];
            let Some(stage) = &sb.stage else { continue };
            let exec = exec.get_or_insert_with(|| crate::compiler::backend_sw::ShaderExec::new(0, 0));
            // SAFETY: see above, no other thread touches this slot now.
            let (tri, depth, mark) = unsafe {
                (
                    &mut *(core::ptr::addr_of!(pool.tri_buf[slot]) as *mut ScreenTri),
                    core::ptr::addr_of!(pool.tri_depth[slot]) as *mut f32,
                    core::ptr::addr_of!(pool.tri_batch[slot]) as *mut u8,
                )
            };
            match stage.triangle(slot - sb.tri_start as usize, &sb.uniforms, exec, tri) {
                Fate::Visible => unsafe { depth.write(nearest(tri)) },
                Fate::Gone => unsafe { mark.write(EMPTY) },
                Fate::Clip => {
                    let n = CLIPS.fetch_add(1, Ordering::Relaxed) as usize;
                    // Without room the caller finds it by looking at all.
                    if let Some(entry) = pool.clip_list.get(n) {
                        entry.store(slot as u32, Ordering::Relaxed);
                    }
                }
            }
        }
        JOBS_DONE.fetch_add(1, Ordering::Release);
    }
}

fn nearest(tri: &ScreenTri) -> f32 {
    tri.s0[2].min(tri.s1[2]).min(tri.s2[2])
}

/// Draw strips until nobody has to. All sub-batches of a strip run in their
/// order on one thread.
fn draw_bands(id: usize) {
    // SAFETY: nobody changes the pool while strips are drawn, except for the
    // list of a strip, which belongs to the thread that took it.
    let pool = unsafe { (*core::ptr::addr_of!(POOL)).as_ref().unwrap() };
    // Its registers take 8 KiB, too much to clear for every triangle.
    let mut exec = crate::compiler::backend_sw::ShaderExec::new(0, 0);
    loop {
        let band = NEXT_BAND.fetch_add(1, Ordering::Relaxed) as usize;
        if band >= BANDS {
            break;
        }
        let count = pool.band_counts[band];
        if count == 0 {
            continue;
        }
        let refs = unsafe {
            let list = core::ptr::addr_of!(pool.band_refs[band]) as *mut u16;
            core::slice::from_raw_parts_mut(list, count)
        };
        sort_band(pool, refs);
        let min_y = (band as u32 * pool.band_h) as i32;
        let max_y = min_y + pool.band_h as i32 - 1; // inclusive
        for &at in refs.iter() {
            let sb_idx = pool.tri_batch[at as usize];
            let sb = &pool.sub_batches[sb_idx as usize];
            let tri = &pool.tri_buf[at as usize];
            CURRENT_SUB_BATCH[id].store(sb_idx as u32, Ordering::Relaxed);
            if !pool.has_color && !sb.discards {
                rasterize_tri_depth_band(pool, sb, tri, min_y, max_y);
                continue;
            }
            match sb.fast_mode {
                1 => rasterize_tri_fast_band(pool, sb, tri, min_y, max_y),
                2 => rasterize_tri_terrain_band(pool, sb, tri, min_y, max_y),
                _ => rasterize_tri_band(pool, sb, tri, min_y, max_y, id, &mut exec),
            }
        }
    }
    CURRENT_SUB_BATCH[id].store(u32::MAX, Ordering::Relaxed);
}

/// Nearest triangles first, but only within one opaque sub-batch. State
/// changes such as blending or a sky without depth depend on their order.
fn sort_band(pool: &ThreadPool, refs: &mut [u16]) {
    let batch = |at: u16| pool.tri_batch[at as usize];
    let mut start = 0;
    while start < refs.len() {
        let current = batch(refs[start]);
        let end = start + refs[start..].iter().take_while(|&&at| batch(at) == current).count();
        let sb = &pool.sub_batches[current as usize];
        // Without a color only the nearest depth stays, in any order.
        if sb.depth_test && sb.depth_mask && !sb.blend_enabled && pool.has_color {
            refs[start..end].sort_unstable_by(|&a, &b| {
                pool.tri_depth[a as usize].total_cmp(&pool.tri_depth[b as usize])
            });
        }
        start = end;
    }
}

/// Check if thread pool is available and has workers.
pub fn pool_active() -> bool {
    unsafe { POOL.as_ref().map_or(false, |p| p.num_workers > 0) }
}

/// Determine optimal worker count based on available CPU cores.
fn optimal_worker_count() -> usize {
    let raw = syscall::cpu_count();
    let cpus = if raw == 0 || raw > 64 {
        1
    } else {
        raw as usize
    };
    let workers = cpus.saturating_sub(1).max(1).min(MAX_WORKERS);
    crate::serial_println!(
        "[libgl] thread_pool: raw cpu_count={}, workers={} (reserve=1)",
        raw,
        workers
    );
    workers
}

/// Ensure pool is initialized for the given framebuffer height.
/// AXE uses one Android GL thread and no native anyOS worker syscalls.
#[cfg(feature = "axe")]
pub fn ensure_pool(_fb_h: u32) {}

#[cfg(not(feature = "axe"))]
pub fn ensure_pool(fb_h: u32) {
    unsafe {
        if POOL.is_none() {
            let n = optimal_worker_count();
            crate::serial_println!("[libgl] thread_pool: spawning {} workers", n);
            if n > 0 {
                init_pool(n, fb_h);
            }
        } else {
            // Every change of the target flushes, so nothing is binned yet.
            let pool = POOL.as_mut().unwrap();
            if pool.sub_batch_count == 0 {
                pool.band_h = band_height(fb_h);
            }
        }
    }
}

/// Shut down all worker threads and free resources.
pub fn shutdown_pool() {
    unsafe {
        if let Some(pool) = POOL.as_mut() {
            let n = pool.num_workers;
            for i in 0..n {
                pool.workers[i].call(WORKER_EXIT);
            }
            syscall::sleep_us(2000);
            for i in 0..n {
                if WORKER_STACKS[i] != 0 {
                    syscall::munmap(WORKER_STACKS[i], WORKER_STACK_MAPPING_SIZE as u32);
                    WORKER_STACKS[i] = 0;
                }
                WORKER_TIDS[i] = 0;
            }
            pool.num_workers = 0;
            crate::serial_println!("[libgl] thread_pool: shut down {} workers", n);
        }
        POOL = None;
    }
}

// ── Frame-level batching API ─────────────────────────────────────────────

/// Append triangles from one draw call into the frame buffer.
/// Returns the number of triangles actually added.
pub fn append_tris(tris: &[ScreenTri]) -> usize {
    let pool = unsafe {
        match POOL.as_mut() {
            Some(p) => p,
            None => return 0,
        }
    };
    let avail = MAX_TRIS - pool.tri_count;
    let n = tris.len().min(avail);
    if n == 0 {
        return 0;
    }
    pool.tri_buf[pool.tri_count..pool.tri_count + n].copy_from_slice(&tris[..n]);
    pool.tri_count += n;
    n
}

pub fn remaining_tri_capacity() -> usize {
    unsafe {
        POOL.as_ref()
            .map_or(0, |p| MAX_TRIS.saturating_sub(p.tri_count))
    }
}

pub fn remaining_sub_batch_capacity() -> usize {
    unsafe {
        POOL.as_ref()
            .map_or(0, |p| MAX_SUB_BATCHES.saturating_sub(p.sub_batch_count))
    }
}

pub fn has_pending_work() -> bool {
    unsafe {
        POOL.as_ref()
            .map_or(false, |p| p.sub_batch_count > 0 && p.tri_count > 0)
    }
}

/// Begin a sub-batch for the current draw call's render state.
/// Call this BEFORE `append_tris`. Returns the tri_start index.
pub fn begin_sub_batch() -> Option<u32> {
    let pool = unsafe {
        match POOL.as_mut() {
            Some(p) => p,
            None => return None,
        }
    };
    if pool.sub_batch_count >= MAX_SUB_BATCHES {
        return None;
    }
    Some(pool.tri_count as u32)
}

/// Whether draw calls wait whose vertices are still in their buffers.
pub fn vertices_pending() -> bool {
    // SAFETY: only the drawing thread changes the pool.
    unsafe { (*core::ptr::addr_of!(POOL)).as_ref().is_some_and(|p| p.deferred > 0) }
}

/// Note an opaque draw call of `tris` triangles for the next flush.
#[allow(clippy::too_many_arguments)]
pub fn defer(
    ctx: &mut crate::state::GlContext,
    mut stage: Stage,
    mut tris: usize,
    fast: Option<&FastPathInfo>,
    fs_ir: *const crate::compiler::ir::Program,
    uniforms: &[[f32; 4]],
    num_varyings: usize,
    fs_jit: Option<crate::compiler::backend_jit::JitFn>,
) {
    let textures = ctx.bound_textures;
    while tris > 0 {
        // Leave room for what cutting adds.
        if remaining_sub_batch_capacity() == 0 || remaining_tri_capacity() <= MAX_CLIP {
            flush_frame(ctx);
        }
        // SAFETY: only the drawing thread changes the pool.
        let pool = unsafe { (*core::ptr::addr_of_mut!(POOL)).as_mut().unwrap() };
        let part = tris.min(MAX_TRIS - MAX_CLIP - pool.tri_count);
        let start = pool.tri_count;
        let batch = pool.sub_batch_count;
        fill_sub_batch(
            &mut pool.sub_batches[batch],
            (start as u32, (start + part) as u32),
            (true, ctx.depth_func, true),
            (false, ctx.blend_src_rgb, ctx.blend_dst_rgb),
            fast,
            fs_ir,
            uniforms,
            num_varyings,
            fs_jit,
            &textures,
        );
        pool.sub_batches[batch].stage = Some(stage);
        pool.tri_batch[start..start + part].fill(batch as u8);
        pool.sub_batch_count += 1;
        pool.tri_count += part;
        pool.deferred += 1;
        stage.first += part * 3;
        tris -= part;
    }
}

/// Finalize a sub-batch after appending triangles.
pub fn end_sub_batch(
    tri_start: u32,
    depth_test: bool,
    depth_func: u32,
    depth_mask: bool,
    blend_enabled: bool,
    blend_src: u32,
    blend_dst: u32,
    fast: Option<&FastPathInfo>,
    fs_ir: *const crate::compiler::ir::Program,
    uniforms: &[[f32; 4]],
    num_varyings: usize,
    fs_jit: Option<crate::compiler::backend_jit::JitFn>,
    bound_textures: &[u32; MAX_TEXTURE_UNITS],
) {
    let pool = unsafe {
        match POOL.as_mut() {
            Some(p) => p,
            None => return,
        }
    };
    let tri_end = pool.tri_count as u32;
    if tri_end <= tri_start {
        return;
    } // no triangles added
    if pool.sub_batch_count >= MAX_SUB_BATCHES {
        return;
    }

    let idx = pool.sub_batch_count;
    fill_sub_batch(
        &mut pool.sub_batches[idx],
        (tri_start, tri_end),
        (depth_test, depth_func, depth_mask),
        (blend_enabled, blend_src, blend_dst),
        fast,
        fs_ir,
        uniforms,
        num_varyings,
        fs_jit,
        bound_textures,
    );
    pool.sub_batch_count = idx + 1;
    for slot in tri_start as usize..tri_end as usize {
        pool.tri_batch[slot] = idx as u8;
        pool.tri_depth[slot] = nearest(&pool.tri_buf[slot]);
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_sub_batch(
    sb: &mut SubBatch,
    (tri_start, tri_end): (u32, u32),
    (depth_test, depth_func, depth_mask): (bool, u32, bool),
    (blend_enabled, blend_src, blend_dst): (bool, u32, u32),
    fast: Option<&FastPathInfo>,
    fs_ir: *const crate::compiler::ir::Program,
    uniforms: &[[f32; 4]],
    num_varyings: usize,
    fs_jit: Option<crate::compiler::backend_jit::JitFn>,
    bound_textures: &[u32; MAX_TEXTURE_UNITS],
) {
    sb.stage = None;
    sb.tri_start = tri_start;
    sb.tri_end = tri_end;
    sb.depth_test = depth_test;
    sb.depth_func = depth_func;
    sb.depth_mask = depth_mask;
    sb.blend_enabled = blend_enabled;
    sb.blend_src = blend_src;
    sb.blend_dst = blend_dst;
    sb.fs_ir_ptr = fs_ir;
    // SAFETY: the program belongs to the context and outlives the draw call.
    sb.discards = unsafe { &*fs_ir }.discards();
    let uni_len = uniforms.len().min(crate::rasterizer::MAX_UNIFORM_SLOTS);
    sb.uniforms_len = uni_len;
    for i in 0..uni_len {
        sb.uniforms[i] = uniforms[i];
    }
    for i in uni_len..crate::rasterizer::MAX_UNIFORM_SLOTS {
        sb.uniforms[i] = [0.0; 4];
    }
    sb.num_varyings = num_varyings;
    sb.fs_jit = fs_jit;
    sb.bound_textures = *bound_textures;

    sb.use_fast_path = false;
    sb.fast_mode = 0;
    if let Some(fast) = fast {
        match fast {
            FastPathInfo::Simple {
                tex,
                mat_r,
                mat_g,
                mat_b,
            } => {
                sb.use_fast_path = true;
                sb.fast_mode = 1;
                sb.fast_tex_data = tex.data;
                sb.fast_tex_w = tex.width;
                sb.fast_tex_h = tex.height;
                sb.fast_tex_len = tex.len;
                sb.fast_mat_r = *mat_r;
                sb.fast_mat_g = *mat_g;
                sb.fast_mat_b = *mat_b;
            }
            FastPathInfo::Terrain(material) => {
                sb.use_fast_path = true;
                sb.fast_mode = 2;
                sb.terrain = *material;
            }
        }
    }
}

/// Put the triangles into the lists of all strips they touch.
fn bin(pool: &mut ThreadPool) {
    pool.band_counts = [0; BANDS];
    for slot in 0..pool.tri_count {
        if pool.tri_batch[slot] == EMPTY {
            continue;
        }
        let tri = &pool.tri_buf[slot];
        let min_y = min3(tri.s0[1], tri.s1[1], tri.s2[1]).max(0.0) as u32;
        let max_y = crate::rasterizer::math::ceil(max3(tri.s0[1], tri.s1[1], tri.s2[1])) as i32;
        if max_y < 0 {
            continue;
        }
        let first = (min_y / pool.band_h) as usize;
        let last = ((max_y as u32 / pool.band_h) as usize).min(BANDS - 1);
        for band in first..=last {
            // Every triangle comes once, so a list cannot overflow.
            let count = pool.band_counts[band];
            pool.band_refs[band][count] = slot as u16;
            pool.band_counts[band] = count + 1;
        }
    }
}

/// Cut the triangles that reach behind the camera. Returns what does not fit.
fn clip(pool: &mut ThreadPool) -> alloc::vec::Vec<(u8, ScreenTri)> {
    let found = CLIPS.load(Ordering::Relaxed) as usize;
    let mut rest = alloc::vec::Vec::new();
    if found == 0 {
        return rest;
    }
    let mut slots: alloc::vec::Vec<usize> = if found <= MAX_CLIP {
        pool.clip_list[..found].iter().map(|s| s.load(Ordering::Relaxed) as usize).collect()
    } else {
        // Too many to note. The ones to cut have no place on the screen yet.
        (0..pool.tri_count).filter(|&slot| pool.tri_batch[slot] != EMPTY && needs_clip(&pool.tri_buf[slot])).collect()
    };
    slots.sort_unstable();
    for slot in slots {
        let batch = pool.tri_batch[slot];
        let Some(stage) = pool.sub_batches[batch as usize].stage else { continue };
        let tri = pool.tri_buf[slot];
        let mut free = Some(slot);
        pool.tri_batch[slot] = EMPTY;
        for part in crate::rasterizer::clipper::clip_triangle(&[tri.v0, tri.v1, tri.v2]).chunks_exact(3) {
            let mut piece = ScreenTri { v0: part[0], v1: part[1], v2: part[2], ..tri };
            if stage.place(&mut piece) != Fate::Visible {
                continue;
            }
            let at = free.take().or_else(|| {
                let at = pool.tri_count;
                (at < MAX_TRIS).then(|| {
                    pool.tri_count += 1;
                    at
                })
            });
            match at {
                Some(at) => {
                    pool.tri_depth[at] = nearest(&piece);
                    pool.tri_batch[at] = batch;
                    pool.tri_buf[at] = piece;
                }
                None => rest.push((batch, piece)),
            }
        }
    }
    rest
}

fn needs_clip(tri: &ScreenTri) -> bool {
    [&tri.v0, &tri.v1, &tri.v2].iter().any(|v| {
        let [x, y, z, w] = v.position;
        !(w > 1e-5 && x.abs() <= crate::geometry::GUARD * w && y.abs() <= crate::geometry::GUARD * w && z.abs() <= w)
    })
}

/// Flush all accumulated sub-batches: wake workers, wait for completion, reset.
/// Called from `gl_swap_buffers`.
pub fn flush_frame(ctx: &mut crate::state::GlContext) {
    let pool = unsafe {
        match POOL.as_mut() {
            Some(p) => p,
            None => return,
        }
    };
    let n = pool.num_workers;
    if n == 0 || pool.sub_batch_count == 0 {
        pool.tri_count = 0;
        pool.sub_batch_count = 0;
        return;
    }

    let Some(target) = crate::framebuffer::current_target(ctx) else {
        pool.tri_count = 0;
        pool.sub_batch_count = 0;
        return;
    };

    // Set framebuffer pointers for this frame
    pool.color_ptr = target.color_ptr;
    pool.depth_ptr = target.depth_ptr;
    pool.fb_w = target.width;
    pool.fb_h = target.height;
    pool.has_color = target.has_color;
    pool.has_depth = target.has_depth;
    unsafe {
        crate::TEX_STORE_PTR = &ctx.textures as *const _;
    }

    static mut FLUSH_DBG: u32 = 0;
    if unsafe { FLUSH_DBG } < 5 {
        unsafe {
            FLUSH_DBG += 1;
        }
        crate::serial_println!(
            "[libgl] flush_frame: {} sub-batches, {} tris, {} workers",
            pool.sub_batch_count,
            pool.tri_count,
            n
        );
    }

    for counter in [&NEXT_JOB, &JOBS_DONE, &CLIPS, &FILL, &NEXT_BAND] {
        counter.store(0, Ordering::Relaxed);
    }
    let jobs = if pool.deferred > 0 { pool.tri_count.div_ceil(JOB) as u32 } else { 0 };
    JOBS.store(jobs, Ordering::Relaxed);
    TRIS.store(pool.tri_count as u32, Ordering::Relaxed);
    for worker in &pool.workers[..n] {
        worker.call(WORKER_WORK);
    }
    let mut rest = alloc::vec::Vec::new();
    if jobs > 0 {
        compute_triangles();
        let mut spins: u32 = 0;
        while JOBS_DONE.load(Ordering::Acquire) < jobs {
            spins += 1;
            if spins < 2000 {
                core::hint::spin_loop();
            } else {
                syscall::yield_cpu();
            }
        }
        rest = clip(pool);
    }
    bin(pool);
    FILL.store(1, Ordering::Release);
    draw_bands(CALLER);
    for worker in &pool.workers[..n] {
        // One that is still asleep has nothing left to do.
        if worker.state.compare_exchange(WORKER_WORK, WORKER_IDLE, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            continue;
        }
        let mut wait_spins: u32 = 0;
        while worker.state.load(Ordering::Acquire) == WORKER_BUSY {
            if wait_spins < 100 {
                core::hint::spin_loop();
            } else {
                syscall::yield_cpu();
            }
            wait_spins += 1;
        }
    }

    // Only opaque draw calls leave a rest, so it may come last.
    for part in rest.chunks(MAX_TRIS) {
        for (slot, (batch, tri)) in part.iter().enumerate() {
            pool.tri_batch[slot] = *batch;
            pool.tri_depth[slot] = nearest(tri);
            pool.tri_buf[slot] = *tri;
        }
        pool.tri_count = part.len();
        bin(pool);
        NEXT_BAND.store(0, Ordering::Relaxed);
        draw_bands(CALLER);
    }

    // Reset for next frame
    pool.deferred = 0;
    pool.tri_count = 0;
    pool.sub_batch_count = 0;
    pool.band_counts = [0; BANDS];
}

/// Get mutable ref to the triangle buffer for direct filling.
pub fn tri_buffer_slice(start: usize, count: usize) -> Option<&'static mut [ScreenTri]> {
    let pool = unsafe { POOL.as_mut()? };
    let end = start + count;
    if end > MAX_TRIS {
        return None;
    }
    Some(&mut pool.tri_buf[start..end])
}

/// Current triangle count.
pub fn tri_count() -> usize {
    unsafe { POOL.as_ref().map_or(0, |p| p.tri_count) }
}

/// Add to triangle count (after direct buffer fill).
pub fn advance_tri_count(n: usize) {
    unsafe {
        if let Some(p) = POOL.as_mut() {
            p.tri_count = (p.tri_count + n).min(MAX_TRIS);
        }
    }
}

/// Maximum triangles the buffer can hold.
pub fn max_tris() -> usize {
    MAX_TRIS
}

// ── Band-restricted rasterization ──────────────────────────────────────────

use crate::rasterizer::fragment;
use crate::rasterizer::raster::{self, edge_fn, fast_rcp, max3, min3};
use crate::rasterizer::MAX_VARYINGS;
use crate::simd::Vec4;

#[inline(always)]
fn worker_tex_sample(worker_id: usize, unit: u32, u: f32, v: f32) -> [f32; 4] {
    unsafe {
        let pool = match POOL.as_ref() {
            Some(pool) => pool,
            None => return [1.0, 1.0, 1.0, 1.0],
        };
        let sb_idx = CURRENT_SUB_BATCH[worker_id].load(Ordering::Relaxed);
        if sb_idx == u32::MAX {
            return [1.0, 1.0, 1.0, 1.0];
        }
        let sb = &pool.sub_batches[sb_idx as usize];
        let unit_idx = unit as usize;
        if unit_idx >= MAX_TEXTURE_UNITS {
            return [1.0, 1.0, 1.0, 1.0];
        }
        let tex_id = sb.bound_textures[unit_idx];
        if tex_id == 0 || crate::TEX_STORE_PTR.is_null() {
            return [1.0, 1.0, 1.0, 1.0];
        }
        match (*crate::TEX_STORE_PTR).get(tex_id) {
            Some(tex) => tex.sample(u, v),
            None => [1.0, 1.0, 1.0, 1.0],
        }
    }
}

fn worker_tex_sample_0(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(0, unit, u, v)
}
fn worker_tex_sample_1(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(1, unit, u, v)
}
fn worker_tex_sample_2(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(2, unit, u, v)
}
fn worker_tex_sample_3(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(3, unit, u, v)
}
fn worker_tex_sample_4(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(4, unit, u, v)
}
fn worker_tex_sample_5(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(5, unit, u, v)
}
fn worker_tex_sample_6(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(6, unit, u, v)
}
fn caller_tex_sample(unit: u32, u: f32, v: f32) -> [f32; 4] {
    worker_tex_sample(CALLER, unit, u, v)
}

static WORKER_TEX_SAMPLE_FNS: [fn(u32, f32, f32) -> [f32; 4]; MAX_WORKERS + 1] = [
    worker_tex_sample_0,
    worker_tex_sample_1,
    worker_tex_sample_2,
    worker_tex_sample_3,
    worker_tex_sample_4,
    worker_tex_sample_5,
    worker_tex_sample_6,
    caller_tex_sample,
];

/// Only the depth of a triangle, for shadow maps. The nearest wins.
fn rasterize_tri_depth_band(pool: &ThreadPool, sb: &SubBatch, tri: &ScreenTri, band_min_y: i32, band_max_y: i32) {
    if !pool.has_depth || !sb.depth_test || !sb.depth_mask {
        return;
    }
    let (s0, s1, s2) = (&tri.s0, &tri.s1, &tri.s2);
    let area = edge_fn(s0, s1, s2);
    if area.abs() < 1e-6 {
        return;
    }
    let ceil = crate::rasterizer::math::ceil;
    let min_x = min3(s0[0], s1[0], s2[0]).max(0.0) as i32;
    let max_x = (ceil(max3(s0[0], s1[0], s2[0])) as i32).min(pool.fb_w as i32 - 1);
    let min_y = (min3(s0[1], s1[1], s2[1]).max(0.0) as i32).max(band_min_y);
    let max_y = (ceil(max3(s0[1], s1[1], s2[1])) as i32).min(pool.fb_h as i32 - 1).min(band_max_y);
    // Weights rise by these steps to the right and downwards.
    let k = 1.0 / area;
    let edges = [(s1, s2), (s2, s0), (s0, s1)].map(|(a, b)| {
        let (dx, dy) = ((a[1] - b[1]) * k, (b[0] - a[0]) * k);
        let at = |x: f32, y: f32| (x - a[0]) * dx + (y - a[1]) * dy;
        (dx, dy, at(min_x as f32 + 0.5, min_y as f32 + 0.5))
    });
    let z = [s0[2], s1[2], s2[2]];
    let mix = |part: [f32; 3]| part[0] * z[0] + part[1] * z[1] + part[2] * z[2];
    let z_step = mix(edges.map(|e| e.0));
    for py in min_y..=max_y {
        let down = (py - min_y) as f32;
        let row = edges.map(|e| e.2 + e.1 * down);
        // The span where all three weights are positive.
        let (mut left, mut right) = (0.0f32, (max_x - min_x) as f32);
        for (e, w) in edges.iter().zip(row) {
            if e.0 > 1e-12 {
                left = left.max(-w / e.0);
            } else if e.0 < -1e-12 {
                right = right.min(-w / e.0);
            } else if w < 0.0 {
                right = -1.0;
            }
        }
        if left > right {
            continue;
        }
        let (left, right) = (ceil(left) as i32, right as i32);
        if left > right {
            continue;
        }
        let z_row = mix(row);
        let start = py as usize * pool.fb_w as usize + (min_x + left) as usize;
        // SAFETY: the span lies inside the target, and the strip belongs to
        // this thread alone.
        let line = unsafe { core::slice::from_raw_parts_mut(pool.depth_ptr.add(start), (right - left + 1) as usize) };
        for (i, cell) in line.iter_mut().enumerate() {
            let depth = z_row + z_step * (left + i as i32) as f32;
            if fragment::depth_test(depth, *cell, sb.depth_func) {
                *cell = depth;
            }
        }
    }
}

/// Rasterize one triangle in fast path, restricted to [band_min_y, band_max_y].
fn rasterize_tri_fast_band(
    pool: &ThreadPool,
    sb: &SubBatch,
    tri: &ScreenTri,
    band_min_y: i32,
    band_max_y: i32,
) {
    let s0 = &tri.s0;
    let s1 = &tri.s1;
    let s2 = &tri.s2;
    let fb_w = pool.fb_w as i32;
    let fb_h = pool.fb_h as i32;

    let min_x = min3(s0[0], s1[0], s2[0]).max(0.0) as i32;
    let max_x = (crate::rasterizer::math::ceil(max3(s0[0], s1[0], s2[0])) as i32).min(fb_w - 1);
    let min_y = (min3(s0[1], s1[1], s2[1]).max(0.0) as i32).max(band_min_y);
    let max_y = (crate::rasterizer::math::ceil(max3(s0[1], s1[1], s2[1])) as i32)
        .min(fb_h - 1)
        .min(band_max_y);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let area = edge_fn(s0, s1, s2);
    if area.abs() < 1e-6 {
        return;
    }
    let inv_area = 1.0 / area.abs();

    let w0_clip = tri.v0.position[3];
    let w1_clip = tri.v1.position[3];
    let w2_clip = tri.v2.position[3];
    if w0_clip.abs() < 1e-6 || w1_clip.abs() < 1e-6 || w2_clip.abs() < 1e-6 {
        return;
    }

    let inv_w0c = 1.0 / w0_clip;
    let inv_w1c = 1.0 / w1_clip;
    let inv_w2c = 1.0 / w2_clip;

    let v0_lit = [
        tri.v0.varyings[0][0] * inv_w0c,
        tri.v0.varyings[0][1] * inv_w0c,
        tri.v0.varyings[0][2] * inv_w0c,
    ];
    let v1_lit = [
        tri.v1.varyings[0][0] * inv_w1c,
        tri.v1.varyings[0][1] * inv_w1c,
        tri.v1.varyings[0][2] * inv_w1c,
    ];
    let v2_lit = [
        tri.v2.varyings[0][0] * inv_w2c,
        tri.v2.varyings[0][1] * inv_w2c,
        tri.v2.varyings[0][2] * inv_w2c,
    ];

    let v0_uv = [
        tri.v0.varyings[1][0] * inv_w0c,
        tri.v0.varyings[1][1] * inv_w0c,
    ];
    let v1_uv = [
        tri.v1.varyings[1][0] * inv_w1c,
        tri.v1.varyings[1][1] * inv_w1c,
    ];
    let v2_uv = [
        tri.v2.varyings[1][0] * inv_w2c,
        tri.v2.varyings[1][1] * inv_w2c,
    ];

    let z0 = s0[2];
    let z1 = s1[2];
    let z2 = s2[2];
    let fb_width = pool.fb_w;

    let tex_data = sb.fast_tex_data;
    let tex_w = sb.fast_tex_w;
    let tex_h = sb.fast_tex_h;
    let tex_w_f = tex_w as f32;
    let tex_h_f = tex_h as f32;
    let tex_w_max = (tex_w - 1) as i32;
    let tex_h_max = (tex_h - 1) as i32;
    let mat_r = sb.fast_mat_r;
    let mat_g = sb.fast_mat_g;
    let mat_b = sb.fast_mat_b;

    let mut a12 = s1[1] - s2[1];
    let mut b12 = s2[0] - s1[0];
    let mut a20 = s2[1] - s0[1];
    let mut b20 = s0[0] - s2[0];
    let mut a01 = s0[1] - s1[1];
    let mut b01 = s1[0] - s0[0];

    let p0x = min_x as f32 + 0.5;
    let p0y = min_y as f32 + 0.5;
    let mut w0_row = (s2[0] - s1[0]) * (p0y - s1[1]) - (s2[1] - s1[1]) * (p0x - s1[0]);
    let mut w1_row = (s0[0] - s2[0]) * (p0y - s2[1]) - (s0[1] - s2[1]) * (p0x - s2[0]);
    let mut w2_row = (s1[0] - s0[0]) * (p0y - s0[1]) - (s1[1] - s0[1]) * (p0x - s0[0]);

    if area < 0.0 {
        w0_row = -w0_row;
        w1_row = -w1_row;
        w2_row = -w2_row;
        a12 = -a12;
        b12 = -b12;
        a20 = -a20;
        b20 = -b20;
        a01 = -a01;
        b01 = -b01;
    }

    let depth_test = sb.depth_test;
    let depth_func = sb.depth_func;
    let depth_mask = sb.depth_mask;

    for py in min_y..=max_y {
        let mut span_left = min_x;
        let mut span_right = max_x;
        let mut empty = false;

        macro_rules! edge_clip {
            ($w:expr, $a:expr) => {
                if !empty {
                    let w_val: f32 = $w;
                    let a_val: f32 = $a;
                    if a_val > 1e-8 {
                        if w_val < 0.0 {
                            let x = min_x + crate::rasterizer::math::ceil((-w_val) / a_val) as i32;
                            if x > span_left {
                                span_left = x;
                            }
                        }
                    } else if a_val < -1e-8 {
                        if w_val < 0.0 {
                            empty = true;
                        } else {
                            let x = min_x + (w_val / (-a_val)) as i32;
                            if x < span_right {
                                span_right = x;
                            }
                        }
                    } else if w_val < -1e-8 {
                        empty = true;
                    }
                }
            };
        }

        edge_clip!(w0_row, a12);
        edge_clip!(w1_row, a20);
        edge_clip!(w2_row, a01);

        if !empty && span_left <= span_right {
            let dx = (span_left - min_x) as f32;
            let mut w0 = w0_row + a12 * dx;
            let mut w1 = w1_row + a20 * dx;
            let mut w2 = w2_row + a01 * dx;
            let row_base = py as u32 * fb_width;

            for px in span_left..=span_right {
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let bary0 = w0 * inv_area;
                    let bary1 = w1 * inv_area;
                    let bary2 = w2 * inv_area;

                    let depth = bary0 * z0 + bary1 * z1 + bary2 * z2;
                    let fb_idx = (row_base + px as u32) as usize;

                    if depth_test {
                        let cur = if pool.has_depth {
                            unsafe { *pool.depth_ptr.add(fb_idx) }
                        } else {
                            1.0
                        };
                        if !fragment::depth_test(depth, cur, depth_func) {
                            w0 += a12;
                            w1 += a20;
                            w2 += a01;
                            continue;
                        }
                    }

                    let inv_w = bary0 * inv_w0c + bary1 * inv_w1c + bary2 * inv_w2c;
                    let corr = fast_rcp(inv_w);

                    let lit_r = (bary0 * v0_lit[0] + bary1 * v1_lit[0] + bary2 * v2_lit[0]) * corr;
                    let lit_g = (bary0 * v0_lit[1] + bary1 * v1_lit[1] + bary2 * v2_lit[1]) * corr;
                    let lit_b = (bary0 * v0_lit[2] + bary1 * v1_lit[2] + bary2 * v2_lit[2]) * corr;

                    let u_raw = (bary0 * v0_uv[0] + bary1 * v1_uv[0] + bary2 * v2_uv[0]) * corr;
                    let v_raw = (bary0 * v0_uv[1] + bary1 * v1_uv[1] + bary2 * v2_uv[1]) * corr;

                    let u_f = u_raw - (u_raw as i32) as f32;
                    let u_w = if u_f < 0.0 { u_f + 1.0 } else { u_f };
                    let v_f = v_raw - (v_raw as i32) as f32;
                    let v_w = if v_f < 0.0 { v_f + 1.0 } else { v_f };

                    let tx = ((u_w * tex_w_f) as i32).min(tex_w_max).max(0) as u32;
                    let ty = ((v_w * tex_h_f) as i32).min(tex_h_max).max(0) as u32;
                    let texel = unsafe { *tex_data.add((ty * tex_w + tx) as usize) };

                    let tex_r = ((texel >> 16) & 0xFF) as f32;
                    let tex_g = ((texel >> 8) & 0xFF) as f32;
                    let tex_b = (texel & 0xFF) as f32;

                    let r = (lit_r * tex_r * mat_r).min(255.0).max(0.0) as u32;
                    let g = (lit_g * tex_g * mat_g).min(255.0).max(0.0) as u32;
                    let b = (lit_b * tex_b * mat_b).min(255.0).max(0.0) as u32;

                    let color = 0xFF000000 | (r << 16) | (g << 8) | b;

                    unsafe {
                        if depth_mask && pool.has_depth {
                            *pool.depth_ptr.add(fb_idx) = depth;
                        }
                        if pool.has_color {
                            *pool.color_ptr.add(fb_idx) = color;
                        }
                    }
                }
                w0 += a12;
                w1 += a20;
                w2 += a01;
            }
        }
        w0_row += b12;
        w1_row += b20;
        w2_row += b01;
    }
}

fn rasterize_tri_terrain_band(
    pool: &ThreadPool,
    sb: &SubBatch,
    tri: &ScreenTri,
    band_min_y: i32,
    band_max_y: i32,
) {
    let s0 = &tri.s0;
    let s1 = &tri.s1;
    let s2 = &tri.s2;
    let fb_w = pool.fb_w as i32;
    let fb_h = pool.fb_h as i32;

    let min_x = min3(s0[0], s1[0], s2[0]).max(0.0) as i32;
    let max_x = (crate::rasterizer::math::ceil(max3(s0[0], s1[0], s2[0])) as i32).min(fb_w - 1);
    let min_y = (min3(s0[1], s1[1], s2[1]).max(0.0) as i32).max(band_min_y);
    let max_y = (crate::rasterizer::math::ceil(max3(s0[1], s1[1], s2[1])) as i32)
        .min(fb_h - 1)
        .min(band_max_y);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let area = edge_fn(s0, s1, s2);
    if area.abs() < 1e-6 {
        return;
    }
    let inv_area = 1.0 / area.abs();

    let v0 = &tri.v0;
    let v1 = &tri.v1;
    let v2 = &tri.v2;
    let w0_clip = v0.position[3];
    let w1_clip = v1.position[3];
    let w2_clip = v2.position[3];
    if w0_clip.abs() < 1e-6 || w1_clip.abs() < 1e-6 || w2_clip.abs() < 1e-6 {
        return;
    }

    let inv_w0c = 1.0 / w0_clip;
    let inv_w1c = 1.0 / w1_clip;
    let inv_w2c = 1.0 / w2_clip;
    let z0 = s0[2];
    let z1 = s1[2];
    let z2 = s2[2];
    let fb_width = pool.fb_w;
    // The store is immutable until all bands finish the frame.
    let Some(store) = (unsafe { crate::TEX_STORE_PTR.as_ref() }) else { return };
    let material = &sb.terrain;
    let maps = material.textures.map(|id| store.get(id));
    let vertices = [&v0.varyings, &v1.varyings, &v2.varyings];
    let sample = |unit: usize, u, v| {
        maps[unit].map_or([1.0; 4], |tex| tex.sample(u, v))
    };

    let mut a12 = s1[1] - s2[1];
    let mut b12 = s2[0] - s1[0];
    let mut a20 = s2[1] - s0[1];
    let mut b20 = s0[0] - s2[0];
    let mut a01 = s0[1] - s1[1];
    let mut b01 = s1[0] - s0[0];

    let p0x = min_x as f32 + 0.5;
    let p0y = min_y as f32 + 0.5;
    let mut w0_row = (s2[0] - s1[0]) * (p0y - s1[1]) - (s2[1] - s1[1]) * (p0x - s1[0]);
    let mut w1_row = (s0[0] - s2[0]) * (p0y - s2[1]) - (s0[1] - s2[1]) * (p0x - s2[0]);
    let mut w2_row = (s1[0] - s0[0]) * (p0y - s0[1]) - (s1[1] - s0[1]) * (p0x - s0[0]);

    if area < 0.0 {
        w0_row = -w0_row;
        w1_row = -w1_row;
        w2_row = -w2_row;
        a12 = -a12;
        b12 = -b12;
        a20 = -a20;
        b20 = -b20;
        a01 = -a01;
        b01 = -b01;
    }

    for py in min_y..=max_y {
        let mut span_left = min_x;
        let mut span_right = max_x;
        let mut empty = false;

        macro_rules! edge_clip {
            ($w:expr, $a:expr) => {
                if !empty {
                    let w_val: f32 = $w;
                    let a_val: f32 = $a;
                    if a_val > 1e-8 {
                        if w_val < 0.0 {
                            let x = min_x + crate::rasterizer::math::ceil((-w_val) / a_val) as i32;
                            if x > span_left {
                                span_left = x;
                            }
                        }
                    } else if a_val < -1e-8 {
                        if w_val < 0.0 {
                            empty = true;
                        } else {
                            let x = min_x + (w_val / (-a_val)) as i32;
                            if x < span_right {
                                span_right = x;
                            }
                        }
                    } else if w_val < -1e-8 {
                        empty = true;
                    }
                }
            };
        }

        edge_clip!(w0_row, a12);
        edge_clip!(w1_row, a20);
        edge_clip!(w2_row, a01);

        if !empty && span_left <= span_right {
            let dx = (span_left - min_x) as f32;
            let mut w0 = w0_row + a12 * dx;
            let mut w1 = w1_row + a20 * dx;
            let mut w2 = w2_row + a01 * dx;
            let row_base = py as u32 * fb_width;

            for px in span_left..=span_right {
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let bary0 = w0 * inv_area;
                    let bary1 = w1 * inv_area;
                    let bary2 = w2 * inv_area;
                    let depth = bary0 * z0 + bary1 * z1 + bary2 * z2;
                    let fb_idx = (row_base + px as u32) as usize;

                    if sb.depth_test {
                        let cur = if pool.has_depth {
                            unsafe { *pool.depth_ptr.add(fb_idx) }
                        } else {
                            1.0
                        };
                        if !fragment::depth_test(depth, cur, sb.depth_func) {
                            w0 += a12;
                            w1 += a20;
                            w2 += a01;
                            continue;
                        }
                    }

                    let inv_w = bary0 * inv_w0c + bary1 * inv_w1c + bary2 * inv_w2c;
                    let corr = fast_rcp(inv_w);
                    let color = material.shade(
                        vertices,
                        [bary0 * inv_w0c * corr, bary1 * inv_w1c * corr, bary2 * inv_w2c * corr],
                        sample,
                    );

                    unsafe {
                        if sb.depth_mask && pool.has_depth {
                            *pool.depth_ptr.add(fb_idx) = depth;
                        }
                        if pool.has_color {
                            *pool.color_ptr.add(fb_idx) = color;
                        }
                    }
                }
                w0 += a12;
                w1 += a20;
                w2 += a01;
            }
        }
        w0_row += b12;
        w1_row += b20;
        w2_row += b01;
    }
}

/// Rasterize one triangle in general path, restricted to [band_min_y, band_max_y].
fn rasterize_tri_band(
    pool: &ThreadPool,
    sb: &SubBatch,
    tri: &ScreenTri,
    band_min_y: i32,
    band_max_y: i32,
    _worker_id: usize,
    fs_exec: &mut crate::compiler::backend_sw::ShaderExec,
) {
    let s0 = &tri.s0;
    let s1 = &tri.s1;
    let s2 = &tri.s2;
    let fb_w = pool.fb_w as i32;
    let fb_h = pool.fb_h as i32;

    let min_x = min3(s0[0], s1[0], s2[0]).max(0.0) as i32;
    let max_x = (crate::rasterizer::math::ceil(max3(s0[0], s1[0], s2[0])) as i32).min(fb_w - 1);
    let min_y = (min3(s0[1], s1[1], s2[1]).max(0.0) as i32).max(band_min_y);
    let max_y = (crate::rasterizer::math::ceil(max3(s0[1], s1[1], s2[1])) as i32)
        .min(fb_h - 1)
        .min(band_max_y);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let area = edge_fn(s0, s1, s2);
    if area.abs() < 1e-6 {
        return;
    }
    let inv_area = 1.0 / area.abs();

    let v0 = &tri.v0;
    let v1 = &tri.v1;
    let v2 = &tri.v2;

    let w0_clip = v0.position[3];
    let w1_clip = v1.position[3];
    let w2_clip = v2.position[3];
    if w0_clip.abs() < 1e-6 || w1_clip.abs() < 1e-6 || w2_clip.abs() < 1e-6 {
        return;
    }

    let inv_w0c = 1.0 / w0_clip;
    let inv_w1c = 1.0 / w1_clip;
    let inv_w2c = 1.0 / w2_clip;

    let nv = sb.num_varyings.min(MAX_VARYINGS);
    let mut v0_persp = [[0.0f32; 4]; MAX_VARYINGS];
    let mut v1_persp = [[0.0f32; 4]; MAX_VARYINGS];
    let mut v2_persp = [[0.0f32; 4]; MAX_VARYINGS];
    for vi in 0..nv {
        let iw0 = Vec4::splat(inv_w0c);
        let iw1 = Vec4::splat(inv_w1c);
        let iw2 = Vec4::splat(inv_w2c);
        Vec4::load(&v0.varyings[vi])
            .mul(iw0)
            .store(&mut v0_persp[vi]);
        Vec4::load(&v1.varyings[vi])
            .mul(iw1)
            .store(&mut v1_persp[vi]);
        Vec4::load(&v2.varyings[vi])
            .mul(iw2)
            .store(&mut v2_persp[vi]);
    }

    let z0 = s0[2];
    let z1 = s1[2];
    let z2 = s2[2];
    let fb_width = pool.fb_w;
    let tex_sample_fn = WORKER_TEX_SAMPLE_FNS[_worker_id];
    let tex_sample_addr = tex_sample_fn as usize;

    let mut a12 = s1[1] - s2[1];
    let mut b12 = s2[0] - s1[0];
    let mut a20 = s2[1] - s0[1];
    let mut b20 = s0[0] - s2[0];
    let mut a01 = s0[1] - s1[1];
    let mut b01 = s1[0] - s0[0];

    let p0x = min_x as f32 + 0.5;
    let p0y = min_y as f32 + 0.5;
    let mut w0_row = (s2[0] - s1[0]) * (p0y - s1[1]) - (s2[1] - s1[1]) * (p0x - s1[0]);
    let mut w1_row = (s0[0] - s2[0]) * (p0y - s2[1]) - (s0[1] - s2[1]) * (p0x - s2[0]);
    let mut w2_row = (s1[0] - s0[0]) * (p0y - s0[1]) - (s1[1] - s0[1]) * (p0x - s0[0]);

    if area < 0.0 {
        w0_row = -w0_row;
        w1_row = -w1_row;
        w2_row = -w2_row;
        a12 = -a12;
        b12 = -b12;
        a20 = -a20;
        b20 = -b20;
        a01 = -a01;
        b01 = -b01;
    }

    let depth_test_enabled = sb.depth_test;
    let depth_func = sb.depth_func;
    let depth_mask = sb.depth_mask;
    let blend_enabled = sb.blend_enabled;
    let blend_src = sb.blend_src;
    let blend_dst = sb.blend_dst;

    let uniforms = &sb.uniforms[..sb.uniforms_len];
    let fs_ir = unsafe { &*sb.fs_ir_ptr };
    let fs_jit = sb.fs_jit;

    fs_exec.num_varyings = nv;
    let mut varying_buf = [[0.0f32; 4]; MAX_VARYINGS];

    for py in min_y..=max_y {
        let mut span_left = min_x;
        let mut span_right = max_x;
        let mut empty = false;

        macro_rules! edge_clip {
            ($w:expr, $a:expr) => {
                if !empty {
                    let w_val: f32 = $w;
                    let a_val: f32 = $a;
                    if a_val > 1e-8 {
                        if w_val < 0.0 {
                            let x = min_x + crate::rasterizer::math::ceil((-w_val) / a_val) as i32;
                            if x > span_left {
                                span_left = x;
                            }
                        }
                    } else if a_val < -1e-8 {
                        if w_val < 0.0 {
                            empty = true;
                        } else {
                            let x = min_x + (w_val / (-a_val)) as i32;
                            if x < span_right {
                                span_right = x;
                            }
                        }
                    } else if w_val < -1e-8 {
                        empty = true;
                    }
                }
            };
        }

        edge_clip!(w0_row, a12);
        edge_clip!(w1_row, a20);
        edge_clip!(w2_row, a01);

        if !empty && span_left <= span_right {
            let dx = (span_left - min_x) as f32;
            let mut w0 = w0_row + a12 * dx;
            let mut w1 = w1_row + a20 * dx;
            let mut w2 = w2_row + a01 * dx;
            let row_base = py as u32 * fb_width;

            for px in span_left..=span_right {
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let bary0 = w0 * inv_area;
                    let bary1 = w1 * inv_area;
                    let bary2 = w2 * inv_area;

                    let depth = bary0 * z0 + bary1 * z1 + bary2 * z2;
                    let fb_idx = (row_base + px as u32) as usize;

                    if depth_test_enabled {
                        let cur = if pool.has_depth {
                            unsafe { *pool.depth_ptr.add(fb_idx) }
                        } else {
                            1.0
                        };
                        if !fragment::depth_test(depth, cur, depth_func) {
                            w0 += a12;
                            w1 += a20;
                            w2 += a01;
                            continue;
                        }
                    }

                    let inv_w = bary0 * inv_w0c + bary1 * inv_w1c + bary2 * inv_w2c;
                    if inv_w.abs() < 1e-10 {
                        w0 += a12;
                        w1 += a20;
                        w2 += a01;
                        continue;
                    }
                    let corr = fast_rcp(inv_w);

                    let b0v = Vec4::splat(bary0);
                    let b1v = Vec4::splat(bary1);
                    let b2v = Vec4::splat(bary2);
                    let corr_v = Vec4::splat(corr);

                    for vi in 0..nv {
                        b0v.mul(Vec4::load(&v0_persp[vi]))
                            .add(b1v.mul(Vec4::load(&v1_persp[vi])))
                            .add(b2v.mul(Vec4::load(&v2_persp[vi])))
                            .mul(corr_v)
                            .store(&mut varying_buf[vi]);
                    }

                    fs_exec.frag_color = [0.0, 0.0, 0.0, 1.0];
                    fs_exec.discarded = false;
                    if let Some(jit) = fs_jit {
                        let mut jit_ctx = crate::compiler::backend_jit::JitContext {
                            regs: fs_exec.regs.as_mut_ptr() as *mut f32,
                            uniforms: uniforms.as_ptr() as *const f32,
                            attributes: core::ptr::null(),
                            varyings_in: varying_buf.as_ptr() as *const f32,
                            varyings_out: core::ptr::null_mut(),
                            position: core::ptr::null_mut(),
                            frag_color: fs_exec.frag_color.as_mut_ptr(),
                            point_size: core::ptr::null_mut(),
                            tex_sample: tex_sample_addr,
                            discarded: 0,
                        };
                        unsafe {
                            jit(&mut jit_ctx);
                        }
                        if jit_ctx.discarded != 0 {
                            w0 += a12;
                            w1 += a20;
                            w2 += a01;
                            continue;
                        }
                    } else {
                        fs_exec.execute(
                            fs_ir,
                            &[],
                            uniforms,
                            Some(&varying_buf[..nv]),
                            raster::real_tex_sample,
                        );
                        if fs_exec.discarded {
                            w0 += a12;
                            w1 += a20;
                            w2 += a01;
                            continue;
                        }
                    }

                    let fc = fs_exec.frag_color;
                    let r = (fc[0].clamp(0.0, 1.0) * 255.0) as u32;
                    let g = (fc[1].clamp(0.0, 1.0) * 255.0) as u32;
                    let b = (fc[2].clamp(0.0, 1.0) * 255.0) as u32;
                    let a = (fc[3].clamp(0.0, 1.0) * 255.0) as u32;
                    let color = (a << 24) | (r << 16) | (g << 8) | b;

                    let final_color = if blend_enabled {
                        let dst = if pool.has_color {
                            unsafe { *pool.color_ptr.add(fb_idx) }
                        } else {
                            0
                        };
                        fragment::blend(color, dst, blend_src, blend_dst)
                    } else {
                        color
                    };

                    unsafe {
                        if depth_mask && pool.has_depth {
                            *pool.depth_ptr.add(fb_idx) = depth;
                        }
                        if pool.has_color {
                            *pool.color_ptr.add(fb_idx) = final_color;
                        }
                    }
                }
                w0 += a12;
                w1 += a20;
                w2 += a01;
            }
        }
        w0_row += b12;
        w1_row += b20;
        w2_row += b01;
    }
}
