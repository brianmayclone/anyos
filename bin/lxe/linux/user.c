// SPDX-License-Identifier: MIT
// Freestanding Linux x86-64 ELF for LXE. Keep the privilege drop independent
// of the installed distribution, account database, libc and shell.
enum {
    SYS_write = 1, SYS_lstat = 6, SYS_access = 21, SYS_execve = 59, SYS_exit = 60,
    SYS_getcwd = 79, SYS_chdir = 80, SYS_mkdir = 83,
    SYS_umask = 95, SYS_getuid = 102, SYS_getgid = 104,
    SYS_getgroups = 115, SYS_setgroups = 116, SYS_setresuid = 117,
    SYS_getresuid = 118, SYS_setresgid = 119, SYS_getresgid = 120,
    SYS_prctl = 157, PR_SET_NO_NEW_PRIVS = 38, EEXIST = 17,
    // See handlers/commands.rs in the kernel.
    SYS_aos = 0x4159434d, OWN_NAME = 4,
};

// The kernel lets only programs that LXE started for root change to this user.
// No account can have its number, see linux_admin.rs in the kernel.
enum { ADMINISTRATOR = 59999 };

static long call(long number, long a, long b, long c) {
    // PR_SET_NO_NEW_PRIVS requires both remaining arguments to be zero.
    register long d __asm__("r10") = 0;
    register long e __asm__("r8") = 0;
    __asm__ volatile ("syscall" : "+a"(number)
                      : "D"(a), "S"(b), "d"(c), "r"(d), "r"(e)
                      : "rcx", "r11", "memory", "cc");
    return number;
}

__attribute__((noreturn)) static void die(const char *text) {
    long len = 0;
    while (text[len]) ++len;
    call(SYS_write, 2, (long)text, len);
    call(SYS_exit, 126, 0, 0);
    __builtin_unreachable();
}

static int ids_match(long syscall, unsigned expected) {
    unsigned real, effective, saved;
    return call(syscall, (long)&real, (long)&effective, (long)&saved) == 0 &&
           real == expected && effective == expected && saved == expected;
}

static int starts_with(const char *s, const char *prefix) {
    while (*prefix)
        if (*s++ != *prefix++) return 0;
    return 1;
}

static int digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    return c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
}

// anyOS divides a command line at its spaces. The name of a file that the user
// opens comes as anyos-file:/a%20b, also behind an option like --file=, see
// libs/liblxecore/src/desktop/documents.rs. The program gets the real name.
static void real_name(char *arg) {
    static const char mark[] = "anyos-file:/";
    if (*arg == '-') {
        while (*arg && *arg != '=') ++arg;
        if (*arg) ++arg;
    }
    if (!starts_with(arg, mark)) return;
    const char *from = arg + sizeof(mark) - 2;
    while (*from) {
        int high = *from == '%' ? digit(from[1]) : -1;
        int low = high < 0 ? -1 : digit(from[2]);
        if (low < 0) {
            *arg++ = *from++;
        } else {
            *arg++ = (char)(high * 16 + low);
            from += 3;
        }
    }
    *arg = 0;
}

// Whether an argument, also one like --file=NAME, means an existing file in
// the working directory.
static int names_relative_file(char **args) {
    for (; *args; ++args) {
        const char *name = *args;
        if (*name == '-') {
            while (*name && *name != '=') ++name;
            if (*name) ++name;
        }
        if (*name && *name != '/' && !call(SYS_access, (long)name, 0, 0)) return 1;
    }
    return 0;
}

// Each suffix has space for a 16-bit LXE identity and a terminator.
static void append_id(char *s, unsigned id) {
    while (*s) ++s;
    char digits[5];
    unsigned n = 0;
    do { digits[n++] = '0' + id % 10; } while ((id /= 10));
    while (n) *s++ = digits[--n];
    *s = 0;
}

static int private_directory(const char *path, unsigned uid) {
    long result = call(SYS_mkdir, (long)path, 0700, 0);
    // Linux x86-64 struct stat has st_mode at offset 24 and st_uid at 28.
    // Reject symlinks, foreign owners and group/world-accessible directories.
    unsigned st[36] __attribute__((aligned(8)));
    return (!result || result == -EEXIST) &&
           !call(SYS_lstat, (long)path, (long)st, 0) &&
           (st[6] & 0170777) == 0040700 && st[7] == uid;
}

__asm__(".global _start\n_start: mov %rsp,%rdi; call launch; ud2");

__attribute__((noreturn)) void launch(long *stack) {
    long argc = stack[0];
    char **argv = (char **)(stack + 1);
    char **env = argv + argc + 1;
    if (argc < 2 || argv[1][0] != '/')
        die("lxe --user: expected an absolute Linux executable path\n");
    for (long i = 2; i < argc; ++i) real_name(argv[i]);

    unsigned caller = call(SYS_getuid, 0, 0, 0);
    unsigned uid = caller ? caller : ADMINISTRATOR;
    unsigned gid = caller ? call(SYS_getgid, 0, 0, 0) : ADMINISTRATOR;
    if (uid >= 65535 || !gid || gid >= 65535)
        die("lxe --user: invalid Linux user or group\n");
    if (!caller && (call(SYS_setgroups, 0, 0, 0) ||
                    call(SYS_setresgid, gid, gid, gid) ||
                    call(SYS_setresuid, uid, uid, uid)))
        die("lxe --user: cannot drop root credentials. Does an account have the number 59999?\n");

    unsigned group = 0;
    long count = call(SYS_getgroups, 1, (long)&group, 0);
    if (!ids_match(SYS_getresuid, uid) || !ids_match(SYS_getresgid, gid) ||
        (count != 0 && !(caller && count == 1 && group == gid)) ||
        call(SYS_prctl, PR_SET_NO_NEW_PRIVS, 1, 0))
        die("lxe --user: failed to verify unprivileged credentials\n");

    // The folder keeps the number, the name of the account can change.
    char home[32] = "HOME=/home/lxe-";
    char user[48] = "USER=lxe-";
    char login[48] = "LOGNAME=lxe-";
    append_id(home, caller);
    append_id(user, caller);
    append_id(login, caller);
    char name[32];
    long length = call(SYS_aos, OWN_NAME, (long)name, sizeof name);
    if (length > 0 && length <= (long)sizeof name) {
        for (long i = 0; i < length; ++i) user[5 + i] = login[8 + i] = name[i];
        user[5 + length] = login[8 + length] = 0;
    }
    call(SYS_umask, 0077, 0, 0);
    if (!private_directory(home + 5, uid))
        die("lxe --user: private home directory unavailable\n");

    // A minimal Linux base has no login manager to provision /run/user.
    // Vulkan and desktop clients need a private place for runtime sockets.
    char runtime[64] = "XDG_RUNTIME_DIR=";
    char *dir = runtime + sizeof("XDG_RUNTIME_DIR=") - 1;
    char *end = dir;
    for (const char *s = home + 5; *s; ++s) *end++ = *s;
    for (const char *s = "/.runtime"; *s; ++s) *end++ = *s;
    if (!private_directory(dir, uid))
        die("lxe --user: private runtime directory unavailable\n");

    // A shared rootfs can have a read-only /tmp for unprivileged users.
    // Provide a private default for compilers and other POSIX tools.
    char temporary[64] = "TMPDIR=";
    char *tmp = temporary + sizeof("TMPDIR=") - 1;
    end = tmp;
    for (const char *s = dir; *s; ++s) *end++ = *s;
    for (const char *s = "/tmp"; *s; ++s) *end++ = *s;
    int custom_tmp = 0;
    unsigned size = 0, used = 0;
    int graphical = 0, session = 0, core_events = 0, qt_theme = 0, desktop = 0;
    while (env[size]) ++size;
    char *child_env[size + 9];
    for (char **p = env; *p; ++p) {
        if (starts_with(*p, "TMPDIR=")) {
            if (!(*p)[sizeof("TMPDIR=") - 1]) continue;
            custom_tmp = 1;
        }
        if (starts_with(*p, "GDK_CORE_DEVICE_EVENTS=")) core_events = 1;
        if (starts_with(*p, "QT_QPA_PLATFORMTHEME=")) qt_theme = 1;
        if (starts_with(*p, "XDG_CURRENT_DESKTOP=")) desktop = 1;
        if (starts_with(*p, "DISPLAY=") && (*p)[sizeof("DISPLAY=") - 1]) graphical = 1;
        if (starts_with(*p, "DBUS_SESSION_BUS_ADDRESS=") && (*p)[sizeof("DBUS_SESSION_BUS_ADDRESS=") - 1]) session = 1;
        if (starts_with(*p, "HOME=") || starts_with(*p, "USER=") ||
            starts_with(*p, "LOGNAME=") || starts_with(*p, "XDG_RUNTIME_DIR=")) continue;
        child_env[used++] = *p;
    }
    if (!custom_tmp) {
        if (!private_directory(tmp, uid))
            die("lxe --user: private temporary directory unavailable\n");
        child_env[used++] = temporary;
    }
    // lxegui cannot always fit this default in the 255-byte invocation.
    // Keep older GDK clients on core keyboard events without XKB.
    if (graphical && !core_events) child_env[used++] = "GDK_CORE_DEVICE_EVENTS=1";
    // Qt's generic Unix backend otherwise defaults to hicolor, which
    // provides application icons but no standard toolbar artwork. The
    // built-in gnome theme uses Adwaita without a desktop session.
    if (graphical && !qt_theme &&
        !call(SYS_access, (long)"/usr/share/icons/Adwaita/index.theme", 4, 0))
        child_env[used++] = "QT_QPA_PLATFORMTHEME=gnome";
    // Chromium and Electron only keep secrets in the keyring of a desktop
    // that they know. The first name is ours, the second one has the same
    // services: org.freedesktop.secrets and icons in the menu bar. With
    // GNOME, which has none, some programs do not show theirs.
    if (graphical && !desktop) child_env[used++] = "XDG_CURRENT_DESKTOP=anyOS:XFCE";
    child_env[used++] = home;
    child_env[used++] = user;
    child_env[used++] = login;
    child_env[used++] = runtime;
    child_env[used] = 0;
    // A launch from the desktop starts in "/", where the user cannot save.
    // Offer the home directory in file dialogs instead, also when the desktop
    // entry has options. Preserve explicit working directories and arguments
    // that name a file in "/". Allow room to distinguish "/" from "/x".
    char cwd[3];
    if (graphical && call(SYS_getcwd, (long)cwd, sizeof cwd, 0) == 2 && cwd[0] == '/' &&
        !names_relative_file(argv + 1) && call(SYS_chdir, (long)(home + 5), 0, 0))
        die("lxe --user: cannot enter the home directory\n");

    // LXE gives each GUI launch its own display. Start its bus after the
    // privilege drop and let dbus-run-session reap it when the app exits.
    // Reuse argv[0] so long desktop entries need no extra command-line space.
    static char runner[] = "/usr/bin/dbus-run-session";
    static char tray[] = "/usr/local/bin/lxe-tray-session";
    int own = graphical && !session && !starts_with(argv[1], runner);
    // The installer copies these files without the permission to execute
    // them, and they start without it. So ask only whether they exist.
    int helpers = own && !call(SYS_access, (long)tray, 0, 0) &&
        !call(SYS_access, (long)"/usr/local/bin/lxe-tray", 0, 0) &&
        !call(SYS_access, (long)"/usr/lib/x86_64-linux-gnu/libxcb.so.1", 0, 0);
    char *with_tray[argc + 2];
    with_tray[0] = runner;
    with_tray[1] = tray;
    for (long i = 1; i <= argc; ++i) with_tray[i + 1] = argv[i];
    if (own && !call(SYS_access, (long)runner, 0, 0) &&
        !call(SYS_access, (long)"/usr/bin/dbus-daemon", 0, 0) &&
        !call(SYS_access, (long)"/usr/share/dbus-1/session.conf", 0, 0)) {
        if (helpers) call(SYS_execve, (long)runner, (long)with_tray, (long)child_env);
        argv[0] = runner;
        call(SYS_execve, (long)runner, (long)argv, (long)child_env);
        die("lxe --user: cannot start D-Bus session\n");
    }
    // Sound does not need the bus. If this fails, the program starts without.
    if (helpers) call(SYS_execve, (long)tray, (long)(with_tray + 1), (long)child_env);
    call(SYS_execve, (long)argv[1], (long)(argv + 1), (long)child_env);
    die("lxe --user: cannot execute Linux program\n");
}
