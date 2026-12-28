// Many threads want the same name at once. Android's C library wakes those that
// wait and frees what they wait on, see names.cpp of the runtime. Run it in an
// unpacked Android tree with a network of its own, libaxe.so preloaded and
//   GWP_ASAN_PROCESS_SAMPLING=1 GWP_ASAN_SAMPLE_RATE=1 GWP_ASAN_MAX_ALLOCS=20000
// Without the preloaded library it ends with a fault. Who may use port 53 gets
// answers. For others no server is there, which wakes the threads just the same.
#include <arpa/inet.h>
#include <dlfcn.h>
#include <netdb.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <string>
#include <thread>
#include <vector>

static std::atomic<int> questions;

// Answers each question for an IPv4 address with 10.1.2.3, after a moment.
static void serve(int s) {
  for (;;) {
    unsigned char b[600];
    sockaddr_in from;
    socklen_t length = sizeof from;
    ssize_t n = recvfrom(s, b, 512, 0, (sockaddr*)&from, &length);
    if (n < 17) continue;
    questions++;
    ssize_t end = 12;
    while (end < n && b[end]) end += b[end] + 1;
    const bool four = b[end + 2] == 1;
    end += 5;
    b[2] = 0x81, b[3] = 0x80;
    b[6] = 0, b[7] = four;
    b[8] = b[9] = b[10] = b[11] = 0;
    if (four) {
      const unsigned char answer[] = {0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 1, 2, 3};
      memcpy(b + end, answer, sizeof answer);
      end += sizeof answer;
    }
    usleep(2000);
    sendto(s, b, end, 0, (sockaddr*)&from, length);
  }
}

int main() {
  int s = socket(AF_INET, SOCK_DGRAM, 0);
  sockaddr_in at{};
  at.sin_family = AF_INET;
  at.sin_port = htons(53);
  at.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  const bool server = !bind(s, (sockaddr*)&at, sizeof at);
  if (server) std::thread(serve, s).detach();
  setenv("ANDROID_DNS_MODE", "local", 1);
  auto set = (int (*)(unsigned, const char**, int, const char*, const void*))dlsym(RTLD_DEFAULT, "_resolv_set_nameservers_for_net");
  const char* servers[] = {"127.0.0.1"};
  if (!set || set(0, servers, 1, "", nullptr)) return puts("no name server"), 2;

  std::atomic<int> wrong{0};
  const int rounds = 300, threads = 8;
  for (int i = 0; i < rounds; i++) {
    std::vector<std::thread> all;
    std::atomic<bool> go{false};
    const std::string name = "host" + std::to_string(i) + ".test";
    for (int k = 0; k < threads; k++) all.emplace_back([&] {
      while (!go) {}
      addrinfo hints{}, *found = nullptr;
      hints.ai_family = AF_INET;
      const bool known = !getaddrinfo(name.c_str(), "80", &hints, &found) && found &&
                         ((sockaddr_in*)found->ai_addr)->sin_addr.s_addr == htonl(0x0a010203);
      if (known != server) wrong++;
      if (found) freeaddrinfo(found);
    });
    go = true;
    for (auto& t : all) t.join();
  }
  // With a server one answer is enough for all threads.
  printf("%d names, %d wrong, %s, %d questions\n", rounds, wrong.load(), server ? "a server" : "no server", questions.load());
  const bool good = !wrong && questions == (server ? rounds : 0);
  puts(good ? "NAMES_OK" : "NAMES_FAILED");
  fflush(stdout);
  _exit(!good);
}
