// Buffers over memory that stays where it is, with copies before and after the card uses it.
#include "copied.h"
#include <algorithm>
#include <new>
#include <stdio.h>
#include <string.h>
#include <vector>

namespace metal {
struct Copy { bool writable; std::vector<uint64_t> before; };  // the contents that the card got
static std::set<Buffer *> buffers;

/// What the program may do with all of this memory: read 1, write 2.
static int rights(uintptr_t at, uintptr_t end) {
  FILE *f = fopen("/proc/self/maps", "re"); if (!f) return 0; char line[512]; int all = 3; bool start = true;
  while (at < end && fgets(line, sizeof line, f)) {
    unsigned long from, to; char r, w; const bool first = start; start = strchr(line, '\n'); if (!first || sscanf(line, "%lx-%lx %c%c", &from, &to, &r, &w) != 4 || to <= at) continue; if (from > at) break;
    all &= (r == 'r') | (w == 'w') << 1; at = to;
  }
  fclose(f); return at < end ? 0 : all;
}

Buffer *copied(void *theirs, uint64_t bytes) {
  const auto at = uintptr_t(theirs); const int r = rights(at, at + bytes); if (!(r & 1)) return nullptr; Buffer *b = buffer(bytes, nullptr, true); if (!b) return nullptr;
  if (!begin_copies(b, r == 3)) { release(b); return nullptr; } b->place = b->contents; b->contents = theirs; return b;
}
bool begin_copies(Buffer *b, bool writable) { b->copy = new (std::nothrow) Copy{writable, {}}; if (b->copy) buffers.insert(b); return b->copy; }
Buffer *copied_already(uintptr_t at, uintptr_t end) {
  for (Buffer *b : buffers) { const auto start = uintptr_t(b->contents); if (at < start || end > start + b->bytes) continue; bool there = true; for (auto [from, to] : b->gone) there &= start + from >= end || start + to <= at; if (there) return b; } return nullptr;
}
void end_copied(Buffer *b) { buffers.erase(b); delete b->copy; b->copy = nullptr; b->contents = b->place; b->place = nullptr; b->gone.clear(); release(b); }

void forget_copied(uintptr_t at, uint64_t bytes) {
  for (Buffer *b : buffers) { const auto start = uintptr_t(b->contents); if (start >= at + bytes || start + b->bytes <= at) continue; const uint64_t from = std::max(at, start) - start; auto &end = b->gone[from & ~4095ull]; end = std::max<uint64_t>(end, (std::min<uint64_t>(at + bytes - start, b->bytes) + 4095) & ~4095ull); }
}
/// The parts that the program still has.
template <class F> static void present(Buffer *b, F each) { uint64_t from = 0; for (auto [start, end] : b->gone) { if (start > from) each(from, start); from = std::max(from, end); } if (from < b->bytes) each(from, b->bytes); }

void bring(const std::set<Buffer *> &all) {
  auto one = keep_memory(); for (Buffer *b : all) if (b->copy) {
    auto &before = b->copy->before; const auto *theirs = static_cast<const char *>(b->contents); auto *ours = static_cast<char *>(b->place); if (b->copy->writable) before.resize(b->bytes / 8);
    // First into the memory of this program: others may change the source all the time.
    present(b, [&](uint64_t from, uint64_t end) { if (!b->copy->writable) { memcpy(ours + from, theirs + from, end - from); return; } memcpy(reinterpret_cast<char *>(before.data()) + from, theirs + from, end - from); memcpy(ours + from, reinterpret_cast<char *>(before.data()) + from, end - from); });
  }
}
void collect(const std::set<Buffer *> &all) {
  // Only what the card has changed, as another process may have written next to it.
  auto one = keep_memory(); for (Buffer *b : all) if (b->copy && b->copy->writable) present(b, [&](uint64_t from, uint64_t end) {
    const auto *ours = static_cast<const uint32_t *>(b->place), *before = reinterpret_cast<const uint32_t *>(b->copy->before.data()); auto *theirs = static_cast<uint32_t *>(b->contents);
    for (uint64_t page = from; page < end; page += 4096) if (memcmp(ours + page / 4, before + page / 4, 4096)) for (uint64_t i = page / 4; i < page / 4 + 1024; i++) if (ours[i] != before[i]) __atomic_store_n(theirs + i, ours[i], __ATOMIC_RELAXED);
  });
}
}  // namespace metal
