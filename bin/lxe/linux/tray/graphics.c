// SPDX-License-Identifier: MIT
// Test Mesa in a disposable process, before starting the application once.
// A failed driver can leave GLX initialized with only the indirect GL 1.2
// implementation. The application needs a fresh loader in that case.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static int zink(void) {
    return setenv("MESA_LOADER_DRIVER_OVERRIDE", "zink", 1) == 0 &&
           setenv("GALLIUM_DRIVER", "zink", 1) == 0;
}

// No mandatory Xlib or OpenGL dependency for the desktop session.
static int direct_context(void) {
    void *x = dlopen("libX11.so.6", RTLD_NOW);
    void *gl = dlopen("libGL.so.1", RTLD_NOW);
    if (!x || !gl) return 0;
    void *(*open_display)(const char *) = dlsym(x, "XOpenDisplay");
    int (*close_display)(void *) = dlsym(x, "XCloseDisplay");
    void **(*configs)(void *, int, const int *, int *) = dlsym(gl, "glXChooseFBConfig");
    void *(*create)(void *, void *, int, void *, int) = dlsym(gl, "glXCreateNewContext");
    unsigned long (*buffer)(void *, void *, const int *) = dlsym(gl, "glXCreatePbuffer");
    int (*bind)(void *, unsigned long, void *) = dlsym(gl, "glXMakeCurrent");
    const unsigned char *(*get)(unsigned) = dlsym(gl, "glGetString");
    void (*release)(void *, unsigned long) = dlsym(gl, "glXDestroyPbuffer");
    void (*destroy)(void *, void *) = dlsym(gl, "glXDestroyContext");
    if (!open_display || !close_display || !configs || !create || !buffer ||
        !bind || !get || !release || !destroy) return 0;
    void *display = open_display(NULL);
    if (!display) return 0;
    // A single off-screen pixel, without ever creating an application window.
    enum { DRAWABLE_TYPE = 0x8010, PBUFFER_BIT = 4, RGBA_TYPE = 0x8014,
           WIDTH = 0x8041, HEIGHT = 0x8040, RENDERER = 0x1f01 };
    int attributes[] = {DRAWABLE_TYPE, PBUFFER_BIT, 0}, count = 0;
    int dimensions[] = {WIDTH, 1, HEIGHT, 1, 0};
    void **choices = configs(display, 0, attributes, &count);
    void *context = choices && count ? create(display, choices[0], RGBA_TYPE, NULL, 1) : NULL;
    unsigned long surface = context ? buffer(display, choices[0], dimensions) : 0;
    int ok = 0;
    if (surface && bind(display, surface, context)) {
        const char *renderer = (const char *)get(RENDERER);
        ok = renderer && strcasestr(renderer, "zink");
        bind(display, 0, NULL);
    }
    if (surface) release(display, surface);
    if (context) destroy(display, context);
    close_display(display);
    return ok;
}

// A stalled driver may keep the child from handling its alarm.
static int probe_succeeded(pid_t pid) {
    struct timespec deadline, now;
    int status;
    int timed = clock_gettime(CLOCK_MONOTONIC, &deadline) == 0;
    if (timed) {
        deadline.tv_sec += 10;
        for (;;) {
            pid_t ended = waitpid(pid, &status, WNOHANG);
            if (ended == pid) return WIFEXITED(status) && WEXITSTATUS(status) == 0;
            if (ended < 0 && errno != EINTR) return -1;
            if (clock_gettime(CLOCK_MONOTONIC, &now) != 0) { timed = 0; break; }
            if (now.tv_sec > deadline.tv_sec ||
                (now.tv_sec == deadline.tv_sec && now.tv_nsec >= deadline.tv_nsec)) break;
            usleep(10000);
        }
    }
    kill(pid, SIGKILL);
    // Give the kernel a bounded chance to reap the probe before exec.
    for (int i = 0; i <= 20; ++i) {
        pid_t ended = waitpid(pid, &status, WNOHANG);
        if (ended == pid || (ended < 0 && errno != EINTR)) break;
        if (i < 20) usleep(10000);
    }
    return timed ? 0 : -1;
}

// Shared between launches of this user in this Linux root, only until reboot.
// Compare the registration number, not a process ID or the name of the card.
static unsigned long long generation(void) {
    const char *value = getenv("LXE_ZINK_SERVICE");
    if (!value) return 0;
    unsigned long long serial = 0;
    for (; *value; ++value) {
        unsigned digit = (unsigned)(*value - '0');
        if (digit > 9 || serial > (~0ULL - digit) / 10) {
            serial = 0;
            break;
        }
        serial = serial * 10 + digit;
    }
    unsetenv("LXE_ZINK_SERVICE");
    // A caller's alternate driver list says nothing about the default driver.
    if (getenv("LD_LIBRARY_PATH") || getenv("LD_PRELOAD") || getenv("LIBGL_DRIVERS_PATH") ||
        getenv("VK_ICD_FILENAMES") || getenv("VK_DRIVER_FILES") || getenv("VK_ADD_DRIVER_FILES"))
        return 0;
    return serial;
}

struct decision {
    unsigned long long serial, available;
};

static int previous_result(const char *path, unsigned long long serial) {
    struct stat st;
    if (lstat(path, &st) || !S_ISREG(st.st_mode) || st.st_uid != geteuid()) return -1;
    int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return -1;
    struct decision previous;
    int match = !fstat(fd, &st) && S_ISREG(st.st_mode) && st.st_uid == geteuid() &&
        st.st_size == sizeof previous && read(fd, &previous, sizeof previous) == sizeof previous &&
        previous.serial == serial && previous.available <= 1;
    close(fd);
    return match ? (int)previous.available : -1;
}

static void remember(const char *path, unsigned long long serial, int available) {
    struct decision result = { serial, available };
    char tmp[96];
    snprintf(tmp, sizeof tmp, "%s.%u", path, (unsigned)getpid());
    int fd = open(tmp, O_WRONLY | O_CLOEXEC | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    if (fd < 0) return;
    int ok = write(fd, &result, sizeof result) == sizeof result;
    if (close(fd) || !ok || rename(tmp, path)) unlink(tmp);
}

// env applies its assignments only after the session helper has run.
// Do not mix explicit overrides with the automatic renderer. Leave options
// that replace or remove environment entries to env itself.
static int custom_environment(char **args) {
    if (strcmp(*args, "/usr/bin/env") && strcmp(*args, "/bin/env")) return 0;
    for (++args; *args; ++args) {
        if (**args == '-') return 1;
        if (**args == '/' || !strchr(*args, '=')) break;
        static const char *const overrides[] = {"LIBGL_", "GALLIUM_", "MESA_", "VK_", "LD_"};
        for (size_t i = 0; i < sizeof overrides / sizeof overrides[0]; ++i) {
            if (!strncmp(*args, overrides[i], strlen(overrides[i]))) return 1;
        }
    }
    return 0;
}

void choose_graphics(char **args) {
    const char *request = getenv("LXE_TRY_ZINK");
    if (!request || strcmp(request, "1")) return;
    unsetenv("LXE_TRY_ZINK");
    unsigned long long serial = generation();
    if (custom_environment(args) || getenv("LIBGL_ALWAYS_SOFTWARE") || getenv("LIBGL_ALWAYS_INDIRECT") ||
        getenv("GALLIUM_DRIVER") || getenv("MESA_LOADER_DRIVER_OVERRIDE")) return;
    char path[64];
    snprintf(path, sizeof path, "/dev/shm/.lxe-zink-%u", (unsigned)geteuid());
    int previous = serial ? previous_result(path, serial) : -1;
    if (previous == 1 && zink()) return;
    if (previous == 0) {
        setenv("LIBGL_ALWAYS_SOFTWARE", "1", 1);
        return;
    }
    pid_t pid = fork();
    if (pid == 0) {
        sigset_t alarms;
        sigemptyset(&alarms);
        sigaddset(&alarms, SIGALRM);
        if (signal(SIGALRM, SIG_DFL) == SIG_ERR || sigprocmask(SIG_UNBLOCK, &alarms, NULL)) _exit(1);
        alarm(10);
        _exit(zink() && direct_context() ? 0 : 1);
    }
    if (pid > 0) {
        int result = probe_succeeded(pid);
        if (result >= 0 && serial) remember(path, serial, result);
        if (result > 0 && zink()) return;
    }
    unsetenv("GALLIUM_DRIVER");
    unsetenv("MESA_LOADER_DRIVER_OVERRIDE");
    setenv("LIBGL_ALWAYS_SOFTWARE", "1", 1);
    fputs("LXE: Zink unavailable, using software OpenGL\n", stderr);
}
