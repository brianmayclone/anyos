// Questions of the libraries about what an app may do. A device has services for them.
#include "services.h"
#include "sound.h"

#include <errno.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>

#include <atomic>
#include <string_view>

// Android lets an app raise its own threads back to normal priority. Without
// that right the request has no effect instead of ending the app.
EXPORT int setpriority(int which, id_t who, int value) {
  if (syscall(__NR_setpriority, which, who, value) && errno != EACCES && errno != EPERM) return -1;
  return 0;
}

// Any app may play sound. The user turns it down in the desktop.
V int may_play(void *, int, int, int, const void *) __asm__("_ZN7android13AppOpsManager19checkAudioOpNoThrowEiiiRKNS_8String16E");
int may_play(void *, int, int, int, const void *) { return 0; }
// The mixer asks the permission service of a device. An app needs to announce that
// it records. Whether it hears something is up to the user, see pcm_open.
static std::atomic<bool> may_record;
void axe_may_record(bool yes) { may_record = yes; }
static int record_right(const char16_t *right) {
  return may_record && !std::u16string_view(right).compare(u"android.permission.RECORD_AUDIO") ? 0 : 2;  // Granted or denied.
}
#define RIGHT(n, sym) V int n(void *, const char16_t **right, const void *, const void *, int) __asm__(sym); \
  int n(void *, const char16_t **right, const void *, const void *, int) { return record_right(*right); }
RIGHT(right_0, "_ZN7android10permission17PermissionChecker27checkPermissionForPreflightERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_1, "_ZN7android10permission17PermissionChecker41checkPermissionForPreflightFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_2, "_ZN7android10permission17PermissionChecker44checkPermissionForDataDeliveryFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
RIGHT(right_3, "_ZN7android10permission17PermissionChecker49checkPermissionForStartDataDeliveryFromDatasourceERKNS_8String16ERKNS_7content22AttributionSourceStateES4_i")
V int right_now(void *, int, int, const void *) __asm__("_ZN7android13AppOpsManager7checkOpEiiRKNS_8String16E");
int right_now(void *, int operation, int, const void *) { return operation == 27 && may_record ? 0 : 1; }  // OP_RECORD_AUDIO
// Apps in the background are not heard. There is no other app here.
V bool app_active(void *, unsigned, const void *) __asm__("_ZN7android15ActivityManager11isUidActiveEjRKNS_8String16E");
bool app_active(void *, unsigned, const void *) { return true; }
V int app_state(void *, unsigned, const void *) __asm__("_ZN7android15ActivityManager18getUidProcessStateEjRKNS_8String16E");
int app_state(void *, unsigned, const void *) { return 2; }  // PROCESS_STATE_TOP
V void right_end(void *, int, const void *) __asm__("_ZN7android10permission17PermissionChecker32finishDataDeliveryFromDatasourceEiRKNS_7content22AttributionSourceStateE");
void right_end(void *, int, const void *) {}
// A native program does not name itself, and the mixer silences whoever it
// cannot find. There is one app here.
V void app_packages(void *, unsigned, void *names) __asm__("_ZN7android20PermissionController17getPackagesForUidEjRNS_6VectorINS_8String16EEE");
void app_packages(void *, unsigned, void *names) {
  static auto text = (void (*)(void *, const char *))symbol("libutils.so", "_ZN7android8String16C1EPKc");
  static auto add = (ssize_t (*)(void *, const void *))symbol("libutils.so", "_ZN7android10VectorImpl3addEPKv");
  if (!text || !add) return;
  static void *name = [] { void *s = nullptr; text(&s, "app"); return s; }();
  add(names, &name);
}
// That right never changes. Watching it would wait for a missing service.
V void watch_right(void *, int, const void *, const void *) __asm__("_ZN7android13AppOpsManager17startWatchingModeEiRKNS_8String16ERKNS_2spINS_15IAppOpsCallbackEEE");
void watch_right(void *, int, const void *, const void *) {}
V void watch_right_with(void *, int, const void *, int, const void *) __asm__("_ZN7android13AppOpsManager17startWatchingModeEiRKNS_8String16EiRKNS_2spINS_15IAppOpsCallbackEEE");
void watch_right_with(void *, int, const void *, int, const void *) {}
V void unwatch_right(void *, const void *) __asm__("_ZN7android13AppOpsManager16stopWatchingModeERKNS_2spINS_15IAppOpsCallbackEEE");
void unwatch_right(void *, const void *) {}
