// Memory of the program behind buffers and textures, for drivers that cannot take it as it is.
#include "shared.h"
#include <new>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

namespace metal {
// ---- Buffers. The kernel of anyOS lets the pages of the program and those of the driver change places, see
// kernel/src/syscall/vulkan.rs. So the program and the card see the same memory, and nothing is copied later.
static std::mutex lock;
static std::map<uintptr_t, Buffer *> shared;  // by the address in the program

/// Whether the memory belongs to a file that is mapped nowhere else in this program. In sys/port/memory.rs.
extern "C" bool mxe_memory_of_file(const void *at, uint64_t bytes);
static bool exchange(void *place, void *theirs, uint64_t bytes) { return syscall(0x4159564eL, place, theirs, bytes | mxe_memory_of_file(theirs, bytes), 0UL, 13UL, 0UL) == 1; }

/// Another buffer over a part of memory that is shared already.
static Buffer *part(Buffer *whole, uint64_t offset, uint64_t bytes) {
  Device *d = device(); auto *b = new (std::nothrow) Buffer; if (!b) return nullptr; b->bytes = b->room = bytes; b->kind = whole->kind; b->contents = static_cast<char *>(whole->contents) + offset;
  VkBufferCreateInfo i = buffer_info(bytes); VkMemoryRequirements r{};
  if (d->good(d->CreateBuffer(d->device, &i, nullptr, &b->buffer))) d->GetBufferMemoryRequirements(d->device, b->buffer, &r);
  if (!r.alignment || (whole->start + offset) % r.alignment || r.size > whole->room - offset || !d->good(d->BindBufferMemory(d->device, b->buffer, whole->memory, whole->start + offset))) { release(b); return nullptr; }
  VkBufferDeviceAddressInfo at{VK_STRUCTURE_TYPE_BUFFER_DEVICE_ADDRESS_INFO, nullptr, b->buffer}; b->address = d->GetBufferDeviceAddress(d->device, &at); b->whole = whole; whole->uses++; return b;
}

Buffer *share(uint64_t bytes, void *theirs) {
  if (!device()->card || !bytes || (uintptr_t(theirs) | bytes) & 4095) return nullptr; std::lock_guard<std::mutex> one(lock); auto at = uintptr_t(theirs), end = at + bytes;
  auto next = shared.lower_bound(at + 1); if (next != shared.begin()) { auto &[start, b] = *std::prev(next); if (at < start + b->bytes) return end <= start + b->bytes ? part(b, at - start, bytes) : nullptr; }
  if (next != shared.end() && next->first < end) return nullptr;
  Buffer *b = buffer(bytes, nullptr, true); if (!b) return nullptr; void *place = b->contents;
  for (uint64_t i = 0; i < bytes; i += 4096) __asm__ volatile("lock orb $0, %0" : "+m"(static_cast<char *>(theirs)[i]));  // after a fork the page may still belong to two programs. A compiler leaves out an atomic addition of 0
  memcpy(place, theirs, bytes); if (!exchange(place, theirs, bytes)) { release(b); return nullptr; }
  b->place = place; b->contents = theirs; shared[at] = b; return b;
}

void give_back(Buffer *b) {
  std::lock_guard<std::mutex> one(lock); if (Buffer *w = b->whole) { b->whole = nullptr; release(b); b = w; } if (--b->uses) return;
  // The program goes on with its own pages. They wait where the driver had put its memory.
  memcpy(b->place, b->contents, b->bytes); bool back = exchange(b->place, b->contents, b->bytes); shared.erase(uintptr_t(b->contents));
  if (!back) { fprintf(stderr, "MXE: the memory at %p stays with Metal\n", b->contents); return; }  // the program still uses it, so nobody else may get it
  b->contents = b->place; b->place = nullptr; release(b);
}

// ---- Textures
Texture *beside(Texture *t) { while (t && t->parent) t = t->parent; return t && t->home ? t : nullptr; }

static void move(VkCommandBuffer c, Texture *t, bool in) {
  Device *d = device(); const Format &f = t->format; VkBufferImageCopy r{t->home_offset, uint32_t(t->home_row / f.block), 0, {f.aspect, 0, 0, 1}, {0, 0, 0}, {t->made.width, t->made.height, 1}};
  if (in) d->CmdCopyBufferToImage(c, t->home->buffer, t->image, VK_IMAGE_LAYOUT_GENERAL, 1, &r); else d->CmdCopyImageToBuffer(c, t->image, VK_IMAGE_LAYOUT_GENERAL, t->home->buffer, 1, &r); barrier(c);
}
void fetch(VkCommandBuffer c, Beside &b, Texture *t) { t = beside(t); if (t && b.right.insert(t).second) move(c, t, true); }
void store(VkCommandBuffer c, Beside &b, Texture *t) { t = beside(t); if (!t) return; move(c, t, false); b.right.clear(); b.right.insert(t); }  // another picture may stand beside the same buffer
}  // namespace metal
