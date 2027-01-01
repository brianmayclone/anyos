// Memory of the device in large blocks.
#include "pool.h"
#include "device.h"
#include <algorithm>
#include <memory>
#include <sys/mman.h>
#include <vector>

namespace metal {
struct Block { uint32_t kind = 0; bool seen = false; VkDeviceMemory memory = 0; uint64_t bytes = 0; char *contents = nullptr; std::map<uint64_t, uint64_t> gaps; };  // gaps: the length by the offset
static const uint64_t FIRST = 8 << 20, LARGEST = 64 << 20, KEPT = 256 << 20;
static std::mutex lock;
static std::vector<std::unique_ptr<Block>> blocks;

static bool empty(const Block &b) { return b.gaps.size() == 1 && b.gaps.begin()->second == b.bytes; }
static bool cut(Block &b, uint64_t bytes, uint64_t alignment, Piece &out) {
  // The smallest gap that fits, so large ones stay for large pieces.
  auto best = b.gaps.end(); for (auto g = b.gaps.begin(); g != b.gaps.end(); ++g) { uint64_t lost = (g->first + alignment - 1) / alignment * alignment - g->first; if (g->second >= lost && g->second - lost >= bytes && (best == b.gaps.end() || g->second < best->second)) best = g; }
  if (best == b.gaps.end()) return false; uint64_t from = best->first, end = from + best->second, at = (from + alignment - 1) / alignment * alignment; b.gaps.erase(best);
  if (at > from) b.gaps[from] = at - from; if (end > at + bytes) b.gaps[at + bytes] = end - at - bytes; out = {&b, b.memory, at, bytes, b.contents ? b.contents + at : nullptr}; return true;
}
static void drop(std::vector<std::unique_ptr<Block>>::iterator b) { Device *d = device(); d->FreeMemory(d->device, (*b)->memory, nullptr); blocks.erase(b); }

bool take(uint32_t kind, uint64_t bytes, uint64_t alignment, bool seen, Piece &out) {
  Device *d = device(); std::lock_guard<std::mutex> one(lock); if (!bytes) return false; alignment = std::max<uint64_t>(alignment, 256); bytes = (bytes + 255) & ~255ull; uint64_t have = 0;
  for (auto &b : blocks) if (b->kind == kind && b->seen == seen) { if (cut(*b, bytes, alignment, out)) return true; have += b->bytes; }
  auto b = std::make_unique<Block>(); b->kind = kind; b->seen = seen; VkMemoryAllocateFlagsInfo f{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_FLAGS_INFO}; f.flags = VK_MEMORY_ALLOCATE_DEVICE_ADDRESS_BIT;
  // The driver that draws on the processor reports success even if the system
  // had no memory for it. Only the address tells.
  bool mapped = d->memory.memoryTypes[kind].propertyFlags & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT && (seen || !d->card); void *at = nullptr;
  auto make = [&](uint64_t size) { VkMemoryAllocateInfo a{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, seen ? &f : nullptr, size, kind}; b->bytes = size; if (!d->good(d->AllocateMemory(d->device, &a, nullptr, &b->memory))) return false;
    if (!mapped || (d->good(d->MapMemory(d->device, b->memory, 0, VK_WHOLE_SIZE, 0, &at)) && at && at != MAP_FAILED)) return true; d->FreeMemory(d->device, b->memory, nullptr); b->memory = 0; at = nullptr; return false; };
  // As much as the program has already, so a small one stays small.
  uint64_t size = std::max(bytes, std::clamp(have, FIRST, LARGEST)); size = (size + 4095) & ~4095ull;
  if (!make(size)) {
    for (auto i = blocks.begin(); i != blocks.end();) if (empty(**i)) { drop(i); i = blocks.begin(); } else ++i;
    if (!make((bytes + 4095) & ~4095ull)) return false;
  }
  b->contents = seen ? static_cast<char *>(at) : nullptr; b->gaps[0] = b->bytes; blocks.push_back(std::move(b)); return cut(*blocks.back(), bytes, alignment, out);
}
void give(Piece &p) {
  if (!p.block) return; std::lock_guard<std::mutex> one(lock); Block &b = *p.block; auto next = b.gaps.lower_bound(p.offset); uint64_t from = p.offset, end = p.offset + p.bytes; p = {};
  if (next != b.gaps.end() && next->first == end) { end += next->second; next = b.gaps.erase(next); } if (next != b.gaps.begin()) if (auto last = std::prev(next); last->first + last->second == from) { from = last->first; b.gaps.erase(last); } b.gaps[from] = end - from;
  if (!empty(b)) return; uint64_t unused = 0; for (auto &x : blocks) if (empty(*x)) unused += x->bytes; if (unused <= KEPT) return;
  drop(std::find_if(blocks.begin(), blocks.end(), [&](auto &x) { return x.get() == &b; }));
}
}  // namespace metal
