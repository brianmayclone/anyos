/* SPDX-License-Identifier: MIT
 * Draws without a window through Mesa's own driver and reads the picture back.
 * The library calls are declared here, so no headers of Mesa are needed. */
#include <drm/drm.h>
#include <drm/i915_drm.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

void *eglGetProcAddress(const char *);
void *eglGetDisplay(void *);
unsigned eglInitialize(void *, int *, int *);
unsigned eglBindAPI(unsigned);
unsigned eglChooseConfig(void *, const int *, void **, int, int *);
void *eglCreateContext(void *, void *, void *, const int *);
unsigned eglMakeCurrent(void *, void *, void *, void *);
int eglGetError(void);
const char *glGetString(unsigned);
unsigned glGetError(void);
void glGenTextures(int, unsigned *);
void glBindTexture(unsigned, unsigned);
void glTexImage2D(unsigned, int, int, int, int, int, unsigned, unsigned, const void *);
void glGenFramebuffers(int, unsigned *);
void glBindFramebuffer(unsigned, unsigned);
void glFramebufferTexture2D(unsigned, unsigned, unsigned, unsigned, int);
unsigned glCheckFramebufferStatus(unsigned);
void glViewport(int, int, int, int);
void glClearColor(float, float, float, float);
void glClear(unsigned);
unsigned glCreateShader(unsigned);
void glShaderSource(unsigned, int, const char *const *, const int *);
void glCompileShader(unsigned);
unsigned glCreateProgram(void);
void glAttachShader(unsigned, unsigned);
void glBindAttribLocation(unsigned, unsigned, const char *);
void glLinkProgram(unsigned);
void glGetProgramiv(unsigned, unsigned, int *);
void glUseProgram(unsigned);
void glVertexAttribPointer(unsigned, int, unsigned, unsigned char, int, const void *);
void glEnableVertexAttribArray(unsigned);
void glDrawArrays(unsigned, int, int);
void glFinish(void);
void glReadPixels(int, int, int, int, unsigned, unsigned, void *);

#define SIZE 64
static unsigned char picture[SIZE][SIZE][4];

static unsigned shader(unsigned type, const char *text)
{
	unsigned s = glCreateShader(type);
	glShaderSource(s, 1, &text, NULL);
	glCompileShader(s);
	return s;
}
#define NEED(what, good) do { \
	if (!(good)) { \
		printf("GLES cannot %s, EGL %x\n", what, eglGetError()); \
		return 2; \
	} \
} while (0)

/* Ask EGL which device backs the current display. Opening a fixed node
 * alone would also succeed when Mesa selected a different card. */
static int check_i915(void *display, unsigned expected)
{
	unsigned (*query)(void *, int, intptr_t *) = eglGetProcAddress("eglQueryDisplayAttribEXT");
	const char *(*device_string)(void *, int) = eglGetProcAddress("eglQueryDeviceStringEXT");
	intptr_t device = 0;
	if (!query || !device_string || !query(display, 0x322C /* EGL_DEVICE_EXT */, &device) || !device)
		return 0;
	const char *path = device_string((void *)device, 0x3377 /* EGL_DRM_RENDER_NODE_FILE_EXT */);
	if (!path || strcmp(path, "/dev/dri/renderD128"))
		return 0;
	int fd = open(path, O_RDWR | O_CLOEXEC);
	if (fd < 0)
		return 0;
	char name[16] = "";
	struct drm_version version = {.name = name, .name_len = sizeof(name) - 1};
	int id = 0;
	struct drm_i915_getparam param = {.param = I915_PARAM_CHIPSET_ID, .value = &id};
	int ok = !ioctl(fd, DRM_IOCTL_VERSION, &version) && !strcmp(name, "i915") &&
	         !ioctl(fd, DRM_IOCTL_I915_GETPARAM, &param);
	close(fd);
	if (ok)
		printf("GLES device: %s i915 8086:%04X\n", path, (unsigned)id);
	return ok && (unsigned)id == expected;
}

int main(int argc, char **argv)
{
	unsigned chip = 0;
	if (argc != 1) {
		if (argc != 3 || strcmp(argv[1], "--i915-chip") || strlen(argv[2]) != 4 ||
		    strspn(argv[2], "0123456789abcdefABCDEF") != 4 || !(chip = strtoul(argv[2], NULL, 16)))
			return 2;
	}
	static const int config[] = {0x3033, 1, 0x3040, 4, 0x3038}; /* pbuffer, ES2 */
	static const int version[] = {0x3098, 2, 0x3038};
	int major = 0, minor = 0, count = 0, linked = 0;
	void *chosen = NULL, *display = eglGetDisplay(NULL);
	setvbuf(stdout, NULL, _IOLBF, 0);
	NEED("start", eglInitialize(display, &major, &minor));
	NEED("bind OpenGL ES", eglBindAPI(0x30A0));
	NEED("choose a configuration", eglChooseConfig(display, config, &chosen, 1, &count) && count);
	void *context = eglCreateContext(display, chosen, NULL, version);
	NEED("create a context", context);
	NEED("use the context", eglMakeCurrent(display, NULL, NULL, context));
	if (chip && !check_i915(display, chip)) {
		printf("GLES cannot verify i915 chip %04X on the EGL render node\n", chip);
		return 2;
	}
	const char *renderer = (const char *)glGetString(0x1F01);
	if (!renderer || (chip && !strstr(renderer, "Mesa Intel(R)")))
		return 2;
	printf("GLES renderer: %s\nGLES version: %s\n", renderer,
	    (const char *)glGetString(0x1F02));

	unsigned texture, target;
	glGenTextures(1, &texture);
	glBindTexture(0x0DE1, texture);
	glTexImage2D(0x0DE1, 0, 0x1908, SIZE, SIZE, 0, 0x1908, 0x1401, NULL);
	glGenFramebuffers(1, &target);
	glBindFramebuffer(0x8D40, target);
	glFramebufferTexture2D(0x8D40, 0x8CE0, 0x0DE1, texture, 0);
	NEED("draw into a texture", glCheckFramebufferStatus(0x8D40) == 0x8CD5);
	glViewport(0, 0, SIZE, SIZE);

	/* Blue, with a green triangle over the lower left half. */
	unsigned program = glCreateProgram();
	glAttachShader(program, shader(0x8B31, "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }"));
	glAttachShader(program, shader(0x8B30, "precision mediump float; void main() { gl_FragColor = vec4(0.0, 1.0, 0.0, 1.0); }"));
	glBindAttribLocation(program, 0, "p");
	glLinkProgram(program);
	glGetProgramiv(program, 0x8B82, &linked);
	NEED("link the shaders", linked);
	static const float corners[] = {-1, -1, 1, -1, -1, 1};
	glUseProgram(program);
	glVertexAttribPointer(0, 2, 0x1406, 0, 0, corners);
	glEnableVertexAttribArray(0);
	glClearColor(0, 0, 1, 1);
	glClear(0x4000);
	glDrawArrays(4, 0, 3);
	glFinish();
	unsigned submit_error = glGetError();
	printf("GLES submitted, error %x\n", submit_error);
	if (submit_error)
		return 2;
	glReadPixels(0, 0, SIZE, SIZE, 0x1908, 0x1401, picture);
	unsigned read_error = glGetError();
	int wrong = 0, checked = 0;
	for (int y = 0; y < SIZE; y++) {
		for (int x = 0; x < SIZE; x++) {
			static const unsigned char green[] = {0, 255, 0, 255}, blue[] = {0, 0, 255, 255};
			if (x + y == SIZE - 1) /* the edge itself may be either */
				continue;
			checked++;
			wrong += memcmp(picture[y][x], x + y < SIZE - 1 ? green : blue, 4) != 0;
		}
	}
	printf("GLES picture: %d of %d pixels wrong, error %x\n", wrong, checked, read_error);
	return read_error || wrong || checked != SIZE * (SIZE - 1);
}
