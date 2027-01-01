//! Opens, uses and closes the software renderer again and again while all
//! processors are busy. No drawing thread may be left after a close.
#![no_std]
#![no_main]

use anyos_std::process::{self, Thread};
use core::sync::atomic::{AtomicBool, Ordering};
use libgl_client as gl;
anyos_std::entry!(main);

const SIDE: u32 = 256;
const ROUNDS: u32 = 60;
static STOP: AtomicBool = AtomicBool::new(false);

fn busy() {
    while !STOP.load(Ordering::Relaxed) {
        core::hint::spin_loop();
    }
}

/// Drawing threads that have not ended, and whether thread `tid` has not
fn alive(tid: u32) -> (usize, bool) {
    const ENTRY: usize = 80;
    let list = anyos_std::sys::threads().expect("list of threads");
    let rows = || list.chunks_exact(ENTRY).filter(|row| row[5] <= 2);
    (rows().filter(|row| row[8..].starts_with(b"gl_worker\0")).count(), rows().any(|row| row[..4] == tid.to_le_bytes()))
}

fn workers() -> usize {
    alive(0).0
}

fn compile(kind: u32, source: &str) -> u32 {
    let shader = gl::create_shader(kind);
    gl::shader_source(shader, source);
    gl::compile_shader(shader);
    assert!(gl::get_shader_compile_status(shader), "{}", gl::get_shader_info_log(shader));
    shader
}

/// One white triangle over the whole picture
fn draw() {
    let program = gl::create_program();
    gl::attach_shader(program, compile(gl::GL_VERTEX_SHADER,
        "attribute vec4 at; void main() { gl_Position = at; }"));
    gl::attach_shader(program, compile(gl::GL_FRAGMENT_SHADER,
        "precision mediump float; void main() { gl_FragColor = vec4(1.0); }"));
    gl::link_program(program);
    assert!(gl::get_program_link_status(program));
    gl::use_program(program);
    let mut buffer = [0];
    gl::gen_buffers(1, &mut buffer);
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, buffer[0]);
    let corners: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: plain numbers, read as bytes.
    let bytes = unsafe { core::slice::from_raw_parts(corners.as_ptr().cast::<u8>(), 48) };
    gl::buffer_data(gl::GL_ARRAY_BUFFER, bytes, gl::GL_STATIC_DRAW);
    let slot = gl::get_attrib_location(program, "at") as u32;
    gl::enable_vertex_attrib_array(slot);
    gl::vertex_attrib_pointer(slot, 4, gl::GL_FLOAT, false, 0, 0);
    gl::viewport(0, 0, SIDE as i32, SIDE as i32);
    gl::clear_color(0.0, 0.0, 0.0, 1.0);
    for _ in 0..3 {
        gl::clear(gl::GL_COLOR_BUFFER_BIT);
        gl::draw_arrays(gl::GL_TRIANGLES, 0, 3);
        let picture = gl::swap_buffers();
        assert!(!picture.is_null());
        for at in [0, SIDE * SIDE / 2, SIDE * SIDE - 1] {
            // SAFETY: the picture has SIDE * SIDE pixels.
            assert_eq!(unsafe { picture.add(at as usize).read() } & 0xff_ffff, 0xff_ffff);
        }
    }
    assert_eq!(gl::get_error(), 0);
}

/// As an app that may neither end nor wait for its threads, nor see them.
fn limited() {
    assert!(gl::init());
    for _ in 0..ROUNDS / 6 {
        assert!(gl::gl_init_software(SIDE, SIDE));
        draw();
        // Long enough for `watch_limited` to see the thread
        process::sleep(100);
        gl::gl_deinit();
    }
    anyos_std::println!("NATIVE_GL_LIMITED_DONE");
    process::sleep(3000);
}

/// Drawing threads the app had, and those left shortly before its end
fn watch_limited() -> (usize, usize) {
    let app = process::launch_app("/Applications/GLRestart.app", "GLRestart limited");
    assert!(app != 0 && app < process::STOPPED);
    let (mut most, mut left) = (0, 0);
    while let (now, true) = alive(app) {
        (most, left) = (most.max(now), now);
        process::sleep(1);
    }
    (most, left)
}

fn main() {
    let mut buffer = [0; process::ARGS_MAX];
    if process::args(&mut buffer).trim() == "limited" {
        return limited();
    }
    let (most, left) = watch_limited();
    anyos_std::println!("GL restart: app with few rights, {} drawing threads, {} left after its last close", most, left);
    assert!(most > 0, "the app needs a drawing thread");
    assert_eq!(left, 0);
    assert!(gl::init());
    let mut load = anyos_std::Vec::new();
    for _ in 0..16 {
        load.push(Thread::spawn(busy, "gl_restart_load").expect("thread"));
    }
    let (mut most, mut left) = (0, 0);
    for round in 0..ROUNDS {
        assert!(gl::gl_init_software(SIDE, SIDE));
        draw();
        most = most.max(workers());
        // Every other time the threads are asleep when the end comes.
        if round % 2 == 1 {
            process::sleep(10);
        }
        gl::gl_deinit();
        left = left.max(workers());
    }
    STOP.store(true, Ordering::Relaxed);
    anyos_std::println!("GL restart: {} rounds, {} drawing threads, {} left after a close", ROUNDS, most, left);
    assert!(most > 0, "the test needs drawing threads");
    assert_eq!(left, 0);
    anyos_std::println!("NATIVE_GL_RESTART_PASS");
}
