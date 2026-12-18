//! Bound and direct-state-access buffer operations share the same storage.
use super::{ctx, types::*};

fn names(n: GLsizei, out: *mut GLuint, create: bool) {
    if n < 0 {
        return ctx().set_error(GL_INVALID_VALUE);
    }
    if n == 0 || out.is_null() {
        return;
    }
    let ids = unsafe { core::slice::from_raw_parts_mut(out, n as usize) };
    let c = ctx();
    if let Err(e) = c.buffers.generate(ids, create) {
        c.set_error(e);
    }
}

#[no_mangle]
pub extern "C" fn glGenBuffers(n: GLsizei, out: *mut GLuint) {
    names(n, out, false);
}

#[no_mangle]
pub extern "C" fn glCreateBuffers(n: GLsizei, out: *mut GLuint) {
    names(n, out, true);
}

#[no_mangle]
pub extern "C" fn glIsBuffer(id: GLuint) -> GLboolean {
    ctx().buffers.get(id).is_some() as u8
}

#[no_mangle]
pub extern "C" fn glDeleteBuffers(n: GLsizei, buffers: *const GLuint) {
    let c = ctx();
    if n < 0 {
        return c.set_error(GL_INVALID_VALUE);
    }
    if n == 0 || buffers.is_null() {
        return;
    }
    let ids = unsafe { core::slice::from_raw_parts(buffers, n as usize) };
    if ids.contains(&c.bound_array_buffer) {
        c.bound_array_buffer = 0;
    }
    if ids.contains(&c.bound_element_buffer) {
        c.bound_element_buffer = 0;
    }
    c.buffers.delete(n, ids);
}

#[no_mangle]
pub extern "C" fn glBindBuffer(target: GLenum, id: GLuint) {
    let c = ctx();
    let binding = match target {
        GL_ARRAY_BUFFER => &mut c.bound_array_buffer,
        GL_ELEMENT_ARRAY_BUFFER => &mut c.bound_element_buffer,
        _ => return c.set_error(GL_INVALID_ENUM),
    };
    if id != 0 && !c.buffers.instantiate(id) {
        return c.set_error(GL_INVALID_OPERATION);
    }
    *binding = id;
}

fn bound(target: GLenum) -> Option<GLuint> {
    let c = ctx();
    match target {
        GL_ARRAY_BUFFER => Some(c.bound_array_buffer),
        GL_ELEMENT_ARRAY_BUFFER => Some(c.bound_element_buffer),
        _ => {
            c.set_error(GL_INVALID_ENUM);
            None
        }
    }
}

fn allocate(
    id: GLuint,
    size: GLsizeiptr,
    data: *const GLvoid,
    usage: GLenum,
    storage: Option<GLbitfield>,
) {
    let c = ctx();
    if size < 0 || (storage.is_some() && size == 0) {
        return c.set_error(GL_INVALID_VALUE);
    }
    if let Some(flags) = storage {
        let access = GL_MAP_READ_BIT | GL_MAP_WRITE_BIT;
        let allowed = access
            | GL_MAP_PERSISTENT_BIT
            | GL_MAP_COHERENT_BIT
            | GL_DYNAMIC_STORAGE_BIT
            | GL_CLIENT_STORAGE_BIT;
        if flags & !allowed != 0
            || flags & GL_MAP_PERSISTENT_BIT != 0 && flags & access == 0
            || flags & GL_MAP_COHERENT_BIT != 0 && flags & GL_MAP_PERSISTENT_BIT == 0
        {
            return c.set_error(GL_INVALID_VALUE);
        }
    } else if !matches!(usage, 0x88e0..=0x88e2 | 0x88e4..=0x88e6 | 0x88e8..=0x88ea) {
        return c.set_error(GL_INVALID_ENUM);
    }
    let src = if data.is_null() {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size as usize) })
    };
    if let Err(e) = c.buffers.allocate(id, size as usize, src, usage, storage) {
        c.set_error(e);
    }
}

#[no_mangle]
pub extern "C" fn glNamedBufferData(
    id: GLuint,
    size: GLsizeiptr,
    data: *const GLvoid,
    usage: GLenum,
) {
    allocate(id, size, data, usage, None);
}

#[no_mangle]
pub extern "C" fn glNamedBufferStorage(
    id: GLuint,
    size: GLsizeiptr,
    data: *const GLvoid,
    flags: GLbitfield,
) {
    allocate(id, size, data, GL_STATIC_DRAW, Some(flags));
}

#[no_mangle]
pub extern "C" fn glBufferData(
    target: GLenum,
    size: GLsizeiptr,
    data: *const GLvoid,
    usage: GLenum,
) {
    if let Some(id) = bound(target) {
        glNamedBufferData(id, size, data, usage);
    }
}

#[no_mangle]
pub extern "C" fn glBufferStorage(
    target: GLenum,
    size: GLsizeiptr,
    data: *const GLvoid,
    flags: GLbitfield,
) {
    if let Some(id) = bound(target) {
        glNamedBufferStorage(id, size, data, flags);
    }
}

#[no_mangle]
pub extern "C" fn glBufferSubData(
    target: GLenum,
    offset: GLintptr,
    size: GLsizeiptr,
    data: *const GLvoid,
) {
    if let Some(id) = bound(target) {
        glNamedBufferSubData(id, offset, size, data);
    }
}

#[no_mangle]
pub extern "C" fn glNamedBufferSubData(
    id: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
    data: *const GLvoid,
) {
    let c = ctx();
    if offset < 0 || size < 0 || (size != 0 && data.is_null()) {
        return c.set_error(GL_INVALID_VALUE);
    }
    let Some(buffer) = c.buffers.get(id) else {
        return c.set_error(GL_INVALID_OPERATION);
    };
    if offset as usize + size as usize > buffer.data.len() {
        return c.set_error(GL_INVALID_VALUE);
    }
    let src = if size == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size as usize) }
    };
    if let Err(e) = c.buffers.buffer_sub_data(id, offset as usize, src) {
        c.set_error(e);
    }
}

#[no_mangle]
pub extern "C" fn glGetNamedBufferSubData(
    id: GLuint,
    offset: GLintptr,
    size: GLsizeiptr,
    data: *mut GLvoid,
) {
    let c = ctx();
    let Some(buffer) = c.buffers.get(id) else {
        return c.set_error(GL_INVALID_OPERATION);
    };
    if offset < 0
        || size < 0
        || offset as usize + size as usize > buffer.data.len()
        || size != 0 && data.is_null()
    {
        return c.set_error(GL_INVALID_VALUE);
    }
    if size != 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(
                buffer.data.as_ptr().add(offset as usize),
                data.cast(),
                size as usize,
            );
        }
    }
}

#[no_mangle]
pub extern "C" fn glCopyNamedBufferSubData(
    read: GLuint,
    write: GLuint,
    src: GLintptr,
    dst: GLintptr,
    size: GLsizeiptr,
) {
    let c = ctx();
    if src < 0 || dst < 0 || size < 0 {
        return c.set_error(GL_INVALID_VALUE);
    }
    if let Err(e) = c
        .buffers
        .copy(read, write, src as usize, dst as usize, size as usize)
    {
        c.set_error(e);
    }
}

#[no_mangle]
pub extern "C" fn glGetNamedBufferParameteriv(id: GLuint, pname: GLenum, out: *mut GLint) {
    let c = ctx();
    let Some(buffer) = c.buffers.get(id) else {
        return c.set_error(GL_INVALID_OPERATION);
    };
    let value = match pname {
        GL_BUFFER_SIZE => buffer.data.len().min(i32::MAX as usize) as GLint,
        GL_BUFFER_USAGE => buffer.usage as GLint,
        GL_BUFFER_IMMUTABLE_STORAGE => buffer.storage.is_some() as GLint,
        GL_BUFFER_STORAGE_FLAGS => buffer
            .storage
            .unwrap_or(GL_MAP_READ_BIT | GL_MAP_WRITE_BIT | GL_DYNAMIC_STORAGE_BIT)
            as GLint,
        _ => return c.set_error(GL_INVALID_ENUM),
    };
    if !out.is_null() {
        unsafe {
            *out = value;
        }
    }
}
