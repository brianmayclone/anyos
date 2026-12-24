// Sound output and the microphone.
#include "sound.h"
#include "display.h"
#include "services.h"

#include <string.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#include <condition_variable>
#include <deque>
#include <mutex>

// The audio driver of Android writes 48 kHz stereo to a sound card. This one
// hands the frames to the mixer of the desktop. Without one, time still passes.
static long desktop_pcm(int request, const void *data = nullptr, size_t frames = 0) {
  return syscall(0x41595043, request, data, frames);
}
struct Output { bool device; int64_t due; bool in = false; };
static int64_t now_us() { timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1000000ll + t.tv_nsec / 1000; }
// The driver opens the input when an app starts to record. The desktop asks the
// user then. Until the sound comes, and without consent, there is silence.
// Sound arrives in uneven portions, so some is kept back.
static constexpr size_t RESERVE = 48000 * 4 / 25, HEARD = 48000 * 4 / 5;
static struct { std::mutex lock; std::condition_variable more; std::deque<char> sound; int readers; bool started; } microphone;
void axe_heard(const char *sound, size_t size) {
  std::lock_guard g(microphone.lock);
  auto &s = microphone.sound;
  if (microphone.readers) s.insert(s.end(), sound, sound + size);
  microphone.started = size && (microphone.started || s.size() >= RESERVE);
  // The clock of the device may be faster. One gap now and then disturbs less
  // than a tiny one every time.
  if (s.size() > HEARD) s.erase(s.begin(), s.end() - RESERVE);
  microphone.more.notify_all();
}
extern "C" {
V Output *pcm_open(unsigned, unsigned, unsigned flags, const void *) {
  constexpr unsigned IN = 0x10000000;
  if (flags & IN) {
    std::lock_guard g(microphone.lock);
    if (!microphone.readers++) {
      microphone.sound.clear();
      microphone.started = false;
      axe_record(true);
    }
    return new Output{true, 0, true};
  }
  return new Output{desktop_pcm(0) == 48000, 0};
}
V int pcm_is_ready(const Output *out) { return out != nullptr; }
V int pcm_prepare(Output *) { return 0; }
V const char *pcm_get_error(const Output *) { return "no sound device"; }
V int pcm_close(Output *out) {
  if (out && out->in) {
    std::lock_guard g(microphone.lock);
    if (!--microphone.readers) axe_record(false);
  }
  delete out;
  return 0;
}
V int pcm_readi(Output *in, void *data, unsigned frames) {
  if (!in || !in->in) return -ENODEV;
  const size_t size = (size_t)frames * 4;
  const int64_t length = frames * 1000000ll / 48000;
  // As fast as a real device, in silence as well.
  in->due = std::max(in->due + length, now_us() - 100000);
  if (const int64_t early = in->due - now_us(); early > 0) usleep(early);
  std::unique_lock g(microphone.lock);
  auto &s = microphone.sound;
  if (microphone.started && !microphone.more.wait_for(g, std::chrono::milliseconds(100), [&] { return s.size() >= size; }))
    microphone.started = false;  // Collects a reserve again.
  const size_t n = microphone.started ? size : 0;
  std::copy_n(s.begin(), n, (char *)data);
  s.erase(s.begin(), s.begin() + n);
  memset((char *)data + n, 0, size - n);
  return frames;
}
V int pcm_writei(Output *out, const void *data, unsigned frames) {
  if (!out || out->in) return -ENODEV;
  unsigned done = 0;
  for (int stalls = 0; out->device && done < frames && stalls < 100;) {
    long n = desktop_pcm(1, (const char *)data + done * 4, std::min(frames - done, 4096u));
    if (n < 0) out->device = false;
    else if (n) done += n, stalls = 0;
    else usleep(2000), stalls++;
  }
  if (!out->device) {
    int64_t now = now_us();
    out->due = std::max(out->due, now - 100000) + (frames - done) * 1000000ll / 48000;
    if (out->due > now) usleep(out->due - now);
  }
  return frames;
}
V void *mixer_open(unsigned) { static int none; return &none; }
V void mixer_close(void *) {}
V void *mixer_get_ctl_by_name(void *, const char *) { return nullptr; }
V unsigned mixer_ctl_get_num_values(const void *) { return 0; }
V int mixer_ctl_set_percent(void *, unsigned, int) { return 0; }
V int mixer_ctl_set_value(void *, unsigned, int) { return 0; }
// Thread groups of a device do not exist here. The driver gives up without its own.
V int set_sched_policy(int, int) { return 0; }
}
// An object of the same process has no process number (-1). The mixer asks for
// it before the first write to give the writing thread its priority.
struct DebugInfo { int32_t pid; uint64_t object; int32_t arch; };
V void **stream_info(void **out, void *stream, void **answer) __asm__("_ZN7android8hardware5audio4V7_110IStreamOut12getDebugInfoENSt3__18functionIFvRKNS_4hidl4base4V1_09DebugInfoEEEE");
void **stream_info(void **out, void *, void **answer) {
  DebugInfo info = {getpid(), 0, 1};
  // The call operator of a std::function: its object, then the seventh entry.
  if (void *target = answer[4]) (*(void (***)(void *, const DebugInfo *))target)[6](target, &info);
  memset(out, 0, 0x28);  // "No error".
  return out;
}
V void **input_info(void **out, void *stream, void **answer) __asm__("_ZN7android8hardware5audio4V7_09IStreamIn12getDebugInfoENSt3__18functionIFvRKNS_4hidl4base4V1_09DebugInfoEEEE");
void **input_info(void **out, void *stream, void **answer) { return stream_info(out, stream, answer); }

// Apps that record ask for the formats of the microphone first. The mixer knows
// them from the driver, which only the policy loads.
V int record_size(size_t *, unsigned, int, unsigned) __asm__("_ZN7android11AudioRecord16getMinFrameCountEPmj14audio_format_t20audio_channel_mask_t");
int record_size(size_t *frames, unsigned rate, int format, unsigned channels) {
  static auto ask = (decltype(&record_size))symbol("libaudioclient.so", "_ZN7android11AudioRecord16getMinFrameCountEPmj14audio_format_t20audio_channel_mask_t");
  void *policy = nullptr;
  lookup(&policy, u"media.audio_policy");
  return ask ? ask(frames, rate, format, channels) : -38;
}
