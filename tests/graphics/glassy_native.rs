//! Test only the checked syscall payload and queue lifecycle, without PCI.
extern crate alloc;
extern crate self as libgpu_abi;
#[path = "../../libs/libgpu_abi/src/lib.rs"]
#[allow(unused_attributes)]
mod abi;
pub use abi::*;
#[path = "../../kernel/src/drivers/gpu/native.rs"]
#[allow(dead_code)]
mod native;
use native::{Adapter, GlassEngine, Queue};

const GPU: Adapter = Adapter {
    pci_id: 0x12341002,
    location: 0x0301,
};

fn constants() -> [u32; glass::WORDS] {
    let params: [f32; 12] = [32., 32., 12., 0., -16., 16., 1., 0., 0.6, 0., 0., 0.];
    let mut words = [0; glass::WORDS];
    words[..4].copy_from_slice(&[glass::VERSION, GPU.pci_id, GPU.location, 0]);
    words[4..].copy_from_slice(&params.map(f32::to_bits));
    words
}

#[test]
fn validate_size_and_float_bits_before_dispatch() {
    use glass::Job;
    assert!(Job::parse(&constants(), 1024).is_some());
    assert!(Job::parse(&constants(), 1023).is_none());
    for (index, bad) in [
        (0, 0),
        (1, 0),
        (3, 5),
        (4, (-32f32).to_bits()),
        (5, 32.25f32.to_bits()),
        (6, 0),
        (6, 17f32.to_bits()),
        (7, 42),
        (8, f32::NAN.to_bits()),
        (9, f32::NEG_INFINITY.to_bits()),
        (10, 1.1f32.to_bits()),
        (11, u32::MAX),
        (12, 0),
        (13, 1),
    ] {
        let mut words = constants();
        words[index] = bad;
        assert!(Job::parse(&words, 1024).is_none(), "word {index}");
    }
    let mut words = constants();
    words[4] = 1200f32.to_bits();
    words[5] = 1000f32.to_bits();
    for step in 10..=60 {
        words[12] = (step as f32 * 0.01).to_bits();
        assert!(Job::parse(&words, 1_200_000).is_some());
    }
    words[5] = 1001f32.to_bits();
    assert!(Job::parse(&words, 1_201_200).is_none());
}

struct Capture(Adapter, bool);
impl GlassEngine for Capture {
    fn adapter(&self) -> Adapter {
        self.0
    }
    fn render(
        &mut self,
        w: u32,
        h: u32,
        input: &[u32],
        output: &mut [u32],
        params: &[u32; 12],
    ) -> bool {
        assert_eq!((w, h), (32, 32));
        assert_eq!(params.as_slice(), &constants()[4..]);
        assert_eq!((input[0], output[0]), (1, 2));
        core::mem::replace(&mut self.1, false)
    }
}

#[test]
fn dispatch_is_bound_to_verified_adapter_and_revoked_on_failure() {
    let mut q = Queue::new(GPU);
    let mut job = glass::Job::parse(&constants(), 1024).unwrap();
    let scene = [1u32; 1024];
    let mut soft = [2u32; 1024];
    assert_eq!(q.caps(), 0);
    assert!(!q.attach_glass(Box::new(Capture(Adapter { location: 2, ..GPU }, true))));
    assert!(q.attach_glass(Box::new(Capture(GPU, true))));
    assert_eq!(q.caps(), GPU_COMPUTE_GLASS);
    job.location = 2;
    assert!(!q.render_glass(&job, &scene, &mut soft));
    job.location = GPU.location;
    assert!(!q.render_glass(&job, &scene[..512], &mut soft));
    assert!(q.render_glass(&job, &scene, &mut soft));
    assert!(!q.render_glass(&job, &scene, &mut soft));
    assert_eq!(q.caps(), 0);
}
