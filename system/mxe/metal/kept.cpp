// Buffers and textures that wait for their next use.
#include "kept.h"
#include <array>
#include <list>

namespace metal {
static const uint64_t MOST = 512ull << 20;
static const size_t MOST_THINGS = 1024;
static std::mutex lock;

using Key = std::array<uint32_t, 16>;
static Key key(const MXEMetalTexture &m) {
  return {uint32_t(m.type), uint32_t(m.format), uint32_t(m.width), uint32_t(m.height), uint32_t(m.depth), uint32_t(m.mipmaps), uint32_t(m.layers), uint32_t(m.samples ? m.samples : 1), uint32_t(m.usage), m.swizzle[0], m.swizzle[1], m.swizzle[2], m.swizzle[3]};
}
static Key key(uint64_t bytes, bool own) { return {uint32_t(bytes), uint32_t(bytes >> 32), own}; }

/// The one used last comes first, so those that nobody wants end up last and go.
template <class T> struct Shelf {
  struct Entry { Key key; T *thing; uint64_t bytes; };
  std::list<Entry> entries; std::multimap<Key, typename std::list<Entry>::iterator> by_key; uint64_t bytes = 0;
  T *take(const Key &k) { auto i = by_key.find(k); if (i == by_key.end()) return nullptr; T *t = i->second->thing; bytes -= i->second->bytes; entries.erase(i->second); by_key.erase(i); return t; }
  void put(const Key &k, T *t, uint64_t size) { entries.push_front({k, t, size}); by_key.emplace(k, entries.begin()); bytes += size; }
  T *last() { auto e = std::prev(entries.end()); auto r = by_key.equal_range(e->key); for (auto i = r.first; i != r.second; ++i) if (i->second == e) { by_key.erase(i); break; } T *t = e->thing; bytes -= e->bytes; entries.erase(e); return t; }
  bool full() const { return bytes > MOST || entries.size() > MOST_THINGS; }
};
static Shelf<Buffer> buffers;
static Shelf<Texture> textures;
template <class T> static bool put(Shelf<T> &s, const Key &k, T *t, uint64_t bytes) {
  if (device()->lost || bytes > MOST / 4) return false; std::list<T *> old; { std::lock_guard<std::mutex> one(lock); s.put(k, t, bytes); while (s.full()) old.push_back(s.last()); } for (T *x : old) destroy(x); return true;
}

bool keep(Buffer *b) { return b->piece.block && !b->place && !b->whole && put(buffers, key(b->bytes, b->own), b, b->room); }
bool keep(Texture *t) { return t->piece.block && !t->parent && !t->drawn && t->sampled && put(textures, key(t->made), t, t->piece.bytes); }
Buffer *kept_buffer(uint64_t bytes, bool own) { std::lock_guard<std::mutex> one(lock); return buffers.take(key(bytes, own)); }
Texture *kept_texture(const MXEMetalTexture &m) { if (m.first_mipmap || m.first_layer) return nullptr; std::lock_guard<std::mutex> one(lock); return textures.take(key(m)); }
bool drop_kept() {
  std::list<Buffer *> b; std::list<Texture *> t; { std::lock_guard<std::mutex> one(lock); while (!buffers.entries.empty()) b.push_back(buffers.last()); while (!textures.entries.empty()) t.push_back(textures.last()); }
  for (auto *x : b) destroy(x); for (auto *x : t) destroy(x); return !b.empty() || !t.empty();
}
}  // namespace metal
