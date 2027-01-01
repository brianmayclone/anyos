// SPDX-License-Identifier: MIT
// Check the Android GLES loader, ANGLE's Vulkan backend and every pixel of a pbuffer.
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <android/log.h>
#include <string.h>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "PROBE", __VA_ARGS__)
#define REQUIRE(test) do { if (!(test)) { LOG("GLES failed: %s", #test); goto done; } } while (0)

static GLuint shader(GLenum type, const char *source) {
  GLuint id = glCreateShader(type);
  if (!id) return 0;
  glShaderSource(id, 1, &source, NULL);
  glCompileShader(id);
  GLint compiled = 0;
  glGetShaderiv(id, GL_COMPILE_STATUS, &compiled);
  if (compiled) return id;
  char message[256] = {0};
  glGetShaderInfoLog(id, sizeof message, NULL, message);
  LOG("GLES shader: %s", message);
  glDeleteShader(id);
  return 0;
}

int probe_gles(void) {
  enum { W = 16, H = 8 };
  const EGLint config_attrs[] = {
    EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
    EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
    EGL_SAMPLE_BUFFERS, 0, EGL_NONE
  };
  const EGLint surface_attrs[] = {EGL_WIDTH, W, EGL_HEIGHT, H, EGL_NONE};
  const EGLint context_attrs[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
  EGLConfig config;
  EGLint count;
  EGLSurface surface = EGL_NO_SURFACE;
  EGLContext context = EGL_NO_CONTEXT;
  GLuint program = 0, vertex = 0, fragment = 0, buffer = 0;
  int ok = 0;
  EGLDisplay display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
  REQUIRE(display != EGL_NO_DISPLAY && eglInitialize(display, NULL, NULL));
  REQUIRE(eglBindAPI(EGL_OPENGL_ES_API));
  REQUIRE(eglChooseConfig(display, config_attrs, &config, 1, &count) && count == 1);
  surface = eglCreatePbufferSurface(display, config, surface_attrs);
  REQUIRE(surface != EGL_NO_SURFACE);
  context = eglCreateContext(display, config, EGL_NO_CONTEXT, context_attrs);
  REQUIRE(context != EGL_NO_CONTEXT);
  REQUIRE(eglMakeCurrent(display, surface, surface, context));

  const char *renderer = (const char *)glGetString(GL_RENDERER);
  LOG("GLES renderer \"%s\"", renderer ? renderer : "");
  REQUIRE(renderer && strstr(renderer, "ANGLE") && strstr(renderer, "Vulkan"));
  vertex = shader(GL_VERTEX_SHADER,
      "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }");
  fragment = shader(GL_FRAGMENT_SHADER,
      "precision mediump float; void main() {"
      "  vec2 c = step(vec2(8.0, 4.0), gl_FragCoord.xy);"
      "  gl_FragColor = vec4(c, 1.0, 1.0); }");
  REQUIRE(vertex && fragment);
  program = glCreateProgram();
  REQUIRE(program);
  glAttachShader(program, vertex);
  glAttachShader(program, fragment);
  glBindAttribLocation(program, 0, "p");
  glLinkProgram(program);
  GLint linked = 0;
  glGetProgramiv(program, GL_LINK_STATUS, &linked);
  REQUIRE(linked);
  glUseProgram(program);

  // One triangle covers the entire surface. Read rows from the lower left.
  const GLfloat vertices[] = {-1, -1, 3, -1, -1, 3};
  glGenBuffers(1, &buffer);
  glBindBuffer(GL_ARRAY_BUFFER, buffer);
  glBufferData(GL_ARRAY_BUFFER, sizeof vertices, vertices, GL_STATIC_DRAW);
  glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, NULL);
  glEnableVertexAttribArray(0);
  glViewport(0, 0, W, H);
  glDrawArrays(GL_TRIANGLES, 0, 3);
  GLubyte pixels[H][W][4] = {0};
  glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, pixels);
  REQUIRE(glGetError() == GL_NO_ERROR);
  for (int y = 0; y < H; ++y) {
    for (int x = 0; x < W; ++x) {
      const GLubyte *p = pixels[y][x];
      if (p[0] != (x >= W / 2) * 255 || p[1] != (y >= H / 2) * 255 || p[2] != 255 || p[3] != 255) {
        LOG("GLES pixel %d,%d is %u,%u,%u,%u", x, y, p[0], p[1], p[2], p[3]);
        goto done;
      }
    }
  }
  ok = 1;
done:
  if (buffer) glDeleteBuffers(1, &buffer);
  if (program) glDeleteProgram(program);
  if (vertex) glDeleteShader(vertex);
  if (fragment) glDeleteShader(fragment);
  if (display != EGL_NO_DISPLAY) {
    eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    if (context != EGL_NO_CONTEXT) eglDestroyContext(display, context);
    if (surface != EGL_NO_SURFACE) eglDestroySurface(display, surface);
    eglTerminate(display);
  }
  eglReleaseThread();
  return ok;
}
