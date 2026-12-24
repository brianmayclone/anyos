//! Bound and direct-state-access buffer operations share the same storage.
use super::{ctx, types::*};

/// Draw calls that still read their vertices come before any change of them.
fn finish_vertices() {
    if crate::thread_pool::vertices_pending() {
        crate::thread_pool::flush_frame(ctx());
    }
}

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
    finish_vertices();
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
    if ids.contains(&c.copy_read_buffer) {
        c.copy_read_buffer = 0;
    }
    if ids.contains(&c.copy_write_buffer) {
        c.copy_write_buffer = 0;
    }
    c.buffers.delete(n, ids);
}

#[no_mangle]
pub extern "C" fn glBindBuffer(target: GLenum, id: GLuint) {
    let c = ctx();
    let binding = match target {
        GL_COPY_READ_BUFFER => &mut c.copy_read_buffer,
        GL_COPY_WRITE_BUFFER => &mut c.copy_write_buffer,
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
        GL_COPY_READ_BUFFER => Some(c.copy_read_buffer),
        GL_COPY_WRITE_BUFFER => Some(c.copy_write_buffer),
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
    finish_vertices();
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
    finish_vertices();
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
    finish_vertices();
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
    if buffer.busy() {
        return c.set_error(GL_INVALID_OPERATION);
    }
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
    finish_vertices();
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
pub extern "C" fn glCopyBufferSubData(
    read: GLenum,
    write: GLenum,
    src: GLintptr,
    dst: GLintptr,
    size: GLsizeiptr,
) {
    finish_vertices();
    if let (Some(from), Some(to)) = (bound(read), bound(write)) {
        glCopyNamedBufferSubData(from, to, src, dst, size);
    }
}

#[no_mangle]
pub extern "C" fn glGetBufferSubData(
    target: GLenum,
    offset: GLintptr,
    size: GLsizeiptr,
    data: *mut GLvoid,
) {
    if let Some(id) = bound(target) {
        glGetNamedBufferSubData(id, offset, size, data);
    }
}

#[no_mangle]
pub extern "C" fn glGetBufferPointerv(target: GLenum, pname: GLenum, out: *mut *mut GLvoid) {
    if let Some(id) = bound(target) {
        glGetNamedBufferPointerv(id, pname, out);
    }
}

fn parameter(id: GLuint, pname: GLenum) -> Result<i64, GLenum> {
    let buffer = ctx().buffers.get(id).ok_or(GL_INVALID_OPERATION)?;
    let value = match pname {
        GL_BUFFER_ACCESS => {
            match buffer.mapping.map_or(0, |m| m.access) & (GL_MAP_READ_BIT | GL_MAP_WRITE_BIT) {
                GL_MAP_READ_BIT => GL_READ_ONLY as i64,
                GL_MAP_WRITE_BIT => GL_WRITE_ONLY as i64,
                _ => GL_READ_WRITE as i64,
            }
        }
        GL_BUFFER_MAPPED => buffer.mapping.is_some() as i64,
        GL_BUFFER_MAP_LENGTH => buffer.mapping.map_or(0, |m| m.length as i64),
        GL_BUFFER_MAP_OFFSET => buffer.mapping.map_or(0, |m| m.offset as i64),
        GL_BUFFER_ACCESS_FLAGS => buffer.mapping.map_or(0, |m| m.access as i64),
        GL_BUFFER_SIZE => buffer.data.len() as i64,
        GL_BUFFER_USAGE => buffer.usage as i64,
        GL_BUFFER_IMMUTABLE_STORAGE => buffer.storage.is_some() as i64,
        GL_BUFFER_STORAGE_FLAGS => buffer
            .storage
            .unwrap_or(GL_MAP_READ_BIT | GL_MAP_WRITE_BIT | GL_DYNAMIC_STORAGE_BIT)
            as i64,
        _ => return Err(GL_INVALID_ENUM),
    };
    Ok(value)
}

#[no_mangle]
pub extern "C" fn glGetNamedBufferParameteriv(id: GLuint, pname: GLenum, out: *mut GLint) {
    match parameter(id, pname) {
        Ok(value) if !out.is_null() => unsafe { out.write(value.min(i32::MAX as i64) as GLint) },
        Ok(_) => (),
        Err(e) => ctx().set_error(e),
    }
}

#[no_mangle]
pub extern "C" fn glGetNamedBufferParameteri64v(id: GLuint, pname: GLenum, out: *mut i64) {
    match parameter(id, pname) {
        Ok(value) if !out.is_null() => unsafe { out.write(value) },
        Ok(_) => (),
        Err(e) => ctx().set_error(e),
    }
}

#[no_mangle]
pub extern "C" fn glGetBufferParameteriv(target: GLenum, pname: GLenum, out: *mut GLint) {
    if let Some(id) = bound(target) {
        glGetNamedBufferParameteriv(id, pname, out);
    }
}

#[no_mangle]
pub extern "C" fn glGetBufferParameteri64v(target: GLenum, pname: GLenum, out: *mut i64) {
    if let Some(id) = bound(target) {
        glGetNamedBufferParameteri64v(id, pname, out);
    }
}

#[no_mangle]
pub extern "C" fn glMapNamedBuffer(id: GLuint, access: GLenum) -> *mut GLvoid {
    finish_vertices();
    let flags = match access {
        GL_READ_ONLY => GL_MAP_READ_BIT,
        GL_WRITE_ONLY => GL_MAP_WRITE_BIT,
        GL_READ_WRITE => GL_MAP_READ_BIT | GL_MAP_WRITE_BIT,
        _ => {
            ctx().set_error(GL_INVALID_ENUM);
            return core::ptr::null_mut();
        }
    };
    let Some(buffer) = ctx().buffers.get(id) else {
        ctx().set_error(GL_INVALID_OPERATION);
        return core::ptr::null_mut();
    };
    let size = buffer.data.len() as GLsizeiptr;
    glMapNamedBufferRange(id, 0, size, flags)
}

#[no_mangle]
pub extern "C" fn glMapBuffer(target: GLenum, access: GLenum) -> *mut GLvoid {
    bound(target).map_or(core::ptr::null_mut(), |id| glMapNamedBuffer(id, access))
}

#[no_mangle]
pub extern "C" fn glMapNamedBufferRange(
    id: GLuint,
    offset: GLintptr,
    length: GLsizeiptr,
    access: GLbitfield,
) -> *mut GLvoid {
    finish_vertices();
    let c = ctx();
    let result = if offset < 0 || length < 0 {
        Err(GL_INVALID_VALUE)
    } else {
        c.buffers
            .get_mut(id)
            .ok_or(GL_INVALID_OPERATION)
            .and_then(|b| b.map(offset as usize, length as usize, access))
    };
    match result {
        Ok(p) => p.cast(),
        Err(e) => {
            c.set_error(e);
            core::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "C" fn glMapBufferRange(
    target: GLenum,
    offset: GLintptr,
    length: GLsizeiptr,
    access: GLbitfield,
) -> *mut GLvoid {
    bound(target).map_or(core::ptr::null_mut(), |id| {
        glMapNamedBufferRange(id, offset, length, access)
    })
}

#[no_mangle]
pub extern "C" fn glFlushMappedNamedBufferRange(id: GLuint, offset: GLintptr, length: GLsizeiptr) {
    let c = ctx();
    if offset < 0 || length < 0 {
        return c.set_error(GL_INVALID_VALUE);
    }
    if let Err(e) = c
        .buffers
        .get_mut(id)
        .ok_or(GL_INVALID_OPERATION)
        .and_then(|b| b.flush(offset as usize, length as usize))
    {
        c.set_error(e);
    }
}

#[no_mangle]
pub extern "C" fn glFlushMappedBufferRange(target: GLenum, offset: GLintptr, length: GLsizeiptr) {
    if let Some(id) = bound(target) {
        glFlushMappedNamedBufferRange(id, offset, length);
    }
}

#[no_mangle]
pub extern "C" fn glUnmapNamedBuffer(id: GLuint) -> GLboolean {
    let c = ctx();
    if c.buffers
        .get_mut(id)
        .and_then(|b| b.mapping.take())
        .is_none()
    {
        c.set_error(GL_INVALID_OPERATION);
        return GL_FALSE;
    }
    GL_TRUE
}

#[no_mangle]
pub extern "C" fn glUnmapBuffer(target: GLenum) -> GLboolean {
    match bound(target) {
        Some(id) => glUnmapNamedBuffer(id),
        None => GL_FALSE,
    }
}

#[no_mangle]
pub extern "C" fn glGetNamedBufferPointerv(id: GLuint, pname: GLenum, out: *mut *mut GLvoid) {
    let c = ctx();
    if pname != GL_BUFFER_MAP_POINTER {
        return c.set_error(GL_INVALID_ENUM);
    }
    let Some(b) = c.buffers.get_mut(id) else {
        return c.set_error(GL_INVALID_OPERATION);
    };
    if !out.is_null() {
        let p = b.mapping.map_or(core::ptr::null_mut(), |m| {
            b.data.as_mut_ptr().wrapping_add(m.offset).cast()
        });
        unsafe {
            out.write(p);
        }
    }
}
