// SPDX-License-Identifier: MIT
// OpenGL 3.3 through WGL. Windows programs get their functions from the driver, so does this one.
#include "proof.h"
#include <GL/gl.h>
#include <GL/glext.h>
#include <GL/wglext.h>

const char API[] = "OpenGL";
#define FUNCTIONS(DO) DO(CREATESHADER, CreateShader) DO(SHADERSOURCE, ShaderSource) DO(COMPILESHADER, CompileShader) \
    DO(GETSHADERIV, GetShaderiv) DO(GETSHADERINFOLOG, GetShaderInfoLog) DO(CREATEPROGRAM, CreateProgram) \
    DO(ATTACHSHADER, AttachShader) DO(LINKPROGRAM, LinkProgram) DO(GETPROGRAMIV, GetProgramiv) \
    DO(GETPROGRAMINFOLOG, GetProgramInfoLog) DO(USEPROGRAM, UseProgram) DO(GETUNIFORMLOCATION, GetUniformLocation) \
    DO(UNIFORMMATRIX4FV, UniformMatrix4fv) DO(UNIFORM1UI, Uniform1ui) DO(GENVERTEXARRAYS, GenVertexArrays) \
    DO(BINDVERTEXARRAY, BindVertexArray) DO(GENFRAMEBUFFERS, GenFramebuffers) DO(BINDFRAMEBUFFER, BindFramebuffer) \
    DO(FRAMEBUFFERTEXTURE2D, FramebufferTexture2D) DO(CHECKFRAMEBUFFERSTATUS, CheckFramebufferStatus) \
    DO(BLITFRAMEBUFFER, BlitFramebuffer) DO(DRAWARRAYSINSTANCED, DrawArraysInstanced) DO(CLEARBUFFERFV, ClearBufferfv) \
    DO(FENCESYNC, FenceSync) DO(CLIENTWAITSYNC, ClientWaitSync) DO(DELETESYNC, DeleteSync)
#define DECLARE(type, name) static PFNGL##type##PROC gl##name;
FUNCTIONS(DECLARE)

static HWND target;
static HDC surface;
static HGLRC context;
static GLuint scene, work, scene_to, work_to;

// The shaders of cube.vert and the others, in the language of OpenGL 3.3
static const char CORNER[] = "#version 330 core\n"
    "uniform mat4 clip; out vec3 place; flat out uint what;\n"
    "const vec2 QUAD[6] = vec2[6](vec2(0, 0), vec2(1, 0), vec2(1, 1), vec2(0, 0), vec2(1, 1), vec2(0, 1));\n"
    "void main() {\n"
    "    uint id = uint(gl_VertexID), cube = uint(gl_InstanceID), face = id / 6u, axis = face / 2u, side = face & 1u;\n"
    "    vec2 q = QUAD[id % 6u]; float s = float(side);\n"
    "    vec3 p = axis == 0u ? vec3(s, q.x, q.y) : axis == 1u ? vec3(q.y, s, q.x) : vec3(q.x, q.y, s);\n"
    "    vec3 middle = (vec3(cube % 3u, cube / 3u % 3u, cube / 9u) - 1.0) * 1.6;\n"
    "    place = p; what = cube * 16u + axis * 4u + side * 2u;\n"
    "    gl_Position = clip * vec4(middle + p - 0.5, 1.0);\n"
    "}\n";
static const char CUBE[] = "#version 330 core\n"
    "in vec3 place; flat in uint what; out vec4 color;\n"
    "void main() {\n"
    "    uint n = what / 16u, axis = what / 4u % 4u;\n"
    "    vec2 q = axis == 0u ? place.yz : axis == 1u ? place.zx : place.xy;\n"
    "    ivec2 field = ivec2(floor(q * 4.0));\n"
    "    float light = ((what & 2u) != 0u ? 1.0 : 0.55) * (1.0 - 0.2 * float(axis)) * (((field.x + field.y) & 1) != 0 ? 0.5 : 1.0);\n"
    "    color = vec4((0.4 + 0.3 * vec3(n % 3u, n / 3u % 3u, n / 9u)) * light, 1.0);\n"
    "}\n";
static const char WHOLE[] = "#version 330 core\n"
    "void main() { gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0); }\n";
static const char CHAIN[] = "#version 330 core\n"
    "uniform uint rounds, seed; out uint result;\n"
    "void main() {\n"
    "    uint h = uint(gl_FragCoord.y) * 1024u + uint(gl_FragCoord.x) + seed;\n"
    "    for (uint i = 0u; i < rounds; i++) { h = h * 1664525u + 1013904223u; h ^= h >> 13; }\n"
    "    result = h;\n"
    "}\n";

static int well(const char *where) {
    const GLenum error = glGetError();
    if (error) say("FAIL OpenGL error %#x in %s", error, where);
    return !error;
}
static GLuint program(const char *corners, const char *points) {
    const char *const text[2] = {corners, points};
    const GLenum kind[2] = {GL_VERTEX_SHADER, GL_FRAGMENT_SHADER};
    const GLuint all = glCreateProgram();
    char why[400] = "";
    GLint good;
    for (int i = 0; i < 2; i++) {
        const GLuint one = glCreateShader(kind[i]);
        glShaderSource(one, 1, &text[i], NULL), glCompileShader(one), glGetShaderiv(one, GL_COMPILE_STATUS, &good);
        if (!good) return glGetShaderInfoLog(one, sizeof why, NULL, why), say("shader %s", why), 0;
        glAttachShader(all, one);
    }
    glLinkProgram(all), glGetProgramiv(all, GL_LINK_STATUS, &good);
    if (!good) return glGetProgramInfoLog(all, sizeof why, NULL, why), say("program %s", why), 0;
    return all;
}
static void attach(GLenum place, GLint inside, GLenum format, GLenum type, int w, int h) {
    GLuint picture;
    glGenTextures(1, &picture), glBindTexture(GL_TEXTURE_2D, picture);
    glTexImage2D(GL_TEXTURE_2D, 0, inside, w, h, 0, format, type, NULL);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glFramebufferTexture2D(GL_FRAMEBUFFER, place, GL_TEXTURE_2D, picture, 0);
}

int api_start(HWND window) {
    const PIXELFORMATDESCRIPTOR wanted = {.nSize = sizeof wanted, .nVersion = 1, .iPixelType = PFD_TYPE_RGBA, .cColorBits = 32,
                                          .dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER};
    const int version[] = {WGL_CONTEXT_MAJOR_VERSION_ARB, 3, WGL_CONTEXT_MINOR_VERSION_ARB, 3,
                           WGL_CONTEXT_PROFILE_MASK_ARB, WGL_CONTEXT_CORE_PROFILE_BIT_ARB, 0};
    target = window, surface = GetDC(window);
    const int format = ChoosePixelFormat(surface, &wanted);
    NEED(format && SetPixelFormat(surface, format, &wanted));
    HGLRC first = wglCreateContext(surface);
    NEED(first && wglMakeCurrent(surface, first));
    PFNWGLCREATECONTEXTATTRIBSARBPROC create = (void *)wglGetProcAddress("wglCreateContextAttribsARB");
    NEED(create && (context = create(surface, NULL, version)) && wglMakeCurrent(surface, context));
    wglDeleteContext(first);
#define FIND(type, name) NEED(gl##name = (void *)wglGetProcAddress("gl" #name));
    FUNCTIONS(FIND)
    PFNWGLSWAPINTERVALEXTPROC wait = (void *)wglGetProcAddress("wglSwapIntervalEXT");
    if (wait) wait(0);

    // OpenGL knows no numbers of a card. Mesa on Vulkan writes: zink Vulkan 1.4(NAME (DRIVER)).
    const char *renderer = (const char *)glGetString(GL_RENDERER), *open, *close;
    NEED(renderer);
    char name[160], more[200];
    snprintf(name, sizeof name, "%s", renderer);
    if (!strncmp(renderer, "zink ", 5) && (open = strchr(renderer, '(')) && (close = strrchr(renderer, '(')) > open + 1)
        snprintf(name, sizeof name, "%.*s", (int)(close - open - 2), open + 1);
    snprintf(more, sizeof more, "%s, %s", (const char *)glGetString(GL_VERSION), renderer);
    use_card(name, 0, 0, more);

    NEED((scene = program(CORNER, CUBE)) && (work = program(WHOLE, CHAIN)));
    GLuint none;
    glGenVertexArrays(1, &none), glBindVertexArray(none);
    glGenFramebuffers(1, &scene_to), glBindFramebuffer(GL_FRAMEBUFFER, scene_to);
    attach(GL_COLOR_ATTACHMENT0, GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, WIDTH, HEIGHT);
    attach(GL_DEPTH_ATTACHMENT, GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT, WIDTH, HEIGHT);
    NEED(glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE);
    glGenFramebuffers(1, &work_to), glBindFramebuffer(GL_FRAMEBUFFER, work_to);
    attach(GL_COLOR_ATTACHMENT0, GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, WORK_SIDE, WORK_SIDE);
    NEED(glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE);
    glDisable(GL_DITHER);
    return well("start");
}

int api_scene(float angle, uint32_t *pixels, int show) {
    const Constants k = constants(angle, 0);
    const float ground[4] = {0.05f, 0.1f, 0.2f, 1}, far_away = 1;
    glBindFramebuffer(GL_FRAMEBUFFER, scene_to), glViewport(0, 0, WIDTH, HEIGHT);
    glEnable(GL_DEPTH_TEST), glUseProgram(scene);
    glClearBufferfv(GL_COLOR, 0, ground), glClearBufferfv(GL_DEPTH, 0, &far_away);
    glUniformMatrix4fv(glGetUniformLocation(scene, "clip"), 1, GL_FALSE, k.clip);
    glDrawArraysInstanced(GL_TRIANGLES, 0, CORNERS, CUBES);
    if (pixels) {
        // The first row of OpenGL is the lowest one.
        uint32_t row[WIDTH];
        glReadPixels(0, 0, WIDTH, HEIGHT, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
        for (int y = 0; y < HEIGHT / 2; y++) {
            uint32_t *a = pixels + y * WIDTH, *b = pixels + (HEIGHT - 1 - y) * WIDTH;
            memcpy(row, a, sizeof row), memcpy(a, b, sizeof row), memcpy(b, row, sizeof row);
        }
    }
    if (show) {
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glBlitFramebuffer(0, 0, WIDTH, HEIGHT, 0, 0, WIDTH, HEIGHT, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        NEED(SwapBuffers(surface));
    }
    return well("scene");
}

int api_work(uint32_t rounds, uint32_t seed, uint32_t *pixels) {
    glBindFramebuffer(GL_FRAMEBUFFER, work_to), glViewport(0, 0, WORK_SIDE, WORK_SIDE);
    glDisable(GL_DEPTH_TEST), glUseProgram(work);
    glUniform1ui(glGetUniformLocation(work, "rounds"), rounds), glUniform1ui(glGetUniformLocation(work, "seed"), seed);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    if (pixels) {
        glReadPixels(0, 0, WORK_SIDE, WORK_SIDE, GL_RED_INTEGER, GL_UNSIGNED_INT, pixels);
    } else {
        GLsync end = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
        const GLenum came = glClientWaitSync(end, GL_SYNC_FLUSH_COMMANDS_BIT, 20000000000ull);
        glDeleteSync(end);
        NEED(came == GL_ALREADY_SIGNALED || came == GL_CONDITION_SATISFIED);
    }
    return well("work");
}

void api_end(void) {
    if (context) wglMakeCurrent(NULL, NULL), wglDeleteContext(context);
    if (surface) ReleaseDC(target, surface);
}
