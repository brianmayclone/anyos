// Small, independent ARM64 framework checks. Run under an isolated MXE host.
#import <AppKit/AppKit.h>
#import <dispatch/dispatch.h>
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>

static dispatch_time_t deadline(void) {
    return dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC);
}

static int gcd(void) {
    dispatch_queue_t queue = dispatch_queue_create("mxe.test.serial", DISPATCH_QUEUE_SERIAL);
    dispatch_group_t group = dispatch_group_create();
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    if (!queue || !group || !done) return 11;
    __block int order = 0;
    for (int i = 1; i <= 4; i++) {
        dispatch_group_async(group, queue, ^{ order = order * 10 + i; });
    }
    dispatch_group_notify(group, queue, ^{ dispatch_semaphore_signal(done); });
    if (dispatch_semaphore_wait(done, deadline())) return 12;
    if (order != 1234) return 13;
    return 0;
}

// Serve one request inside the same private loopback namespace.
static int session(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in addr = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
    socklen_t len = sizeof addr;
    if (fd < 0 || bind(fd, (struct sockaddr *)&addr, len) || listen(fd, 1) ||
        getsockname(fd, (struct sockaddr *)&addr, &len)) return 21;
    dispatch_async(dispatch_get_global_queue(0, 0), ^{
        int client = accept(fd, NULL, NULL);
        close(fd);
        if (client < 0) return;
        char request[2048];
        size_t used = 0;
        while (used < sizeof request - 1) {
            ssize_t n = read(client, request + used, sizeof request - 1 - used);
            if (n <= 0) break;
            used += n;
            request[used] = 0;
            if (strstr(request, "\r\n\r\n")) {
                if (!strncmp(request, "GET /probe ", 11)) {
                    const char reply[] = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n42";
                    write(client, reply, sizeof reply - 1);
                }
                break;
            }
        }
        close(client);
    });
    NSString *url = [NSString stringWithFormat:@"http://127.0.0.1:%d/probe", ntohs(addr.sin_port)];
    __block int result = 0;
    [[NSURLSession.sharedSession dataTaskWithURL:[NSURL URLWithString:url]
        completionHandler:^(NSData *data, NSURLResponse *response, NSError *error) {
            int ok = !error && [(NSHTTPURLResponse *)response statusCode] == 200 &&
                     data.length == 2 && !memcmp(data.bytes, "42", 2);
            __atomic_store_n(&result, ok ? 1 : -1, __ATOMIC_RELEASE);
        }] resume];
    for (int i = 0; i < 500; i++) {
        int status = __atomic_load_n(&result, __ATOMIC_ACQUIRE);
        if (status) return status > 0 ? 0 : 22;
        [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.01]];
    }
    return 23;
}

// No desktop is connected. AppKit should report cancellation exactly once.
static int panel(void) {
    [NSApplication sharedApplication];
    NSOpenPanel *open = NSOpenPanel.openPanel;
    open.directoryURL = [NSURL fileURLWithPath:@"/tmp"];
    open.allowedFileTypes = @[@"txt"];
    open.allowsMultipleSelection = YES;
    if (!open.allowsMultipleSelection || ![open.allowedFileTypes.firstObject isEqual:@"txt"]) return 31;
    __block int answers = 0;
    [open beginWithCompletionHandler:^(NSModalResponse result) {
        answers += result == NSModalResponseCancel ? 1 : 100;
    }];
    if (!open.visible || answers) return 32;
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:.1]];
    if (answers != 1 || open.visible || open.URLs.count) return 33;
    NSSavePanel *save = NSSavePanel.savePanel;
    save.nameFieldStringValue = @"report.txt";
    if (![save.nameFieldStringValue isEqual:@"report.txt"]) return 34;
    if ([save runModal] != NSModalResponseCancel || save.visible || save.URL) return 35;
    return 0;
}

// Only run on the disposable desktop image with /picker/input.txt.
static int picker(void) {
    [NSApplication sharedApplication];
    NSURL *folder = [NSURL fileURLWithPath:@"/picker"];
    NSOpenPanel *open = NSOpenPanel.openPanel;
    open.directoryURL = folder;
    open.allowedFileTypes = @[@"txt"];
    if ([open runModal] != NSModalResponseOK) return 41;
    if (![open.URL.path isEqual:@"/picker/input.txt"]) return 42;
    NSSavePanel *save = NSSavePanel.savePanel;
    save.directoryURL = folder;
    save.nameFieldStringValue = @"report.txt";
    if ([save runModal] != NSModalResponseOK) return 43;
    if (![save.URL.path isEqual:@"/picker/report.txt"]) return 44;
    return 0;
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 2) return 2;
        int result = 2;
        if (!strcmp(argv[1], "gcd")) result = gcd();
        if (!strcmp(argv[1], "session")) result = session();
        if (!strcmp(argv[1], "panel")) result = panel();
        if (!strcmp(argv[1], "picker")) result = picker();
        if (!result) printf("PASS %s\n", argv[1]);
        return result;
    }
}
