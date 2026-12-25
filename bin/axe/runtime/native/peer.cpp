#include "peer.h"

#include <string.h>

namespace {
constexpr uint32_t YOURS = 1u << 31;  // counted by the one who reads it

bool out(uint32_t &process, uint32_t range) {
  if (!axe_range(process)) return true;
  if (axe_range(process) != range) return false;
  process = YOURS | (process & 0xffff);
  return true;
}
bool in(uint32_t &process, uint32_t range) {
  const uint32_t number = process & ~YOURS;
  if (number > 0xffff) return false;
  process = process & YOURS ? number : range | number;
  return true;
}

template <class Rename> bool each(Message &m, uint32_t range, Rename rename) {
  Head &h = m.head;
  if (!rename(h.from, range) || !rename(h.to, range)) return false;
  if ((h.kind == KEEP || h.kind == GONE) && !rename(h.code, range)) return false;
  // Somebody else who waits is of no use to the other side.
  if (h.depth > CHAIN) h.depth = CHAIN;
  for (uint32_t i = 0; i < h.depth; i++) 
    if (!h.chain[i].process || !rename(h.chain[i].process, range)) h.chain[i] = {};
  if (h.kind != CALL && h.kind != REPLY) return true;
  const size_t first = size_t(h.size) + size_t(h.objects) * 8;
  if (m.payload.size() != first + size_t(h.objects) * 4) return false;
  for (uint32_t i = 0; i < h.objects; i++) {
    uint32_t owner;
    char *at = m.payload.data() + first + i * 4;
    memcpy(&owner, at, 4);
    if (owner && !rename(owner, range)) return false;  // 0: not an object
    memcpy(at, &owner, 4);
  }
  return true;
}
}  // namespace

bool axe_peer_out(Message &m, uint32_t range) { return each(m, range, out); }

bool axe_peer_in(Message &m, uint32_t range) {
  // It speaks for its own processes, and only to ours.
  if (m.head.from & YOURS || !(m.head.to & YOURS)) return false;
  if (m.head.kind == GONE && m.head.code & YOURS) return false;
  return each(m, range, in);
}
