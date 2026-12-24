// Calls that go from one process to another on a device. Here both are the same.
#include "display.h"
#include "services.h"

#include <jni.h>
#include <pthread.h>
#include <stdlib.h>

#include <condition_variable>
#include <deque>
#include <mutex>
#include <thread>

// A request for the media player starts with the name of its interface, which
// the receiving process would take off. Here both are the same process.
V int player_invoke(void *, const void *request, void *reply) __asm__("_ZN7android11MediaPlayer6invokeERKNS_6ParcelEPS1_");
int player_invoke(void *player, const void *request, void *reply) {
  static auto invoke = (int (*)(void *, const void *, void *))symbol("libmedia.so", "_ZN7android11MediaPlayer6invokeERKNS_6ParcelEPS1_");
  static auto rewind = (void (*)(const void *, size_t))symbol("libbinder.so", "_ZNK7android6Parcel15setDataPositionEm");
  static auto skip = (bool (*)(const void *, const void *, void *))symbol("libbinder.so", "_ZNK7android6Parcel16enforceInterfaceERKNS_8String16EPNS_14IPCThreadStateE");
  static auto text = (void (*)(void *, const char *))symbol("libutils.so", "_ZN7android8String16C1EPKc");
  if (!invoke) return -38;
  if (rewind && skip && text) {
    static void *name = [] { void *s = nullptr; text(&s, "android.media.IMediaPlayer"); return s; }();
    rewind(request, 0);
    if (!skip(request, &name, nullptr)) rewind(request, 0);
  }
  return invoke(player, request, reply);
}

// The mixer tells a recording or a player its device while the start of the same
// one waits for the mixer. Between two processes this would never wait. The
// recorder calls from threads of its own, where no Java code can run.
struct DeviceNews { void (*tell)(void *, int, int, int); void *who; int a, b, c; };
static void device_news(DeviceNews news) {
  static auto &lock = *new std::mutex;
  static auto &wake = *new std::condition_variable;
  static auto &all = *new std::deque<DeviceNews>;
  if (!news.tell) return;
  hold(news.who);
  std::lock_guard g(lock);
  static bool started = [] {
    std::thread([] {
      pthread_setname_np(pthread_self(), "axe-device");
      JNIEnv *env;
      axe_vm()->AttachCurrentThreadAsDaemon(&env, nullptr);
      for (;;) {
        DeviceNews n;
        {
          std::unique_lock u(lock);
          wake.wait(u, [] { return !all.empty(); });
          n = all.front();
          all.pop_front();
        }
        n.tell(n.who, n.a, n.b, n.c);
        ref_release((char *)n.who + (*(intptr_t **)n.who)[-3], n.who);
      }
    }).detach();
    return true;
  }();
  (void)started;
  all.push_back(news);
  wake.notify_one();
}
#define DEVICE_NEWS(n, library, sym) V void n(void *, int, int, int) __asm__(sym); \
  void n(void *who, int a, int b, int c) { \
    static auto tell = (decltype(&n))symbol(library, sym); \
    device_news({tell, who, a, b, c}); \
  }
DEVICE_NEWS(record_device, "libaudioclient.so", "_ZN7android11AudioRecord19onAudioDeviceUpdateEii")
DEVICE_NEWS(track_device, "libaudioclient.so", "_ZN7android10AudioTrack19onAudioDeviceUpdateEii")
DEVICE_NEWS(recorder_event, "libmedia.so", "_ZN7android13MediaRecorder6notifyEiii")

// The player calls back from its own thread while the app may hold the lock of
// the player object and wait for an answer. Between two processes a callback
// never waits, and neither may it here: one thread passes them on in order.
struct PlayerEvent { void *player; int message, ext1, ext2; void *parcel; };
V void player_notify(void *, int, int, int, const void *) __asm__("_ZN7android11MediaPlayer6notifyEiiiPKNS_6ParcelE");
void player_notify(void *player, int message, int ext1, int ext2, const void *parcel) {
  static auto parcel_new = (void (*)(void *))symbol("libbinder.so", "_ZN7android6ParcelC1Ev");
  static auto parcel_end = (void (*)(void *))symbol("libbinder.so", "_ZN7android6ParcelD1Ev");
  static auto parcel_size = (size_t (*)(const void *))symbol("libbinder.so", "_ZNK7android6Parcel8dataSizeEv");
  static auto parcel_copy = (int (*)(void *, const void *, size_t, size_t))symbol("libbinder.so", "_ZN7android6Parcel10appendFromEPKS0_mm");
  static auto parcel_seek = (void (*)(const void *, size_t))symbol("libbinder.so", "_ZNK7android6Parcel15setDataPositionEm");
  static auto deliver = (decltype(&player_notify))symbol("libmedia.so", "_ZN7android11MediaPlayer6notifyEiiiPKNS_6ParcelE");
  static auto &lock = *new std::mutex;
  static auto &wake = *new std::condition_variable;
  static auto &events = *new std::deque<PlayerEvent>;
  if (!deliver) return;
  PlayerEvent event{player, message, ext1, ext2, nullptr};
  if (parcel && parcel_new && parcel_end && parcel_size && parcel_copy && parcel_seek) {
    parcel_new(event.parcel = calloc(1, 512));
    parcel_copy(event.parcel, parcel, 0, parcel_size(parcel));
    parcel_seek(event.parcel, 0);
  }
  hold(player);
  std::lock_guard g(lock);
  static bool started = [] {
    std::thread([] {
      pthread_setname_np(pthread_self(), "axe-player");
      JNIEnv *env;
      axe_vm()->AttachCurrentThreadAsDaemon(&env, nullptr);  // The app's listeners are Java objects.
      for (;;) {
        PlayerEvent e;
        {
          std::unique_lock u(lock);
          wake.wait(u, [] { return !events.empty(); });
          e = events.front();
          events.pop_front();
        }
        deliver(e.player, e.message, e.ext1, e.ext2, e.parcel);
        if (e.parcel) parcel_end(e.parcel), free(e.parcel);
        ref_release((char *)e.player + (*(intptr_t **)e.player)[-3], e.player);
      }
    }).detach();
    return true;
  }();
  (void)started;
  events.push_back(event);
  wake.notify_one();
}
