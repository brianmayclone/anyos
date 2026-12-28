// Memory of the program behind buffers and textures, for drivers that cannot take it as it is.
#include "shared.h"
#include "copied.h"
#include <algorithm>
#include <atomic>
#include <new>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <vector>

namespace metal {
// ---- Buffers. The kernel of anyOS lets the pages of the program and those of the driver change places, see
// kernel/src/syscall/vulkan.rs. So the program and the card see the same memory, and nothing is copied later. The kernel
// brings the contents along. For memory with which that does not work see copied.cpp.
static std::mutex lock;
static std::map<uintptr_t, Buffer *> shared;  // by the address in the program
static std::atomic<bool> sharing{false};
// Memory that no buffer uses stays shared for a while, as programs take the same for the next picture. It goes back
// before the program unmaps it or makes a child, which would not have the pages of the card. Not memory of the heap,
// which goes its own ways.
extern "C" bool mi_is_in_heap_region(const void *p);
static std::vector<Buffer *> unused;  // the oldest first
static uint64_t unused_bytes;
static const uint64_t KEPT = 1ull << 30;

/// Whether the memory belongs to a file that is mapped nowhere else in this program. In sys/port/memory.rs.
extern "C" bool mxe_memory_of_file(const void *at, uint64_t bytes);
extern "C" bool mxe_memory_around(uintptr_t at, uint64_t bytes, uintptr_t *start, uint64_t *length);
static bool exchange(void *place, void *theirs, uint64_t bytes) { return syscall(0x4159564eL, place, theirs, bytes | mxe_memory_of_file(theirs, bytes), 0UL, 13UL, 0UL) == 1; }

/// Another buffer over a part of memory that is shared already.
static Buffer *part(Buffer *whole, uint64_t offset, uint64_t bytes) {
  Device *d = device(); auto *b = new (std::nothrow) Buffer; if (!b) return nullptr; b->bytes = b->room = bytes; b->kind = whole->kind; b->contents = static_cast<char *>(whole->contents) + offset;
  VkBufferCreateInfo i = buffer_info(bytes); VkMemoryRequirements r{};
  if (d->good(d->CreateBuffer(d->device, &i, nullptr, &b->buffer))) d->GetBufferMemoryRequirements(d->device, b->buffer, &r);
  if (!r.alignment || (whole->start + offset) % r.alignment || r.size > whole->room - offset || !d->good(d->BindBufferMemory(d->device, b->buffer, whole->memory, whole->start + offset))) { release(b); return nullptr; }
  VkBufferDeviceAddressInfo at{VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, nullptr, b->buffer}; b->address = d->GetBufferDeviceAddress(d->device, &at); b->whole = whole; whole->uses++; return b;
}

/// The program goes on with its own pages. They wait where the driver had put its memory.
static bool swap_back(Buffer *b, uint64_t from, uint64_t end) {
  return from >= end || exchange(static_cast<char *>(b->place) + from, static_cast<char *>(b->contents) + from, end - from);
}
static bool swap_all_back(Buffer *b) { bool back = true; uint64_t from = 0; for (auto [start, end] : b->gone) { back &= swap_back(b, from, start); from = end; } return back & swap_back(b, from, b->bytes); }
static void part_ways(Buffer *b) {
  const bool back = swap_all_back(b);
  shared.erase(uintptr_t(b->contents)); sharing = !shared.empty();
  if (!back) { fprintf(stderr, "MXE: the memory at %p stays with Metal\n", b->contents); return; }  // the program still uses it, so nobody else may get it
  b->contents = b->place; b->place = nullptr; b->gone.clear(); release(b);  // it may be kept for the next one, which starts with all of its pages
}
static void use(Buffer *b) { if (b->uses++) return; unused.erase(std::find(unused.begin(), unused.end(), b)); unused_bytes -= b->bytes; }
static void drop_unused(uint64_t most) { while (unused_bytes > most) { Buffer *b = unused.front(); use(b); part_ways(b); } }
static void unuse(Buffer *b) { if (--b->uses) return; if (!b->gone.empty() || mi_is_in_heap_region(b->contents)) { part_ways(b); return; } unused.push_back(b); unused_bytes += b->bytes; drop_unused(KEPT); }
/// Takes away what is unused in this range. False if something else is there.
static bool clear(uintptr_t at, uint64_t bytes) {
  for (;;) {
    Buffer *b = nullptr; auto next = shared.lower_bound(at); if (next != shared.end() && next->first < at + bytes) b = next->second; else if (next != shared.begin()) if (auto &[start, x] = *std::prev(next); at < start + x->bytes) b = x;
    if (!b) return true; if (b->uses) return false; use(b); part_ways(b);
  }
}
static Buffer *whole(uintptr_t at, uint64_t bytes) {
  if (!clear(at, bytes)) return nullptr;
  Buffer *b = buffer(bytes, nullptr, true); if (!b) return nullptr; void *place = b->contents; auto *theirs = reinterpret_cast<char *>(at);
  if (!exchange(place, theirs, bytes)) { release(b); return nullptr; }
  b->place = place; b->contents = theirs; shared[at] = b; sharing = true; return b;
}
/// The program gives this memory back. What Metal has of it stays usable for the card, but the program does not see it any more.
static void forget(uintptr_t at, uint64_t bytes) {
  if (!sharing) return; uintptr_t last = (at + bytes + 4095) & ~uintptr_t(4095); at &= ~uintptr_t(4095); clear(at, last - at);
  for (auto &[start, b] : shared) {
    if (start >= last || start + b->bytes <= at) continue; uint64_t from = std::max(at, start) - start, end = std::min<uint64_t>(last - start, b->bytes);
    // Only what is still shared changes places again, piece by piece.
    uint64_t next = from; auto g = b->gone.upper_bound(from); if (g != b->gone.begin()) if (auto p = std::prev(g); p->second >= from) { next = p->second; from = p->first; g = p; }
    for (; g != b->gone.end() && g->first <= end; g = b->gone.erase(g)) { if (g->first > next) swap_back(b, next, g->first); next = std::max(next, g->second); }
    if (next < end) swap_back(b, next, end); b->gone[from] = std::max(next, end);
  }
}
/// The program gives this memory back. Nobody shares any memory until `mxe_metal_left`, in between it is unmapped.
extern "C" void mxe_metal_leave(uintptr_t at, uint64_t bytes) { lock.lock(); if (bytes) { forget(at, bytes); forget_copied(at, bytes); } }
extern "C" void mxe_metal_left() { lock.unlock(); }
/// The program makes a child, see sys/fork.rs. False if another thread is busy here. `mxe_metal_left` ends it, on both sides.
extern "C" bool mxe_metal_forks() { if (!lock.try_lock()) return false; drop_unused(0); return true; }
/// Another process gets this memory, or it gets a second address. Buffers in use go on with copies.
extern "C" void mxe_metal_apart(uintptr_t at, uint64_t bytes) {
  if (!sharing) return; Device *d = device(); std::lock_guard<std::mutex> no_commands(d->submitting); { std::lock_guard<std::mutex> one(lock); if (clear(at, bytes)) return; } if (!d->lost) d->good(d->QueueWaitIdle(d->queue));
  std::lock_guard<std::mutex> one(lock); for (auto i = shared.begin(); i != shared.end();) { auto [start, b] = *i; if (start >= at + bytes || start + b->bytes <= at || !swap_all_back(b)) { ++i; continue; } i = shared.erase(i); sharing = !shared.empty(); begin_copies(b, true); }
}
/// Whether a buffer of the program has some of this memory.
extern "C" bool mxe_metal_holds(uintptr_t at, uint64_t bytes) { if (!sharing) return false; std::lock_guard<std::mutex> one(lock); return !clear(at, bytes); }
/// Whether the program has all of this part still.
static bool there(const Buffer *b, uint64_t from, uint64_t end) { for (auto [start, stop] : b->gone) if (start < end && stop > from) return false; return true; }

Buffer *share(uint64_t bytes, void *theirs) {
  if (!device()->card || !bytes || (uintptr_t(theirs) | bytes) & 4095) return nullptr; std::lock_guard<std::mutex> one(lock); auto at = uintptr_t(theirs), end = at + bytes;
  auto next = shared.lower_bound(at + 1); if (next != shared.begin()) { auto &[start, b] = *std::prev(next); if (at < start + b->bytes && end <= start + b->bytes && there(b, at - start, end - start)) { if (b->uses || b->bytes != bytes) { use(b); Buffer *p = part(b, at - start, bytes); unuse(b); return p; } use(b); return b; } }
  if (Buffer *b = copied_already(at, end)) return part(b, at - uintptr_t(b->contents), bytes);
  // Programs ask for a part first and for all of it later. Then a part that is shared already would be in the way.
  const uint64_t MORE = 1 << 20; uintptr_t start; uint64_t length;
  if (mxe_memory_around(at, bytes, &start, &length) && length > bytes && length - bytes <= MORE && !((start | length) & 4095)) if (Buffer *w = whole(start, length)) {
    Buffer *b = part(w, at - start, bytes); unuse(w); if (b) return b;
  }
  if (Buffer *b = whole(at, bytes)) return b; return copied(theirs, bytes);
}

std::unique_lock<std::mutex> keep_memory() { return std::unique_lock<std::mutex>(lock); }
void give_back(Buffer *b) {
  std::lock_guard<std::mutex> one(lock); if (Buffer *w = b->whole) { b->whole = nullptr; release(b); b = w; } if (!b->copy) unuse(b); else if (!--b->uses) end_copied(b);
}

// ---- Textures
Texture *beside(Texture *t) { while (t && t->parent) t = t->parent; return t && t->home ? t : nullptr; }

static void move(VkCommandBuffer c, Beside &b, Texture *t, bool in) {
  b.uses(t->home);
  Device *d = device(); const Format &f = t->format; VkBufferImageCopy r{t->home_offset, uint32_t(t->home_row / f.block), 0, {f.aspect, 0, 0, 1}, {0, 0, 0}, {t->made.width, t->made.height, 1}};
  if (in) d->CmdCopyBufferToImage(c, t->home->buffer, t->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r); else d->CmdCopyImageToBuffer(c, t->image, VK_IMAGE_LAYOUT_GENERAL, t->home->buffer, 1, &r); barrier(c);
}
void fetch(VkCommandBuffer c, Beside &b, Texture *t) { t = beside(t); if (t && b.right.insert(t).second) move(c, b, t, true); }
void store(VkCommandBuffer c, Beside &b, Texture *t) { t = beside(t); if (!t) return; move(c, b, t, false); b.right.clear(); b.right.insert(t); }  // another picture may stand beside the same buffer
}  // namespace metal
