//! Exercise libgl framebuffer allocation and attachment changes without a GUI.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/framebuffer.rs"]
mod framebuffer;

mod state {
    use crate::framebuffer::SwFramebuffer;

    #[derive(Clone)]
    pub struct Attachment {
        pub id: u32,
        pub color_tex: u32,
        pub depth_tex: u32,
        pub width: u32,
        pub height: u32,
    }

    pub struct Texture {
        pub data: Vec<u32>,
        pub depth: Vec<f32>,
        pub width: u32,
        pub height: u32,
    }

    pub struct Textures(pub Vec<Texture>);
    impl Textures {
        pub fn get_mut(&mut self, id: u32) -> Option<&mut Texture> {
            self.0.get_mut(id as usize - 1)
        }
    }

    pub struct GlContext {
        pub bound_framebuffer: u32,
        pub default_fb: SwFramebuffer,
        pub fbos: Vec<Attachment>,
        pub textures: Textures,
    }
}

use framebuffer::*;
use state::*;

#[test]
fn same_size_skips_realloc_and_failed_resize_keeps_previous_frame() {
    let mut fb = SwFramebuffer::new(1024, 768);
    let color = fb.color.as_ptr();
    let depth = fb.depth.as_ptr();
    fb.color[3] = 0x12345678;
    assert!(fb.resize(1024, 768));
    assert!(!fb.resize(0, 0));
    assert!(!fb.resize(u32::MAX, 768));
    assert_eq!(fb.color[3], 0x12345678);
    assert_eq!((fb.width, fb.height), (1024, 768));
    for _ in 0..4 {
        assert!(fb.resize(800, 600));
        assert!(fb.resize(1024, 768));
        assert_eq!(fb.color.as_ptr(), color);
        assert_eq!(fb.depth.as_ptr(), depth);
        assert!(fb.color.iter().all(|v| *v == 0));
        assert!(fb.depth.iter().all(|v| *v == 1.0));
    }
}

#[test]
fn depth_only_and_invalid_attachments_never_overwrite_default() {
    let mut ctx = GlContext {
        default_fb: SwFramebuffer::new(16, 16),
        bound_framebuffer: 1,
        fbos: vec![Attachment {
            id: 1,
            color_tex: 0,
            depth_tex: 1,
            width: 4,
            height: 4,
        }],
        textures: Textures(vec![Texture {
            data: vec![],
            depth: vec![1.0; 16],
            width: 4,
            height: 4,
        }]),
    };
    clear_current(&mut ctx, Some(1234), Some(0.25));
    assert_eq!(ctx.textures.0[0].depth, vec![0.25; 16]);
    ctx.fbos[0].color_tex = 1;
    assert!(current_target(&mut ctx).is_none());
    ctx.fbos[0].color_tex = 0;
    ctx.textures.0[0].depth.clear();
    assert!(current_target(&mut ctx).is_none());
    ctx.fbos[0].depth_tex = 0;
    assert!(current_target(&mut ctx).is_none());
    ctx.bound_framebuffer = 0;
    assert_eq!(current_target_size(&ctx), (16, 16));
    assert!(ctx.default_fb.depth.iter().all(|v| *v == 1.0));
    assert!(ctx.default_fb.color.iter().all(|v| *v == 0));
}
