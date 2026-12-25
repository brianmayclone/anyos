//! Exercise the device-side owner and lifetime rules without a real GPU.
extern crate alloc;
extern crate self as libgpu_abi;
#[path = "../../libs/libgpu_abi/src/lib.rs"]
mod abi;
pub use abi::texture;
#[path = "../../kernel/src/drivers/gpu/contexts.rs"]
mod contexts;
use contexts::{Contexts, Resource};
fn surface(id:u32) -> Resource { Resource { id, width: 10, height: 5, texel: 4, shape: None } }

#[test]
fn process_exit_retires_only_its_surfaces() {
    let mut contexts = Contexts::default();
    for (pd, surface) in [(0x1000, 3), (0x1_0000_1000, 4)] {
        let id = contexts.next_id().unwrap();
        contexts.insert(pd, id);
        contexts.find(pd).unwrap().resources.push(crate::surface(surface));
    }
    let a = contexts.find(0x1000).unwrap();
    // Scanout, cursor, or a different context's surface.
    for id in [1, 2, 4] {
        assert!(!a.forget(id));
    }
    let a = contexts.take(0x1000).unwrap();
    assert_eq!(a.resources.len(), 1);
    assert_eq!(a.resources[0].id, 3);
    assert!(contexts.take(0x1000).is_none());
    let b = contexts.find(0x1_0000_1000).unwrap();
    assert_ne!(a.id, b.id);
    assert!(b.forget(4));
    assert!(!b.forget(4));
}

#[test]
fn recycled_page_directory_cannot_reuse_old_context_or_resources() {
    let mut contexts = Contexts::default();
    let mut prev = 0;
    for _ in 0..1024 {
        let id = contexts.next_id().unwrap();
        assert_ne!(prev, id);
        contexts.insert(0x1000, id);
        let ctx = contexts.find(0x1000).unwrap();
        assert!(ctx.resources.is_empty());
        ctx.resources.push(surface(id + 5));
        assert_eq!(contexts.take(0x1000).unwrap().id, id);
        prev = id;
    }
}
