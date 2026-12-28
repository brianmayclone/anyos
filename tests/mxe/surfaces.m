// Pictures in memory that two processes share: this program starts itself as
// the other one.
#import <Foundation/Foundation.h>
#include <IOSurface/IOSurface.h>
#include <crt_externs.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
typedef struct { mach_msg_header_t head; mach_msg_body_t body; mach_msg_port_descriptor_t port; } Message;
extern kern_return_t bootstrap_look_up(mach_port_t, const char *, mach_port_t *), bootstrap_check_in(mach_port_t, const char *, mach_port_t *); extern mach_port_t bootstrap_port;

static int other(const char *name) {
  mach_port_t to = 0; if (bootstrap_look_up(bootstrap_port, name, &to)) return 1;
  IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @64, (id)kIOSurfaceHeight: @32, (id)kIOSurfacePixelFormat: @((int)'420v'), (id)kIOSurfacePlaneInfo: @[
      @{(id)kIOSurfacePlaneWidth: @64, (id)kIOSurfacePlaneHeight: @32, (id)kIOSurfacePlaneBytesPerElement: @1}, @{(id)kIOSurfacePlaneWidth: @32, (id)kIOSurfacePlaneHeight: @16, (id)kIOSurfacePlaneBytesPerElement: @2}]});
  if (!s) return 2;
  ((char *)IOSurfaceGetBaseAddressOfPlane(s, 1))[5] = 77; IOSurfaceIncrementUseCount(s);
  Message m = {.head = {.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSG_TYPE_COPY_SEND, .msgh_size = sizeof m, .msgh_remote_port = to, .msgh_id = (int)IOSurfaceGetID(s)}, .body = {1}, .port = {.name = IOSurfaceCreateMachPort(s), .disposition = MACH_MSG_TYPE_MOVE_SEND}};
  if (mach_msg(&m.head, MACH_SEND_MSG, sizeof m, 0, 0, 0, 0)) return 3;
  for (int i = 0; i < 5000 && IOSurfaceIsInUse(s); i++) usleep(1000); // until the other one has it
  return ((char *)IOSurfaceGetBaseAddress(s))[3] == 55 && IOSurfaceGetSeed(s) == 1 ? 40 : 4;
}

int main(int argc, char **argv) { @autoreleasepool {
  if (argc > 1) return other(argv[1]);
  IOSurfaceRef own = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @10, (id)kIOSurfaceHeight: @4}); CHECK(own && IOSurfaceGetID(own) && IOSurfaceGetPlaneCount(own) == 0 && IOSurfaceGetWidthOfPlane(own, 0) == 10 && !IOSurfaceGetWidthOfPlane(own, 1));
  IOSurfaceRef found = IOSurfaceLookup(IOSurfaceGetID(own)); CHECK(found == own); CFRelease(found); mach_port_t p = IOSurfaceCreateMachPort(own); found = IOSurfaceLookupFromMachPort(p); CHECK(p && found == own); CFRelease(found); mach_port_deallocate(mach_task_self(), p);
  IOSurfaceID n = IOSurfaceGetID(own); CFRelease(own); CHECK(!IOSurfaceLookup(n)); CHECK(!IOSurfaceLookupFromMachPort(mach_task_self())); CHECK(!IOSurfaceLookupFromMachPort(0));
  CHECK(!IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @8, (id)kIOSurfaceHeight: @8, (id)kIOSurfaceAllocSize: @100, (id)kIOSurfacePlaneInfo: @[@{(id)kIOSurfacePlaneWidth: @64, (id)kIOSurfacePlaneHeight: @32}]}));

  // Who locks a picture waits for the graphics card, but not for ever.
  extern void MXESurfaceBegin(IOSurfaceRef), MXESurfaceEnd(IOSurfaceRef); IOSurfaceRef b = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @8, (id)kIOSurfaceHeight: @8}); MXESurfaceBegin(b);
  dispatch_after(dispatch_time(0, 100000000), dispatch_get_global_queue(0, 0), ^{ ((char *)IOSurfaceGetBaseAddress(b))[0] = 9; MXESurfaceEnd(b); }); CHECK(!IOSurfaceLock(b, 1, NULL) && ((char *)IOSurfaceGetBaseAddress(b))[0] == 9); IOSurfaceUnlock(b, 1, NULL);
  MXESurfaceBegin(b); NSTimeInterval t0 = [NSDate timeIntervalSinceReferenceDate]; CHECK(!IOSurfaceLock(b, 1, NULL)); NSTimeInterval t1 = [NSDate timeIntervalSinceReferenceDate]; CHECK(t1 - t0 > .5 && t1 - t0 < 20); CHECK(!IOSurfaceLock(b, 1, NULL) && [NSDate timeIntervalSinceReferenceDate] - t1 < .5); MXESurfaceEnd(b); CFRelease(b);
  char name[64]; snprintf(name, sizeof name, "org.anyos.test.surfaces.%d", getpid()); mach_port_t service = 0; CHECK(!bootstrap_check_in(bootstrap_port, name, &service));
  pid_t child = 0; char *args[] = {argv[0], name, NULL}; CHECK(!posix_spawn(&child, argv[0], NULL, NULL, args, *_NSGetEnviron()));
  union { Message m; char room[256]; } u = {}; CHECK(!mach_msg(&u.m.head, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof u, service, 15000, 0));
  IOSurfaceRef s = IOSurfaceLookupFromMachPort(u.m.port.name); CHECK(s && (int)IOSurfaceGetID(s) == u.m.head.msgh_id); if (!s) return 1;
  CHECK(IOSurfaceGetPixelFormat(s) == '420v' && IOSurfaceGetWidth(s) == 64 && IOSurfaceGetPlaneCount(s) == 2 && IOSurfaceGetHeightOfPlane(s, 1) == 16 && IOSurfaceGetBytesPerRowOfPlane(s, 1) == 64 && IOSurfaceGetBytesPerElementOfPlane(s, 1) == 2);
  CHECK((char *)IOSurfaceGetBaseAddressOfPlane(s, 1) - (char *)IOSurfaceGetBaseAddress(s) == 64 * 32 && ((char *)IOSurfaceGetBaseAddressOfPlane(s, 1))[5] == 77);
  IOSurfaceRef same = IOSurfaceLookup(IOSurfaceGetID(s)); CHECK(same == s); CFRelease(same); CHECK(IOSurfaceIsInUse(s));
  IOSurfaceLock(s, 0, NULL); ((char *)IOSurfaceGetBaseAddress(s))[3] = 55; IOSurfaceUnlock(s, 0, NULL); IOSurfaceDecrementUseCount(s);
  int status = 0; waitpid(child, &status, 0); CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 40);
  CHECK(((char *)IOSurfaceGetBaseAddress(s))[3] == 55); CFRelease(s); mach_port_deallocate(mach_task_self(), u.m.port.name); // stays after the end of its maker
  printf("surfaces: %d checks, %d failures\n", checks, failures); return failures != 0;
} }
