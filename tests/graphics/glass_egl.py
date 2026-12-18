"""Optional offscreen hardware test of the compositor fragment source on Linux.

Requires libEGL.so.1 and libGLESv2.so.2. No display, root, or device changes.
Exit 77 indicates no usable hardware EGLDevice. Does not test anyOS drivers.
"""
from ctypes import (CDLL, CFUNCTYPE, byref, c_char_p, c_float, c_int, c_void_p,
                    create_string_buffer)
from pathlib import Path

egl = CDLL("libEGL.so.1")
gl = CDLL("libGLESv2.so.2")
ptr, integer = c_void_p, c_int
egl.eglGetProcAddress.restype = ptr


def ext(name, ret, *args):
    addr = egl.eglGetProcAddress(name)
    if not addr:
        raise SystemExit(77)
    return CFUNCTYPE(ret, *args)(addr)


def devices():
    query = ext(b"eglQueryDevicesEXT", integer, integer, ptr, ptr)
    platform = ext(b"eglGetPlatformDisplayEXT", ptr, integer, ptr, ptr)
    handles = (ptr * 16)()
    count = integer()
    if not query(16, handles, byref(count)):
        return
    for device in handles[:count.value]:
        display = ptr(platform(0x313F, device, None))
        if display and egl.eglInitialize(display, None, None):
            try:
                yield display
            finally:
                egl.eglTerminate(display)


def context(display):
    # EGL_SURFACE_TYPE=PBUFFER_BIT, EGL_RENDERABLE_TYPE=OPENGL_ES2_BIT
    attrs = (integer * 7)(0x3033, 1, 0x3040, 4, 0x3021, 8, 0x3038)
    config, count = ptr(), integer()
    if not egl.eglChooseConfig(display, attrs, byref(config), 1, byref(count)) or not count.value:
        return False
    egl.eglCreateContext.restype = egl.eglCreatePbufferSurface.restype = ptr
    ctx = ptr(egl.eglCreateContext(display, config, None, (integer * 3)(0x3098, 2, 0x3038)))
    size = (integer * 5)(0x3057, W, 0x3056, H, 0x3038)
    surface = ptr(egl.eglCreatePbufferSurface(display, config, size))
    return ctx and surface and egl.eglMakeCurrent(display, surface, surface, ctx)


def shader(stage, source):
    handle = gl.glCreateShader(stage)
    gl.glShaderSource(handle, 1, byref(c_char_p(source)), None)
    gl.glCompileShader(handle)
    status = integer()
    gl.glGetShaderiv(handle, 0x8B81, byref(status))
    log = create_string_buffer(4096)
    gl.glGetShaderInfoLog(handle, len(log), None, log)
    assert status.value, log.value
    return handle


def render():
    program = gl.glCreateProgram()
    base = Path(__file__).resolve().parents[2] / "system/compositor/compositor/src"
    vertex = b"""attribute vec2 p; varying vec2 uv;
        void main(){ uv=0.5*p+0.5;gl_Position=vec4(p,0.,1.); }"""
    gl.glAttachShader(program, shader(0x8B31, vertex))
    gl.glAttachShader(program, shader(0x8B30, (base / "glass.frag").read_bytes()))
    gl.glBindAttribLocation(program, 0, b"p")
    gl.glLinkProgram(program)
    status = integer()
    gl.glGetProgramiv(program, 0x8B82, byref(status))
    assert status.value
    gl.glUseProgram(program)
    vertices = (c_float * 8)(-1, -1, 1, -1, -1, 1, 1, 1)
    gl.glVertexAttribPointer(0, 2, 0x1406, 0, 0, vertices)
    gl.glEnableVertexAttribArray(0)
    # A horizontal ramp with a hard vertical marker, plus a diffuse copy.
    for slot, name in enumerate((b"scene", b"frost")):
        texture = integer()
        gl.glGenTextures(1, byref(texture))
        gl.glActiveTexture(0x84C0 + slot)
        gl.glBindTexture(0x0DE1, texture)
        for key in (0x2800, 0x2801):
            gl.glTexParameteri(0x0DE1, key, 0x2601)
        ramp = b"".join(bytes((x, 255 if not slot and x < 12 else 32, 96, 255)) for x in range(W))
        gl.glTexImage2D(0x0DE1, 0, 0x1908, W, H, 0, 0x1908, 0x1401, ramp * H)
        gl.glUniform1i(gl.glGetUniformLocation(program, name), slot)

    def draw(px, dark, amount, motion, h=H, radius=20, py=0):
        gl.glViewport(0, 0, W, h)
        for name, vec in [(b"surface", (W, h, radius, dark)), (b"light", (px, py, amount, motion)),
                          (b"material", (0.20, 0, 0, 0))]:
            gl.glUniform4fv(gl.glGetUniformLocation(program, name), 1, (c_float * 4)(*vec))
        gl.glDrawArrays(5, 0, 4)
        buf = create_string_buffer(W * h * 4)
        gl.glReadPixels(0, 0, W, h, 0x1908, 0x1401, buf)
        assert not gl.glGetError()
        return buf.raw

    day = draw(0, 0, 1, 0)
    night = draw(0, 1, 1, 0)
    right = draw(W, 0, 1, 0)
    motion = draw(0, 0, 1, 1)
    flat = draw(0, 0, 0, 0)
    middle = (W * (H // 2) + W // 2) * 4
    dark_patch = (W * (H // 2) + 32) * 4
    assert day[dark_patch] > night[dark_patch] + 25
    assert day[middle:middle+4] == flat[middle:middle+4]
    for label, other in [("pointer", right), ("motion", motion), ("lens", flat)]:
        delta = sum(abs(a - b) > 2 for a, b in zip(day, other))
        print(label, "changed channels", delta)
        assert delta > 30

    # Along a straight edge the same ramp should bend further in a larger
    # pane, even if its corner radius is smaller. Keep lighting symmetric.
    def edge(h, radius):
        frame = draw(W / 2, 1, 1, 0, h, radius, h / 2)
        row = W * (h // 2) * 4
        return frame[row + 4], frame[row + 48]

    small = edge(48, 5)
    large = edge(96, 5)
    rounded = edge(96, 20)
    print("straight-edge ramp", small, large, rounded)
    assert large[0] > small[0] + 8
    assert large[1] > small[1] + 3
    assert all(abs(a - b) <= 1 for a, b in zip(rounded, large))


W, H = 256, 96
gl.glGetString.restype = c_char_p
tested = 0
for display in devices():
    if context(display):
        renderer = gl.glGetString(0x1F01)
        print(renderer)
        if any(s in renderer.lower() for s in (b"llvmpipe", b"softpipe", b"swiftshader", b"software")):
            continue
        render()
        tested += 1
if not tested:
    raise SystemExit(77)
