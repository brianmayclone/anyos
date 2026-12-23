#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <elf.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <dynarmic/interface/A64/a64.h>
#include <dynarmic/interface/A64/config.h>
#include <dynarmic/interface/exclusive_monitor.h>
using namespace Dynarmic;
struct Env final : A64::UserCallbacks {
  A64::Jit* cpu; unsigned long callbacks = 0;
  template <class T> T rd(u_int64_t a) { callbacks++; T v; memcpy(&v, (void*)a, sizeof v); return v; }
  template <class T> void wr(u_int64_t a, T v) { callbacks++; memcpy((void*)a, &v, sizeof v); }
  template <class T> bool cas(u_int64_t a, T v, T e) { callbacks++; return __atomic_compare_exchange_n((T*)a, &e, v, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST); }
  std::optional<std::uint32_t> MemoryReadCode(A64::VAddr a) override { return *(std::uint32_t*)a; }
  std::uint8_t MemoryRead8(A64::VAddr a) override { return rd<std::uint8_t>(a); }
  std::uint16_t MemoryRead16(A64::VAddr a) override { return rd<std::uint16_t>(a); }
  std::uint32_t MemoryRead32(A64::VAddr a) override { return rd<std::uint32_t>(a); }
  std::uint64_t MemoryRead64(A64::VAddr a) override { return rd<std::uint64_t>(a); }
  A64::Vector MemoryRead128(A64::VAddr a) override { return rd<A64::Vector>(a); }
  void MemoryWrite8(A64::VAddr a, std::uint8_t v) override { wr(a, v); }
  void MemoryWrite16(A64::VAddr a, std::uint16_t v) override { wr(a, v); }
  void MemoryWrite32(A64::VAddr a, std::uint32_t v) override { wr(a, v); }
  void MemoryWrite64(A64::VAddr a, std::uint64_t v) override { wr(a, v); }
  void MemoryWrite128(A64::VAddr a, A64::Vector v) override { wr(a, v); }
  bool MemoryWriteExclusive32(A64::VAddr a, std::uint32_t v, std::uint32_t e) override { return cas(a, v, e); }
  bool MemoryWriteExclusive64(A64::VAddr a, std::uint64_t v, std::uint64_t e) override { return cas(a, v, e); }
  void InterpreterFallback(A64::VAddr pc, size_t n) override { printf("fallback %lx %08x\n", pc, *(unsigned*)pc); _exit(3); }
  void ExceptionRaised(A64::VAddr pc, A64::Exception e) override { printf("exception %d at %lx: %08x\n", (int)e, pc, *(unsigned*)pc); _exit(4); }
  void CallSVC(std::uint32_t) override {
    long n = cpu->GetRegister(8), a = cpu->GetRegister(0), b = cpu->GetRegister(1), c = cpu->GetRegister(2);
    if (n == 64) cpu->SetRegister(0, write(a, (void*)b, c));
    else if (n == 113) cpu->SetRegister(0, clock_gettime(a, (timespec*)b));
    else { fprintf(stderr, "callbacks %lu\n", callbacks); _exit(a); }
  }
  void AddTicks(std::uint64_t) override {}
  std::uint64_t GetTicksRemaining() override { return 1ull << 40; }
  std::uint64_t GetCNTPCT() override { return __builtin_ia32_rdtsc(); }
};
int main(int, char** v) {
  int fd = open(v[1], O_RDONLY); struct stat s; fstat(fd, &s);
  char* f = (char*)mmap(0, s.st_size, PROT_READ, MAP_PRIVATE, fd, 0);
  auto* e = (Elf64_Ehdr*)f; auto* p = (Elf64_Phdr*)(f + e->e_phoff);
  for (int i = 0; i < e->e_phnum; i++) if (p[i].p_type == PT_LOAD) {
    unsigned long lo = p[i].p_vaddr & ~4095ul, hi = (p[i].p_vaddr + p[i].p_memsz + 4095) & ~4095ul;
    if (mmap((void*)lo, hi - lo, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE, -1, 0) == MAP_FAILED) { perror("map"); return 1; }
    memcpy((void*)p[i].p_vaddr, f + p[i].p_offset, p[i].p_filesz);
  }
  Env env; ExclusiveMonitor monitor{1}; A64::UserConfig c{}; c.callbacks = &env; c.global_monitor = &monitor;
  static std::uint64_t tls, tlsro; c.tpidr_el0 = &tls; c.tpidrro_el0 = &tlsro;
  c.fastmem_pointer = 0; c.fastmem_address_space_bits = 64; c.silently_mirror_fastmem = false;
  c.fastmem_exclusive_access = getenv("EXCL") != nullptr; c.enable_cycle_counting = false; c.wall_clock_cntpct = true;
  A64::Jit cpu{c}; env.cpu = &cpu;
  char* st = (char*)mmap(0, 8 << 20, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  cpu.SetSP((unsigned long)st + (8 << 20) - 64); cpu.SetPC(e->e_entry);
  for (;;) cpu.Run();
}
