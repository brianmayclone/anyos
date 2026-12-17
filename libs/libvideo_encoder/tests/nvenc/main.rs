//! Test real local NVENC hardware. This binary is never installed.
use libvideo_encoder::{register, Encoder, Provider};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

extern "C" {
    static anyos_nvenc: Provider;
}

fn main() {
    unsafe {
        register(&anyos_nvenc).unwrap();
    }
    const W: usize = 637;
    const H: usize = 353;
    const N: usize = 12;
    let mut enc = Encoder::hardware(W as u16, H as u16)
        .expect("a native NVIDIA H.264 XRGB encoder is required");
    assert!(enc.is_hardware());
    assert_eq!(enc.coded_size(), (640, 368));
    let stride = W + 13;
    let mut pixels = vec![0xffaabbcc; stride * H];
    let mut stream = Vec::new();
    let mut durations = Vec::new();
    let mut sizes = Vec::new();
    for frame in 0..N {
        for y in 0..H {
            for x in 0..W {
                pixels[y * stride + x] = if x < 128 + frame * 32 {
                    0xffffffff
                } else {
                    0xff0000ff
                };
            }
        }
        let start = Instant::now();
        let data = enc
            .encode(&pixels, stride, frame == 7)
            .expect("NVENC output");
        durations.push(start.elapsed().as_micros());
        sizes.push(data.len());
        stream.extend_from_slice(data);
        assert_eq!(enc.is_idr(), frame == 0 || frame == 7);
    }
    drop(enc);
    println!(
        "NVENC H.264 637x353 encoded as 640x368, bytes {sizes:?}, host encode us {durations:?}"
    );
    let mut ff = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-xerror",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = ff.stdin.take().unwrap();
    let output = std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(&stream).unwrap());
        ff.wait_with_output().unwrap()
    });
    assert!(output.status.success());
    let count = 640 * 368;
    let bytes = count * 3 / 2;
    assert_eq!(output.stdout.len(), N * bytes);
    for (i, picture) in output.stdout.chunks_exact(bytes).enumerate() {
        // Check the moving edge, component order and replicated right/bottom pixels.
        for y in [0, 150, 352, 367] {
            for x in [0, 120 + i * 32, 136 + i * 32, 636, 639] {
                let white = x < 128 + i * 32;
                let k = (y / 2) * 320 + x / 2;
                let yuv = [
                    picture[y * 640 + x],
                    picture[count + k],
                    picture[count + count / 4 + k],
                ];
                let [l, u, v] = yuv;
                assert!(
                    if white {
                        l > 215 && u.abs_diff(128) < 15 && v.abs_diff(128) < 15
                    } else {
                        l < 65 && u > 215 && v < 135
                    },
                    "frame {i} pixel {x},{y} {yuv:?}"
                );
            }
        }
    }
    println!("PASS {N} ordered decoded frames including forced IDR and edge padding");
    if std::env::var_os("NVENC_FULL_HD").is_some() {
        for scroll in [false, true] {
            for hw in [false, true] {
                full_hd(hw, scroll);
            }
        }
        println!("PASS full-HD decode and presentation order");
    }
}

// Linux-only measurement of process CPU in addition to wall time.
fn cpu_ns() -> i64 {
    extern "C" {
        fn clock_gettime(clock: i32, ts: *mut i64) -> i32;
    }
    let mut ts = [0; 2];
    let rc = unsafe { clock_gettime(2, ts.as_mut_ptr()) };
    assert_eq!(rc, 0);
    ts[0] * 1_000_000_000 + ts[1]
}

fn full_hd(hw: bool, scroll: bool) {
    const W: usize = 1920;
    const H: usize = 1080;
    const RUN: usize = 41;
    const WARM: usize = 5;
    let mut e = if hw {
        Encoder::hardware(W as u16, H as u16)
    } else {
        Encoder::software(W as u16, H as u16)
    }
    .unwrap();
    let mut pixels = vec![0xff252537; W * H];
    let mut previous = Vec::new();
    let mut stream = Vec::new();
    let mut wall = Vec::new();
    let mut cpu = 0;
    let mut bytes = 0;
    // Scroll a pre-rendered 1280x720 window over horizontal gradients.
    let mut surface = vec![0; 1280 * (720 + (RUN + WARM) * 8)];
    for (n, v) in surface.iter_mut().enumerate() {
        let (x, y) = (n % 1280, n / 1280);
        let shade = (x * 123 / 1280 + y * 64 / 720) as u32;
        *v = if y % 24 < 13 && x % 12 < 7 && x < 180 + (y / 24 * 73) % 900 {
            0xffeef3ff
        } else {
            0xff14182a + 0x10101 * shade
        };
    }
    for n in 0..RUN + WARM {
        if n == 0 || scroll {
            for y in 0..720 {
                let to = (y + 160) * W + 320;
                let from = (y + n * 8) * 1280;
                pixels[to..to + 1280].copy_from_slice(&surface[from..from + 1280]);
            }
        }
        // Every frame toggles the same 16x16 block. Verify luma after
        // decoding to detect buffering or missing/reordered pictures.
        for y in 32..48 {
            pixels[y * W + 32..y * W + 48].fill(if n % 2 == 0 { 0xffffffff } else { 0xff000000 });
        }
        let cpu_start = cpu_ns();
        let start = Instant::now();
        let data = e.encode_against(&pixels, &previous, W, false).unwrap();
        let elapsed = start.elapsed().as_micros();
        let used = cpu_ns() - cpu_start;
        if n >= WARM {
            wall.push(elapsed);
            cpu += used;
            bytes += data.len();
        }
        stream.extend_from_slice(data);
        previous.clone_from(&pixels);
    }
    drop(e);
    wall.sort_unstable();
    println!("1920x1080 hw={hw} scroll={scroll} n={RUN} median_us={} p95_us={} mean_cpu_us={} mean_bytes={}",wall[RUN/2],wall[RUN*95/100],cpu/1000/RUN as i64,bytes/RUN);

    let mut ff = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-xerror",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-vf",
            "crop=16:16:32:32",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = ff.stdin.take().unwrap();
    let output = std::thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(&stream).unwrap());
        ff.wait_with_output().unwrap()
    });
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), (RUN + WARM) * 384);
    for (n, block) in output.stdout.chunks_exact(384).enumerate() {
        let luma = block[8 * 16 + 8];
        assert!(
            if n % 2 == 0 { luma > 210 } else { luma < 40 },
            "frame {n}, luma {luma}"
        );
    }
}
