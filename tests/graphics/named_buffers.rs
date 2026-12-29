//! Native anyOS guest probe for the dynamically loaded libgl buffer API.
#![no_std]
#![no_main]

use libgl_client as gl;
mod vertex_slots;
anyos_std::entry!(main);

fn check_profile() {
    const GL_SHADING_LANGUAGE_VERSION: u32 = 0x8B8C;
    const GL_EXTENSIONS: u32 = 0x1F03;
    let handle = dynlink::dl_open("/Libraries/libgl.so").expect("libgl");
    let symbol = dynlink::dl_sym(&handle, "glGetString").expect("glGetString");
    // SAFETY: libgl exports this C signature and returns static NUL-terminated strings.
    let get: extern "C" fn(u32) -> *const u8 = unsafe { core::mem::transmute(symbol) };
    let query = |name| {
        let ptr = get(name);
        assert!(!ptr.is_null());
        unsafe { core::ffi::CStr::from_ptr(ptr.cast()) }.to_str().expect("GL string")
    };
    let version = query(gl::GL_VERSION);
    let shading = query(GL_SHADING_LANGUAGE_VERSION);
    let renderer = query(gl::GL_RENDERER);
    anyos_std::println!("GL profile {} / {} / {}", version, shading, renderer);
    assert_eq!(version.strip_prefix("OpenGL ES ").unwrap().split_whitespace().next(), Some("2.0"));
    assert_eq!(shading, "GLSL ES 1.00");
    assert_eq!(renderer, "anyOS Software Rasterizer");
    // A null extension string would make all client-side negative checks pass.
    let extensions = query(GL_EXTENSIONS);
    let empty_name = gl::has_extension("");
    anyos_std::println!("GL extension bytes {} empty name {}", extensions.len(), empty_name);
    assert!(!empty_name);
    assert!(!gl::has_extension("GL_EXT_texture_array"));
    assert_eq!(gl::get_error(), 0);
}

fn main() {
    assert!(gl::init() && gl::gl_init_software(vertex_slots::SIDE, vertex_slots::SIDE));
    check_profile();
    vertex_slots::check();
    // Individual buffer entry points do not imply desktop GL support.
    for name in ["GL_ARB_direct_state_access", "GL_ARB_compute_shader",
                 "GL_ARB_shader_storage_buffer_object"] {
        assert!(!gl::has_extension(name));
    }
    let api = gl::NamedBuffers::load().expect("named buffers");
    let mut ids = [0; 2];
    api.create(&mut ids);
    let [a, b] = ids;
    assert!(api.is_buffer(a) && api.is_buffer(b));
    let mut name = [0];
    gl::gen_buffers(1, &mut name);
    assert!(!api.is_buffer(name[0]));
    gl::bind_buffer(gl::GL_ARRAY_BUFFER, name[0]);
    assert!(api.is_buffer(name[0]));
    api.storage(a, &[1, 2, 3, 4], 0);
    api.storage(b, &[0; 4], gl::GL_DYNAMIC_STORAGE_BIT);
    assert_eq!(api.parameter(a, gl::GL_BUFFER_IMMUTABLE_STORAGE), 1);
    api.copy(a, b, 0, 0, 4);
    api.update(b, 1, &[9]);
    api.copy(b, a, 0, 0, 4);
    let mut bytes = [0; 4];
    api.read(a, 0, &mut bytes);
    assert_eq!(bytes, [1, 9, 3, 4]);
    gl::buffer_data(gl::GL_ARRAY_BUFFER, &[1; 8], gl::GL_STATIC_DRAW);
    assert_eq!(api.parameter(name[0], gl::GL_BUFFER_SIZE), 8);
    assert_eq!(gl::get_error(), 0);
    api.update(a, 0, &[7]);
    assert_eq!(gl::get_error(), 0x502);
    api.data(a, &[0], gl::GL_STATIC_DRAW);
    assert_eq!(gl::get_error(), 0x502);
    api.copy(b, b, 0, 1, 3);
    assert_eq!(gl::get_error(), 0x501);
    api.read(b, -1, &mut bytes);
    assert_eq!(gl::get_error(), 0x501);
    api.storage(name[0], &[0], 0x80);
    assert_eq!(gl::get_error(), 0x501);
    let access = gl::GL_MAP_WRITE_BIT | gl::GL_MAP_FLUSH_EXPLICIT_BIT;
    let ptr = api.map_range(name[0], 2, 4, access);
    assert!(!ptr.is_null() && (ptr as usize - 2) % 64 == 0);
    assert_eq!(api.parameter(name[0], gl::GL_BUFFER_MAPPED), 1);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_MAP_OFFSET), 2);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_MAP_LENGTH), 4);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_ACCESS), gl::GL_WRITE_ONLY as i64);
    unsafe { ptr.write(42); }
    api.flush(name[0], 0, 1);
    assert_eq!(gl::get_error(), 0);
    api.flush(name[0], 3, 2);
    assert_eq!(gl::get_error(), 0x501);
    api.copy(name[0], a, 0, 0, 1);
    assert_eq!(gl::get_error(), 0x502);
    assert!(api.unmap(name[0]));
    api.read(name[0], 0, &mut bytes);
    assert_eq!(bytes, [1, 1, 42, 1]);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_MAP_LENGTH), 0);
    assert!(api.map_all(a, gl::GL_WRITE_ONLY).is_null());
    assert_eq!(gl::get_error(), 0x502);
    assert!(api.map_all(name[0], gl::GL_MAP_READ_BIT).is_null());
    assert_eq!(gl::get_error(), 0x500);
    let whole = api.map_all(name[0], gl::GL_READ_WRITE);
    assert!(!whole.is_null());
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_MAP_LENGTH), 8);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_MAP_OFFSET), 0);
    assert_eq!(api.parameter64(name[0], gl::GL_BUFFER_SIZE), 8);
    unsafe {
        assert_eq!(whole.add(2).read(), 42);
        whole.add(7).write(66);
    }
    assert!(api.unmap(name[0]));
    let read = api.map_all(name[0], gl::GL_READ_ONLY);
    assert!(!read.is_null());
    assert_eq!(unsafe { read.add(7).read() }, 66);
    assert_eq!(api.parameter(name[0], gl::GL_BUFFER_ACCESS), gl::GL_READ_ONLY as i32);
    assert!(api.unmap(name[0]));
    let persistent = gl::GL_MAP_WRITE_BIT | gl::GL_MAP_PERSISTENT_BIT | gl::GL_MAP_COHERENT_BIT;
    api.storage(name[0], &[0; 8], persistent);
    let ptr = api.map_range(name[0], 0, 8, persistent);
    assert!(!ptr.is_null());
    unsafe { ptr.write(7); }
    api.copy(name[0], b, 0, 0, 1);
    api.read(b, 0, &mut bytes);
    assert_eq!(bytes[0], 7);
    assert!(api.unmap(name[0]));
    assert_eq!(gl::get_error(), 0);
    gl::bind_buffer(gl::GL_ELEMENT_ARRAY_BUFFER, a);
    gl::bind_buffer(gl::GL_COPY_READ_BUFFER, a);
    gl::bind_buffer(gl::GL_COPY_WRITE_BUFFER, b);
    api.copy_bound(gl::GL_COPY_READ_BUFFER, gl::GL_COPY_WRITE_BUFFER, 1, 0, 3);
    api.read_bound(gl::GL_COPY_WRITE_BUFFER, 0, &mut bytes);
    assert_eq!(bytes, [9, 3, 4, 4]);
    api.read_bound(gl::GL_ARRAY_BUFFER, 0, &mut bytes);
    assert_eq!(bytes, [7, 0, 0, 0]);
    api.read_bound(gl::GL_ELEMENT_ARRAY_BUFFER, 0, &mut bytes);
    assert_eq!(bytes, [1, 9, 3, 4]);
    gl::bind_buffer(gl::GL_COPY_READ_BUFFER, b);
    api.copy_bound(gl::GL_COPY_READ_BUFFER, gl::GL_COPY_WRITE_BUFFER, 0, 1, 3);
    assert_eq!(gl::get_error(), 0x501);
    api.copy_bound(gl::GL_COPY_READ_BUFFER, gl::GL_COPY_WRITE_BUFFER, 0, 2, 2);
    api.read(b, 0, &mut bytes);
    assert_eq!(bytes, [9, 3, 9, 3]);
    assert_eq!(gl::get_error(), 0);
    gl::delete_buffers(&ids);
    api.read_bound(gl::GL_COPY_READ_BUFFER, 0, &mut bytes);
    assert_eq!(gl::get_error(), 0x502);
    api.read_bound(gl::GL_COPY_WRITE_BUFFER, 0, &mut bytes);
    assert_eq!(gl::get_error(), 0x502);
    assert!(!api.is_buffer(a));
    gl::delete_buffers(&name);
    anyos_std::println!("NATIVE_NAMED_BUFFERS_PASS");
}
