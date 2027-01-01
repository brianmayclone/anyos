// SPDX-License-Identifier: MIT
// msiexec.exe for both widths. It reads the command line of the Windows
// program and hands packages and properties to msi.dll. Other requests, such
// as repair or administrative images, are refused instead of ignored.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
#define CALL __stdcall
// Import libraries of both widths list the plain names.
#ifdef _M_IX86
#define NAME(name) __asm__("_" #name)
#else
#define NAME(name)
#endif
API W *CALL GetCommandLineW(void) NAME(GetCommandLineW);
API __declspec(noreturn) void CALL ExitProcess(U) NAME(ExitProcess);
API H CALL CreateThread(void *, uintptr_t, U(CALL *)(void *), void *, U, U *) NAME(CreateThread);
API int CALL CloseHandle(H) NAME(CloseHandle);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H) NAME(CreateFileW);
API int CALL WriteFile(H, const void *, U, U *, void *) NAME(WriteFile);
API int CALL WideCharToMultiByte(U, U, const W *, int, char *, int, const char *, int *) NAME(WideCharToMultiByte);
API U CALL MsiInstallProductW(const W *, const W *) NAME(MsiInstallProductW);
API U CALL MsiSetInternalUI(U, H *) NAME(MsiSetInternalUI);
API U CALL MsiConfigureProductExW(const W *, int, int, const W *) NAME(MsiConfigureProductExW);
API U CALL MsiOpenPackageW(const W *, U *) NAME(MsiOpenPackageW);
API U CALL MsiOpenProductW(const W *, U *) NAME(MsiOpenProductW);
API U CALL MsiGetPropertyW(U, const W *, W *, U *) NAME(MsiGetPropertyW);
API U CALL MsiCloseHandle(U) NAME(MsiCloseHandle);
API U CALL GetCurrentDirectoryW(U, W *) NAME(GetCurrentDirectoryW);
API U CALL GetLastError(void) NAME(GetLastError);
API U CALL WaitForSingleObject(H, U) NAME(WaitForSingleObject);
API int CALL GetExitCodeProcess(H, U *) NAME(GetExitCodeProcess);
API int CALL IsUserAnAdmin(void) NAME(IsUserAnAdmin);
API int CALL GetUserNameW(W *, U *) NAME(GetUserNameW);
typedef struct { U size, mask; H window; const W *verb, *file, *parameters, *directory; int show;
                 H instance; void *list; const W *class; H key; U hot; H icon, process; } Shell;
API int CALL ShellExecuteExW(Shell *) NAME(ShellExecuteExW);
typedef struct { U size, style; intptr_t (CALL *proc)(H, U, uintptr_t, intptr_t); int extra[2];
                 H instance, icon, cursor, brush; const W *menu, *name; H small; } Class;
typedef struct { H window; U message; uintptr_t w; intptr_t l; U time; int x, y; } Message;
typedef struct { int left, top, right, bottom; } Rect;
API uint16_t CALL RegisterClassExW(const Class *) NAME(RegisterClassExW);
API H CALL CreateWindowExW(U, const W *, const W *, U, int, int, int, int, H, H, H, void *) NAME(CreateWindowExW);
API intptr_t CALL DefWindowProcW(H, U, uintptr_t, intptr_t) NAME(DefWindowProcW);
API int CALL GetMessageW(Message *, H, U, U) NAME(GetMessageW);
API intptr_t CALL DispatchMessageW(const Message *) NAME(DispatchMessageW);
API int CALL PostMessageW(H, U, uintptr_t, intptr_t) NAME(PostMessageW);
API int CALL DestroyWindow(H) NAME(DestroyWindow);
API int CALL MessageBoxW(H, const W *, const W *, U) NAME(MessageBoxW);
API int CALL GetSystemMetrics(int) NAME(GetSystemMetrics);
API H CALL BeginPaint(H, void *) NAME(BeginPaint);
API int CALL EndPaint(H, const void *) NAME(EndPaint);
API int CALL FillRect(H, const Rect *, H) NAME(FillRect);
API int CALL DrawTextW(H, const W *, int, Rect *, U) NAME(DrawTextW);
API int CALL InvalidateRect(H, const Rect *, int) NAME(InvalidateRect);
API uintptr_t CALL SetTimer(H, uintptr_t, U, void *) NAME(SetTimer);
API H CALL CreateSolidBrush(U) NAME(CreateSolidBrush);
API int CALL SetBkMode(H, int) NAME(SetBkMode);
API U CALL SetTextColor(H, U) NAME(SetTextColor);

enum { BAD_COMMAND = 1639, NOT_IMPLEMENTED = 120, NOT_FOUND = 1619, REBOOT = 3010, DONE = 0x8000 };
enum { NONE, INSTALL, REMOVE };
static const W title[] = L"Windows Installer";
static W package[1024], properties[8193], product[256], code[64], logfile[1024];
static U length, status, step;
static int action, quiet, reduced, failed, report, machine;
static H back, track, bar;

static W lower(W c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int starts(const W *text, const W *word) {
    while (*word)
        if (lower(*text++) != *word++) return 0;
    return 1;
}
static int is(const W *text, const W *word) {
    U n = 0;
    while (word[n]) ++n;
    return starts(text, word) && !text[n];
}

// One argument with its quotes, as a property list needs them.
static int token(const W **at, W *out, U cap) {
    const W *p = *at;
    U n = 0;
    int quoted = 0;
    while (*p == ' ' || *p == '\t') ++p;
    if (!*p) return 0;
    for (; *p && (quoted || (*p != ' ' && *p != '\t')); ++p) {
        if (*p == '"') quoted = !quoted;
        if (n + 1 >= cap) { failed = 1; return 0; }
        out[n++] = *p;
    }
    out[n] = 0;
    *at = p;
    return 1;
}
static void unquote(W *text) {
    W *out = text;
    for (; *text; ++text)
        if (*text != '"') *out++ = *text;
    *out = 0;
}
// The value of an option follows directly or as the next argument.
static int value(const W **at, const W *rest, W *out, U cap) {
    if (*rest) {
        U n = 0;
        while (rest[n] && n + 1 < cap) { out[n] = rest[n]; ++n; }
        out[n] = 0;
        if (rest[n]) return 0;
    } else if (!token(at, out, cap)) {
        return 0;
    }
    unquote(out);
    return *out != 0;
}
static int assignment(const W *arg) {
    U n = 0;
    while (arg[n] == '_' || arg[n] == '.' || (lower(arg[n]) >= 'a' && lower(arg[n]) <= 'z') ||
           (n && arg[n] >= '0' && arg[n] <= '9')) ++n;
    return n && arg[n] == '=';
}

static U parse(const W *at) {
    static W arg[4096];
    if (!token(&at, arg, 4096)) return BAD_COMMAND; // The program itself.
    while (token(&at, arg, 4096)) {
        if (assignment(arg)) {
            U n = 0;
            if (length) properties[length++] = ' ';
            while (arg[n] && length < 8192) properties[length++] = arg[n++];
            if (arg[n]) return BAD_COMMAND;
            continue;
        }
        if (arg[0] != '/' && arg[0] != '-') return BAD_COMMAND;
        const W *option = arg + 1;
        if (is(option, L"quiet")) quiet = 1;
        else if (is(option, L"passive")) reduced = 1;
        else if (is(option, L"norestart") ||
                 is(option, L"promptrestart")) continue;
        else if (lower(*option) == 'q') {
            W kind = lower(option[1]);
            if (kind && kind != 'n' && kind != 'b' && kind != 'r' && kind != 'f') return BAD_COMMAND;
            // "+" ends with a message. The desktop passes it with the full interface.
            report = kind && option[2] == '+';
            quiet = !kind || kind == 'n';
            reduced = kind == 'b' || kind == 'r';
        } else if (is(option, L"package") || is(option, L"uninstall")) {
            if (action || !value(&at, L"", package, 1024)) return BAD_COMMAND;
            action = lower(*option) == 'p' ? INSTALL : REMOVE;
        } else if (is(option, L"log")) {
            if (!value(&at, L"", logfile, 1024)) return BAD_COMMAND;
        } else if (lower(*option) == 'l') {
            if (!value(&at, L"", logfile, 1024)) return BAD_COMMAND;
        } else if (lower(*option) == 'i' || lower(*option) == 'x') {
            if (action || !value(&at, option + 1, package, 1024)) return BAD_COMMAND;
            action = lower(*option) == 'i' ? INSTALL : REMOVE;
        } else {
            return NOT_IMPLEMENTED;
        }
    }
    return failed || !action ? BAD_COMMAND : 0;
}

// What the command line says about a property with one digit
static void given(const W *name, W *out) {
    U n = 0;
    while (name[n]) ++n;
    for (U i = 0, quoted = 0; i + n <= length; quoted ^= properties[i++] == '"')
        if (!quoted && (!i || properties[i - 1] == ' ') && starts(properties + i, name)) {
            const W *at = properties + i + n;
            while (*at == '"') ++at;
            *out = *at == ' ' ? 0 : *at;
        }
}
// A product code stands for the package that was kept when it was installed.
static void read_package(void) {
    U session = 0, size = 256;
    if (*package == '{' ? MsiOpenProductW(package, &session) : MsiOpenPackageW(package, &session)) return;
    if (MsiGetPropertyW(session, L"ProductName", product, &size)) *product = 0;
    W all[4] = {0}, own[4] = {0};
    size = 4;
    MsiGetPropertyW(session, L"ALLUSERS", all, &size);
    size = 4;
    MsiGetPropertyW(session, L"MSIINSTALLPERUSER", own, &size);
    given(L"allusers=", all);
    given(L"msiinstallperuser=", own);
    machine = *all == '1' || (*all == '2' && *own != '1');
    size = 64;
    if (MsiGetPropertyW(session, L"ProductCode", code, &size)) *code = 0;
    MsiCloseHandle(session);
}
static U perform(void) {
    // The full interface includes the package's own actions between dialogs.
    if (action == INSTALL && !quiet && !reduced) MsiSetInternalUI(5, 0);
    if (action == INSTALL) return MsiInstallProductW(package, length ? properties : 0);
    return MsiConfigureProductExW(*package == '{' ? package : code, 0, 2, length ? properties : 0);
}
static U CALL work(void *window) {
    status = perform();
    PostMessageW((H)window, DONE, 0, 0);
    return 0;
}

static intptr_t CALL procedure(H window, U message, uintptr_t w, intptr_t l) {
    static union { H dc; uint64_t space[16]; } paint;
    switch (message) {
    case 0x10: return 0; // The transaction cannot be interrupted.
    case 0x14: return 1;
    case 0x113:
        step = (step + 6) % 520;
        InvalidateRect(window, 0, 0);
        return 0;
    case 0x0f: {
        H dc = BeginPaint(window, &paint);
        Rect all = {0, 0, 460, 132}, head = {24, 20, 436, 46}, text = {24, 50, 436, 74};
        Rect line = {24, 94, 436, 100}, part = line;
        FillRect(dc, &all, back);
        SetBkMode(dc, 1);
        SetTextColor(dc, 0x202020);
        DrawTextW(dc, *product ? product : title, -1, &head, 0x8824);
        SetTextColor(dc, 0x606060);
        DrawTextW(dc, action == INSTALL ? L"Installing. This can take several minutes."
                                        : L"Removing. Please wait.", -1, &text, 0x8824);
        FillRect(dc, &line, track);
        part.left = 24 + (int)step - 108;
        part.right = part.left + 108;
        if (part.left < 24) part.left = 24;
        if (part.right > 436) part.right = 436;
        if (part.left < part.right) FillRect(dc, &part, bar);
        EndPaint(window, &paint);
        return 0;
    }
    default: return DefWindowProcW(window, message, w, l);
    }
}
static int show(void) {
    static Class type = {.size = sizeof(Class), .proc = procedure, .name = L"WxeInstaller"};
    back = CreateSolidBrush(0xffffff);
    track = CreateSolidBrush(0xe6e6e6);
    bar = CreateSolidBrush(0xd77800);
    if (!RegisterClassExW(&type)) return 0;
    int x = (GetSystemMetrics(0) - 460) / 2, y = (GetSystemMetrics(1) - 160) / 2;
    H window = CreateWindowExW(0, type.name, title, 0x10c00000, x, y, 466, 164, 0, 0, 0, 0);
    if (!window) return 0;
    H thread = CreateThread(0, 0, work, (void *)window, 0, 0);
    if (!thread) { DestroyWindow(window); return 0; }
    CloseHandle(thread);
    SetTimer(window, 1, 40, 0);
    static Message m;
    while (GetMessageW(&m, 0, 0, 0) > 0) {
        if (m.window == window && m.message == DONE) break;
        DispatchMessageW(&m);
    }
    DestroyWindow(window);
    return 1;
}

// An installation for all users needs an administrator. The same command runs
// again with these rights once somebody has agreed.
static int approved(void) {
    static W folder[1024];
    static W own[1024];
    const W *rest = GetCommandLineW();
    if (IsUserAnAdmin() || !token(&rest, own, 1024)) return 0;
    U n = GetCurrentDirectoryW(1024, folder);
    // In the same width: a package can hold libraries for one of them only.
#ifdef _M_IX86
    static const W self[] = L"C:\\Windows\\SysWOW64\\msiexec.exe";
#else
    static const W self[] = L"C:\\Windows\\System32\\msiexec.exe";
#endif
    Shell call = {.size = sizeof call, .mask = 0x40, .verb = L"runas", .file = self,
                  .parameters = rest, .directory = n && n < 1024 ? folder : 0, .show = 1};
    if (!ShellExecuteExW(&call)) {
        status = GetLastError() == 1223 ? 1602 : 1925; // cancelled, or no rights for all users
        return 1;
    }
    if (!call.process || WaitForSingleObject(call.process, 0xffffffff) || !GetExitCodeProcess(call.process, &status))
        status = 1603;
    ExitProcess(status);
}

static void log_text(H file, const W *text) {
    static char bytes[3072];
    U done;
    int n = WideCharToMultiByte(65001, 0, text, -1, bytes, sizeof bytes, 0, 0);
    if (n > 1) WriteFile(file, bytes, n - 1, &done, 0);
}
static void number(W *out, U n) {
    U digits = 1;
    for (U k = n; k >= 10; k /= 10) ++digits;
    out[digits] = 0;
    do out[--digits] = '0' + n % 10; while (n /= 10);
}
// "Name of the product" between two pieces of text.
static const W *sentence(const W *before, const W *after) {
    static W out[400];
    const W *parts[] = {before, *product ? product : L"this program", after};
    U n = 0;
    for (U i = 0; i < 3; ++i)
        for (const W *p = parts[i]; *p && n < 399; ++p) out[n++] = *p;
    out[n] = 0;
    return out;
}
// The account of approved installations, see windows_setup.rs. Somebody has
// agreed to this command or to the program that started it, and is not asked
// again.
static int runs_approved(void) {
    static const W account[] = L"windows-setup";
    W name[64];
    U n = 64, i = 0;
    if (!GetUserNameW(name, &n)) return 0;
    while (name[i] == account[i])
        if (!account[i++]) return 1;
    return 0;
}
// The dialogs of the package are not shown. A user who opened it is asked here.
static int agreed(void) {
    if (!report || quiet || reduced || runs_approved()) return 1;
    return MessageBoxW(0, action == INSTALL ? sentence(L"Do you want to install ", L"?\n\nInstall programs only from sources you trust.")
                                            : sentence(L"Do you want to remove ", L"?"), title, 0x24) == 6;
}
static const W *explain(void) {
    switch (status) {
    case NOT_FOUND: return L"The installation package could not be opened. Check that the file exists.";
    case 1605: return L"This product is not installed.";
    case 1612: return L"The files of this installation package are missing.";
    case 1620:
        // The product is known once the tables of the package could be read.
        return *code ? L"This package needs Windows Installer features that anyOS does not support yet."
                     : L"This installation package is damaged. Download it again and try once more.";
    case 1638: return L"Another version of this product is already installed. Remove it first, then install this one.";
    case BAD_COMMAND: return L"The command line is not valid.\n\nmsiexec /i package.msi [/qn] [/l*v log] [PROPERTY=value]\nmsiexec /x package.msi or {ProductCode} [/qn]";
    case NOT_IMPLEMENTED: return L"This Windows Installer option is not supported.";
    case 1925: return L"Only an administrator can install or remove this for all users.";
    default: return L"The installation could not be completed.";
    }
}

void mainCRTStartup(void) {
    status = parse(GetCommandLineW());
    if (!status) {
        read_package();
        if (action == REMOVE && *package != '{' && !*code) status = NOT_FOUND;
        else if (machine && approved()) {}
        else if (!agreed()) status = 1602;
        else if (quiet || !show()) status = perform();
    }
    if (*logfile) {
        H file = CreateFileW(logfile, 0x40000000, 1, 0, 2, 0x80, 0);
        if (file != (H)-1) {
            W digits[12];
            number(digits, status);
            log_text(file, action == REMOVE ? L"Removal of " : L"Installation of ");
            log_text(file, package);
            log_text(file, L"\r\nProduct: ");
            log_text(file, product);
            log_text(file, L"\r\nResult: ");
            log_text(file, digits);
            log_text(file, L"\r\n");
            CloseHandle(file);
        }
    }
    if (!quiet && status && status != REBOOT && status != 1602 && status != 1641)
        MessageBoxW(0, explain(), title, 0x10);
    else if (report && (!status || status == REBOOT))
        MessageBoxW(0, action == INSTALL ? sentence(L"", L" is installed.") : sentence(L"", L" was removed."), title, 0x40);
    ExitProcess(status);
}
