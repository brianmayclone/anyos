// Names of processes across two containers. Each counts its own from 1. The
// processes of another container have a range of numbers here: range + number.
#pragma once
#include "message.h"

inline uint32_t axe_range(uint32_t process) { return process & ~0xffffu; }
// The same process, or one of the range if that is what `gone` names.
inline bool axe_same(uint32_t process, uint32_t gone) {
  return gone & 0xffff ? process == gone : axe_range(process) == gone;
}
// Rename everything for the other side. False if it is about a third container.
bool axe_peer_out(Message &m, uint32_t range);
// Rename what came from there. False if it names something it may not.
bool axe_peer_in(Message &m, uint32_t range);
