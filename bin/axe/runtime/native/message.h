// What processes that share Binder objects tell each other.
#pragma once
#include <stdint.h>
#include <unistd.h>

#include <string>
#include <vector>

enum AxeKind : uint32_t { CALL, REPLY, LOST, KEEP, RELEASE, GONE };
enum { FIRST = 1, CHAIN = 8 };

// Calls that wait for this one. One that comes back must reach the thread that waits.
struct Step { uint32_t process, pad; uint64_t call; };
struct Head {
  AxeKind kind;
  uint32_t from, to, flags;
  uint64_t call, object, cookie;
  uint32_t code, size, objects, descriptors;  // descriptors: without the one of a large payload
  int32_t pid, uid;
  uint32_t depth, outside;  // outside: the payload is in a file of its own
  Step chain[CHAIN];
};
struct Message {
  Head head{};
  std::string payload;  // data, offsets (u64), owner of each object (u32)
  std::vector<int> files;
  void close_files() { for (int f : files) close(f); files.clear(); }
};
