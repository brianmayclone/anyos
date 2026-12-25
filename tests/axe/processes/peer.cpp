// What another container may name. g++ -std=c++20 -I bin/axe/runtime/native peer.cpp .../peer.cpp
#include "peer.h"

#include <stdio.h>
#include <string.h>

static int failed;
static void check(const char *what, bool good) {
  printf("%s %s\n", good ? "ok" : "FAILED", what);
  failed += !good;
}
static Message call(uint32_t from, uint32_t to, uint32_t owner) {
  Message m;
  m.head.kind = CALL;
  m.head.from = from;
  m.head.to = to;
  m.head.objects = 1;
  m.payload.assign(8, 0);
  m.payload.append((char *)&owner, 4);
  return m;
}
static uint32_t owner(const Message &m) { uint32_t o; memcpy(&o, m.payload.data() + 8, 4); return o; }

int main() {
  const uint32_t THERE = 3 << 16, HERE = 5 << 16, THIRD = 4 << 16;
  Message m = call(2, THERE | 1, THERE | 7);
  m.head.depth = 2;
  m.head.chain[0] = {THERE | 1, 0, 11};
  m.head.chain[1] = {THIRD | 1, 0, 12};
  check("a call can be sent", axe_peer_out(m, THERE) && axe_peer_in(m, HERE));
  check("its names fit on the other side", m.head.from == (HERE | 2) && m.head.to == 1 && owner(m) == 7);
  check("the thread that waits there is found", m.head.chain[0].process == 1 && m.head.chain[0].call == 11);
  check("a third container is not told", m.head.chain[1].process == 0 && m.head.chain[1].call == 0);
  m = call(1, THERE | 1, 9);
  check("our own objects are ours", axe_peer_out(m, THERE) && axe_peer_in(m, HERE) && owner(m) == (HERE | 9));
  m = call(1, THERE | 1, THIRD | 2);
  check("an object of a third container stays here", !axe_peer_out(m, THERE));
  m = call(1u << 31 | 1, 1u << 31 | 1, 0);
  check("nobody speaks in our name", !axe_peer_in(m, HERE));
  m = call(1, 1, 0);
  check("nobody is sent on to a third", !axe_peer_in(m, HERE));
  m = call(THIRD | 1, 1u << 31 | 1, 0);
  check("a number out of range is refused", !axe_peer_in(m, HERE));
  m = call(1, 1u << 31 | 1, THIRD | 1);
  check("so is an owner out of range", !axe_peer_in(m, HERE));
  m = call(1, 1u << 31 | 1, 0);
  m.head.objects = 2;
  check("a list that is too short is refused", !axe_peer_in(m, HERE));
  m = Message{{.kind = GONE, .from = 1, .to = 1u << 31 | 1, .code = 1u << 31 | 2}};
  check("nobody announces the end of ours", !axe_peer_in(m, HERE));
  check("a range names all of its processes", axe_same(HERE | 4, HERE) && !axe_same(THIRD | 4, HERE) && !axe_same(4, HERE) && axe_same(4, 4) && !axe_same(HERE | 4, 4));
  puts(failed ? "FAILED" : "PASSED");
  return failed;
}
