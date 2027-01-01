// Loads ARM64 libraries into the address space of the process.
#include "bridge.h"

#include <algorithm>
#include <android/dlext.h>
#include <cstdarg>
#include <cstdlib>
#include <cstring>
#include <dlfcn.h>
#include <elf.h>
#include <fcntl.h>
#include <link.h>
#include <malloc.h>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <set>
#include <shared_mutex>
#include <string_view>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>
#include <unordered_map>

#include <android/log.h>

struct Library {
  std::string name, path;
  void* native = nullptr;  // of a system library, then nothing else is set
  u64 bias = 0, start = 0, size = 0;
  const Elf64_Phdr* phdr = nullptr;
  int phnum = 0;
  const Elf64_Sym* symbols = nullptr;
  const char* strings = nullptr;
  const u32* gnu_hash = nullptr;
  const u32* sysv_hash = nullptr;
  std::vector<Library*> needed;
  std::vector<u64> init, fini;
  size_t tls_module = 0;  // from 1
  u64 entry = 0;  // of a program
  bool started = false;
};

namespace {

constexpr u64 kPage = 4096;
std::recursive_mutex load_lock;
std::vector<Library*> libraries;
std::vector<std::string> search;
thread_local std::string error;

std::shared_mutex code_lock;
std::map<u64, u64> code;  // start to end
std::map<u64, u64> library_code;

std::mutex thread_lock;
std::set<Thread*> threads;

struct Module { const void* image; size_t file_size, size, align; };
std::vector<Module> modules;  // under load_lock

template <class T = void>
T* at(u64 address) { return reinterpret_cast<T*>(address); }

bool fail(const std::string& text) {
  error = text;
  note("%s", text.c_str());
  return false;
}

// A file, or a stored file in an APK: /path/base.apk!/lib/arm64-v8a/x.so
struct Source {
  int fd = -1;
  off_t offset = 0;
  ~Source() { if (fd >= 0) close(fd); }

  bool read(void* to, size_t size, off_t from) const {
    return pread(fd, to, size, offset + from) == static_cast<ssize_t>(size);
  }

  bool open(const std::string& path) {
    const size_t bang = path.find("!/");
    fd = ::open(path.substr(0, bang).c_str(), O_RDONLY | O_CLOEXEC);
    if (fd < 0) return false;
    if (bang == std::string::npos) return true;
    const std::string wanted = path.substr(bang + 2);
    struct stat s;
    if (fstat(fd, &s) || s.st_size < 22) return false;
    const size_t tail = std::min<off_t>(s.st_size, 65557);
    std::vector<unsigned char> end(tail);
    if (!read(end.data(), tail, s.st_size - tail)) return false;
    const auto u16 = [](const unsigned char* p) { return p[0] | p[1] << 8; };
    const auto u32 = [&](const unsigned char* p) { return static_cast<::u32>(u16(p)) | static_cast<::u32>(u16(p + 2)) << 16; };
    for (size_t i = tail - 22 + 1; i-- > 0;) {
      if (memcmp(&end[i], "PK\5\6", 4)) continue;
      const size_t size = u32(&end[i + 12]), begin = u32(&end[i + 16]);
      if (size > size_t(s.st_size) || begin > size_t(s.st_size) - size) return false;
      std::vector<unsigned char> list(size);
      if (!read(list.data(), size, begin)) return false;
      for (size_t p = 0; p + 46 <= size && !memcmp(&list[p], "PK\1\2", 4);) {
        const size_t name = u16(&list[p + 28]);
        if (p + 46 + name > size) return false;
        if (name == wanted.size() && !memcmp(&list[p + 46], wanted.data(), name)) {
          unsigned char local[30];
          const off_t header = u32(&list[p + 42]);
          if (u16(&list[p + 10]) != 0 || !read(local, 30, header)) return false;
          offset = header + 30 + u16(local + 26) + u16(local + 28);
          return offset % kPage == 0;
        }
        p += 46 + name + u16(&list[p + 30]) + u16(&list[p + 32]);
      }
      return false;
    }
    return false;
  }
};

u32 hash_gnu(const char* s) {
  u32 h = 5381;
  while (*s) h = h * 33 + static_cast<unsigned char>(*s++);
  return h;
}

const Elf64_Sym* find_in(const Library& l, const char* name, u32 hash) {
  const auto matches = [&](u32 i) {
    const Elf64_Sym& s = l.symbols[i];
    return s.st_shndx != SHN_UNDEF && ELF64_ST_BIND(s.st_info) != STB_LOCAL && !strcmp(l.strings + s.st_name, name);
  };
  if (const u32* h = l.gnu_hash) {
    const u32 buckets = h[0], first = h[1], words = h[2], shift = h[3];
    const u64* bloom = reinterpret_cast<const u64*>(h + 4);
    const u64 word = bloom[hash / 64 % words];
    if (!(word >> (hash % 64) & word >> ((hash >> shift) % 64) & 1)) return nullptr;
    const u32* bucket = reinterpret_cast<const u32*>(bloom + words);
    const u32* chain = bucket + buckets;
    for (u32 i = bucket[hash % buckets]; i >= first && i; i++) {
      if ((chain[i - first] | 1) == (hash | 1) && matches(i)) return &l.symbols[i];
      if (chain[i - first] & 1) break;
    }
    return nullptr;
  }
  if (const u32* h = l.sysv_hash) {
    u32 v = 0;
    for (const char* p = name; *p; p++) {
      v = (v << 4) + static_cast<unsigned char>(*p);
      v = (v ^ (v >> 24 & 0xf0)) & 0x0fffffff;
    }
    for (u32 i = h[2 + v % h[0]]; i; i = h[2 + h[0] + i]) {
      if (matches(i)) return &l.symbols[i];
    }
  }
  return nullptr;
}

// The library and everything it needs, nearest first.
std::vector<Library*> group(Library* root) {
  std::vector<Library*> all{root};
  for (size_t i = 0; i < all.size(); i++) {
    for (Library* n : all[i]->needed) {
      if (std::find(all.begin(), all.end(), n) == all.end()) all.push_back(n);
    }
  }
  return all;
}

// System libraries offer apps no C++. dlsym would find it in what they need
// themselves, and an exception must not leave the C++ library of the app.
bool is_cxx(const char* name) {
  const std::string_view n = name;
  if (n == "__cxa_atexit" || n == "__cxa_finalize" || n == "__cxa_thread_atexit_impl") return false;
  for (const std::string_view start : {"_Z", "__cxa_", "__gxx_", "_Unwind_", "__dynamic_cast"}) if (n.starts_with(start)) return true;
  return false;
}

u64 native_symbol(Library& l, const char* name) {
  if (is_cxx(name)) return 0;
  void* p = dlsym(l.native, name);
  // libaxe stands before the C library here. It knows the files that the user has shown to the app.
  for (const std::string_view file : {"open", "open64", "__open_2", "fopen", "fopen64", "stat", "stat64", "lstat", "lstat64", "access", "unlink", "remove", "rename"})
    if (p && file == name) p = dlsym(RTLD_DEFAULT, name);
  const Special special = special_by_name(name);
  if (p && special) add_special(p, special);
  return reinterpret_cast<u64>(p);
}

struct Found {
  u64 address = 0;
  Library* library = nullptr;
  const Elf64_Sym* symbol = nullptr;
};

Found look_up(const std::vector<Library*>& scope, const char* name) {
  const u32 hash = hash_gnu(name);
  for (Library* l : scope) {
    if (l->native) {
      if (const u64 p = native_symbol(*l, name)) return {p, l, nullptr};
    } else if (const Elf64_Sym* s = find_in(*l, name, hash)) {
      return {l->bias + s->st_value, l, s};
    }
  }
  return {};
}

// Functions that exist nowhere. Many libraries mention some they never call.
u64 missing(const char* name) {
  static std::map<std::string, u64> known;
  static u64 next, end;
  static std::unordered_map<u64, std::string> names;
  std::lock_guard guard(load_lock);
  u64& p = known[name];
  if (p) return p;
  if (next == end) {
    next = reinterpret_cast<u64>(mmap(nullptr, 1 << 16, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
    end = next + (1 << 16);
  }
  p = next;
  next += 16;
  names[p] = name;
  const Special special = special_by_name(name);
  if (!special) note("missing function %s", name);
  add_special(at(p), special ? special : [](Thread& t) {
    // The program counter already points behind the call.
    die("call of a missing function from %#llx", (long long)t.x(30));
  });
  return p;
}

bool relocate(Library& l, const std::vector<Library*>& scope, u32 type, u64 where, u32 index, u64 addend) {
  if (type == R_AARCH64_NONE) return true;
  u64* slot = at<u64>(l.bias + where);
  if (type == R_AARCH64_RELATIVE) {
    *slot = l.bias + addend;
    return true;
  }
  Found f;
  if (index) {
    const Elf64_Sym& s = l.symbols[index];
    const char* name = l.strings + s.st_name;
    if (ELF64_ST_BIND(s.st_info) == STB_LOCAL) f = {l.bias + s.st_value, &l, &s};
    else f = look_up(scope, name);
    if (!f.library && ELF64_ST_BIND(s.st_info) != STB_WEAK) {
      if (type == R_AARCH64_TLSDESC || type == R_AARCH64_TLS_DTPMOD) return fail(l.name + ": no thread local " + name);
      f.address = missing(name);
    }
  }
  const auto module = [&] { return (f.library ? f.library : &l)->tls_module; };
  const u64 tls_offset = (f.symbol ? f.symbol->st_value : 0) + addend;
  switch (type) {
    case R_AARCH64_ABS64:
    case R_AARCH64_GLOB_DAT:
    case R_AARCH64_JUMP_SLOT:
      *slot = f.address ? f.address + addend : 0;
      return true;
    case R_AARCH64_TLS_DTPMOD:
      *slot = module();
      return true;
    case R_AARCH64_TLS_DTPREL:
      *slot = tls_offset;
      return true;
    case R_AARCH64_TLSDESC:
      // Calls the function in the first word, with the address of both in x0.
      slot[0] = missing("__tlsdesc");
      slot[1] = module() << 48 | tls_offset;
      return true;
    case R_AARCH64_IRELATIVE: {
      const u64 args[] = {(1ull << 62) | 0xff};
      *slot = call_guest(l.bias + addend, args, 1);
      return true;
    }
  }
  return fail(l.name + ": unknown relocation " + std::to_string(type));
}

struct Dynamic {
  u64 rela = 0, rela_size = 0, plt = 0, plt_size = 0, android = 0, android_size = 0, relr = 0, relr_size = 0;
  u64 init = 0, init_array = 0, init_size = 0, fini = 0, fini_array = 0, fini_size = 0;
};

bool relocate_all(Library& l, const Dynamic& d, const std::vector<Library*>& scope) {
  for (const auto& [table, size] : {std::pair{d.rela, d.rela_size}, {d.plt, d.plt_size}}) {
    const auto* r = at<const Elf64_Rela>(l.bias + table);
    for (size_t i = 0; i < size / sizeof *r; i++) {
      if (!relocate(l, scope, ELF64_R_TYPE(r[i].r_info), r[i].r_offset, ELF64_R_SYM(r[i].r_info), r[i].r_addend)) return false;
    }
  }
  if (d.relr) {
    const u64* r = at<const u64>(l.bias + d.relr);
    u64* where = nullptr;
    for (size_t i = 0; i < d.relr_size / 8; i++) {
      if (!(r[i] & 1)) {
        where = at<u64>(l.bias + r[i]);
        *where++ += l.bias;
      } else {
        for (int bit = 0; bit < 63; bit++) {
          if (r[i] >> (bit + 1) & 1) where[bit] += l.bias;
        }
        where += 63;
      }
    }
  }
  if (d.android) {
    const auto* p = at<const unsigned char>(l.bias + d.android);
    const auto* end = p + d.android_size;
    if (d.android_size < 4 || memcmp(p, "APS2", 4)) return fail(l.name + ": unknown packed relocations");
    p += 4;
    const auto next = [&] {
      u64 value = 0;
      int shift = 0;
      unsigned char byte = 0;
      do {
        if (p >= end) return u64{0};
        byte = *p++;
        value |= u64(byte & 127) << shift;
        shift += 7;
      } while (byte & 128);
      return shift < 64 && byte & 64 ? value | ~u64{0} << shift : value;
    };
    u64 count = next(), offset = next(), info = 0, addend = 0;
    while (count) {
      u64 members = next();
      const u64 flags = next();
      if (!members || members > count) return fail(l.name + ": broken packed relocations");
      const u64 delta = flags & 2 ? next() : 0;
      if (flags & 1) info = next();
      if (flags & 8 && flags & 4) addend += next();
      if (!(flags & 8)) addend = 0;
      count -= members;
      while (members--) {
        offset += flags & 2 ? delta : next();
        if (!(flags & 1)) info = next();
        if (flags & 8 && !(flags & 4)) addend += next();
        if (!relocate(l, scope, ELF64_R_TYPE(info), offset, ELF64_R_SYM(info), addend)) return false;
      }
    }
  }
  return true;
}

Library* load(const std::string& name, std::vector<std::pair<Library*, Dynamic>>& fresh);

Library* load_guest(const std::string& path, std::vector<std::pair<Library*, Dynamic>>& fresh) {
  Source source;
  Elf64_Ehdr e;
  if (!source.open(path) || !source.read(&e, sizeof e, 0)) return fail("cannot read " + path), nullptr;
  if (memcmp(e.e_ident, ELFMAG, SELFMAG) || e.e_machine != EM_AARCH64 || e.e_type != ET_DYN || e.e_phentsize != sizeof(Elf64_Phdr) ||
      !e.e_phnum || e.e_phnum > 64) {
    return fail(path + " is not an ARM64 library"), nullptr;
  }
  std::vector<Elf64_Phdr> ph(e.e_phnum);
  if (!source.read(ph.data(), ph.size() * sizeof ph[0], e.e_phoff)) return fail("cannot read " + path), nullptr;
  u64 low = ~u64{0}, high = 0, align = kPage;
  for (const auto& p : ph) {
    if (p.p_type != PT_LOAD) continue;
    low = std::min<u64>(low, p.p_vaddr & -kPage);
    high = std::max<u64>(high, (p.p_vaddr + p.p_memsz + kPage - 1) & -kPage);
    if (!(p.p_align & (p.p_align - 1)) && p.p_align <= 1 << 21) align = std::max<u64>(align, p.p_align);
    if ((p.p_vaddr - p.p_offset) % kPage) return fail(path + " has a bad layout"), nullptr;
  }
  if (low >= high || high - low > u64{1} << 32) return fail(path + " has a bad size"), nullptr;
  const auto reserve = [](u64 place, u64 size, int flags) {
    return reinterpret_cast<u64>(mmap(at(place), size, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | flags, -1, 0));
  };
  u64 length = high - low, area = reinterpret_cast<u64>(MAP_FAILED);
  if (const u64 place = usual_place(path, length)) {
    area = reserve(place, length, MAP_FIXED_NOREPLACE);
    if (at(area) != MAP_FAILED && area != place) {  // an old kernel takes it as a hint
      munmap(at(area), length);
      area = reinterpret_cast<u64>(MAP_FAILED);
    }
  }
  if (at(area) == MAP_FAILED) area = reserve(0, length += align, 0);
  if (at(area) == MAP_FAILED) return fail("no memory for " + path), nullptr;
  auto l = std::make_unique<Library>();
  l->path = path;
  l->name = path.substr(path.rfind('/') + 1);
  l->start = (area + align - 1) & -align;
  l->size = high - low;
  l->bias = l->start - low;
  if (e.e_entry) l->entry = l->bias + e.e_entry;
  const auto give_up = [&](const std::string& why) {
    set_guest_code(l->start, l->size, false);
    munmap(at(area), length);
    fail(path + why);
    return nullptr;
  };
  u64 dynamic = 0, table = 0;
  for (const auto& p : ph) {
    if (p.p_type == PT_DYNAMIC) dynamic = l->bias + p.p_vaddr;
    if (p.p_type == PT_TLS) {
      modules.push_back({at(l->bias + p.p_vaddr), p.p_filesz, p.p_memsz, std::max<u64>(p.p_align, 16)});
      l->tls_module = modules.size();
    }
    if (p.p_type != PT_LOAD) continue;
    if (e.e_phoff >= p.p_offset && e.e_phoff + ph.size() * sizeof ph[0] <= p.p_offset + p.p_filesz) table = l->bias + p.p_vaddr + e.e_phoff - p.p_offset;
    const u64 begin = l->bias + p.p_vaddr, page = begin & -kPage, file_end = begin + p.p_filesz, end = begin + p.p_memsz;
    // Never executable: a native jump into it has to be noticed. Writable
    // until the relocations are done.
    if (p.p_filesz && mmap(at(page), file_end - page, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_FIXED, source.fd,
                           source.offset + p.p_offset - (begin - page)) == MAP_FAILED) return give_up(": cannot map");
    const u64 zero = p.p_filesz ? (file_end + kPage - 1) & -kPage : page;
    if (p.p_flags & PF_W && p.p_filesz && zero > file_end) memset(at(file_end), 0, std::min(zero, std::max(end, zero)) - file_end);
    if (end > zero && mmap(at(zero), end - zero, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS, -1, 0) == MAP_FAILED) return give_up(": no memory");
    if (p.p_flags & PF_X) {
      set_guest_code(begin, p.p_memsz, true);
      const SignalsWait wait;
      std::unique_lock guard(code_lock);
      if (!(p.p_flags & PF_W)) library_code[begin] = begin + p.p_filesz;
    }
  }
  if (!dynamic || !table) return give_up(" has no dynamic section");
  l->phdr = at<Elf64_Phdr>(table);
  l->phnum = ph.size();
  Dynamic d;
  std::vector<u64> needed;
  u64 soname = 0;
  for (const auto* p = at<const Elf64_Dyn>(dynamic); p->d_tag != DT_NULL; p++) {
    const u64 v = p->d_un.d_val;
    switch (p->d_tag) {
      case DT_NEEDED: needed.push_back(v); break;
      case DT_SONAME: soname = v; break;
      case DT_STRTAB: l->strings = at<char>(l->bias + v); break;
      case DT_SYMTAB: l->symbols = at<Elf64_Sym>(l->bias + v); break;
      case DT_GNU_HASH: l->gnu_hash = at<u32>(l->bias + v); break;
      case DT_HASH: l->sysv_hash = at<u32>(l->bias + v); break;
      case DT_RELA: d.rela = v; break;
      case DT_RELASZ: d.rela_size = v; break;
      case DT_JMPREL: d.plt = v; break;
      case DT_PLTRELSZ: d.plt_size = v; break;
      case 0x60000011: d.android = v; break;       // DT_ANDROID_RELA
      case 0x60000012: d.android_size = v; break;  // DT_ANDROID_RELASZ
      case 36: case 0x6fffe000: d.relr = v; break;       // DT_RELR, DT_ANDROID_RELR
      case 35: case 0x6fffe001: d.relr_size = v; break;  // DT_RELRSZ, DT_ANDROID_RELRSZ
      case DT_INIT: d.init = v; break;
      case DT_INIT_ARRAY: d.init_array = v; break;
      case DT_INIT_ARRAYSZ: d.init_size = v; break;
      case DT_FINI: d.fini = v; break;
      case DT_FINI_ARRAY: d.fini_array = v; break;
      case DT_FINI_ARRAYSZ: d.fini_size = v; break;
    }
  }
  if (!l->strings || !l->symbols) return give_up(" has no symbols");
  if (soname) l->name = l->strings + soname;
  Library* result = l.release();
  libraries.push_back(result);
  fresh.emplace_back(result, d);
  const std::string folder = path.substr(0, path.rfind('/'));
  if (std::find(search.begin(), search.end(), folder) == search.end()) search.push_back(folder);
  for (const u64 n : needed) {
    Library* other = load(result->strings + n, fresh);
    if (!other) return nullptr;
    result->needed.push_back(other);
  }
  return result;
}

bool exists(const std::string& path) {
  Source source;
  return source.open(path);
}

Library* load(const std::string& name, std::vector<std::pair<Library*, Dynamic>>& fresh) {
  const size_t slash = name.rfind('/');
  const std::string file = name.substr(slash + 1);
  for (Library* l : libraries) {
    if (l->path == name || ((slash == std::string::npos || l->native) && l->name == file)) return l;
  }
  if (slash != std::string::npos && name.rfind("/system/", 0) && name.rfind("/apex/", 0) && name.rfind("/vendor/", 0)) return load_guest(name, fresh);
  if (slash == std::string::npos) {
    for (size_t i = 0; i < search.size(); i++) {
      if (exists(search[i] + "/" + file)) return load_guest(search[i] + "/" + file, fresh);
    }
  }
  void* native = dlopen(file.c_str(), RTLD_NOW);
  if (!native) return fail("library " + file + " not found"), nullptr;
  auto* l = new Library;
  l->name = file;
  l->path = "/system/lib64/" + file;
  l->native = native;
  l->started = true;
  libraries.push_back(l);
  return l;
}

void start(Library* l) {
  if (l->started) return;
  l->started = true;
  for (Library* n : l->needed) start(n);
  for (const u64 function : l->init) {
    if (function && function != ~u64{0}) call_guest(function, nullptr, 0);
  }
}

}  // namespace

void add_search_path(const std::string& paths) {
  std::lock_guard guard(load_lock);
  for (size_t i = 0; i < paths.size();) {
    const size_t end = std::min(paths.find(':', i), paths.size());
    const std::string one = paths.substr(i, end - i);
    if (!one.empty() && std::find(search.begin(), search.end(), one) == search.end()) search.push_back(one);
    i = end + 1;
  }
}

Library* load_library(const char* name) {
  std::lock_guard guard(load_lock);
  std::vector<std::pair<Library*, Dynamic>> fresh;
  Library* root = load(name, fresh);
  bool good = root;
  if (good) {
    const auto scope = group(root);
    for (auto it = fresh.rbegin(); good && it != fresh.rend(); ++it) {
      auto& [l, d] = *it;
      auto all = scope;
      // Libraries loaded before may have a group of their own.
      for (Library* n : group(l)) if (std::find(all.begin(), all.end(), n) == all.end()) all.push_back(n);
      good = relocate_all(*l, d, all);
    }
  }
  if (!good) {
    // Their addresses stay reserved. Nothing refers to them any more.
    for (auto& [l, d] : fresh) {
      set_guest_code(l->start, l->size, false);
      libraries.erase(std::find(libraries.begin(), libraries.end(), l));
    }
    return nullptr;
  }
  for (auto& [l, d] : fresh) {
    if (d.init) l->init.push_back(l->bias + d.init);
    for (size_t i = 0; i < d.init_size / 8; i++) l->init.push_back(at<u64>(l->bias + d.init_array)[i]);
    for (size_t i = d.fini_size / 8; i-- > 0;) l->fini.push_back(at<u64>(l->bias + d.fini_array)[i]);
    if (d.fini) l->fini.push_back(l->bias + d.fini);
    for (int i = 0; i < l->phnum; i++) {
      const auto& p = l->phdr[i];
      const u64 begin = (l->bias + p.p_vaddr) & -kPage, end = l->bias + p.p_vaddr + p.p_memsz;
      if (p.p_type == PT_LOAD && !(p.p_flags & PF_W)) mprotect(at(begin), end - begin, PROT_READ);
    }
    for (int i = 0; i < l->phnum; i++) {
      const auto& p = l->phdr[i];
      const u64 begin = (l->bias + p.p_vaddr) & -kPage, end = (l->bias + p.p_vaddr + p.p_memsz) & -kPage;
      if (p.p_type == PT_GNU_RELRO && end > begin) mprotect(at(begin), end - begin, PROT_READ);
    }
  }
  // Go and .NET turn a fault at an empty address into an exception of the language.
  for (auto& [l, d] : fresh)
    for (const char* runtime : {"crosscall2", "mono_jit_init_version", "coreclr_initialize"})
      if (look_up({l}, runtime).address) want_exact_faults();
  start(root);
  return root;
}

u64 find_symbol(Library* library, const char* name) {
  std::lock_guard guard(load_lock);
  const Found f = look_up(library ? group(library) : libraries, name);
  if (!f.address) error = std::string("undefined symbol: ") + name;
  return f.address;
}

u64 entry_point(Library* library) { return library->entry; }

const char* load_error() {
  static thread_local std::string shown;
  shown = std::move(error);
  error.clear();
  return shown.empty() ? nullptr : shown.c_str();
}

bool is_guest(u64 address) {
  const SignalsWait wait;
  std::shared_lock guard(code_lock);
  auto it = code.upper_bound(address);
  return it != code.begin() && address < (--it)->second;
}

bool is_library_code(u64 address) {
  const SignalsWait wait;
  std::shared_lock guard(code_lock);
  auto it = library_code.upper_bound(address);
  return it != library_code.begin() && address < (--it)->second;
}

void set_guest_code(u64 start, size_t length, bool executable) {
  const u64 end = start + length;
  const SignalsWait wait;
  std::unique_lock guard(code_lock);
  auto it = code.lower_bound(start);
  if (it != code.begin() && std::prev(it)->second > start) --it;
  while (it != code.end() && it->first < end) {
    const auto [from, to] = *it;
    it = code.erase(it);
    if (from < start) code[from] = start;
    if (to > end) code[end] = to;
  }
  if (executable) code[start] = end;
  // Another mapping in its place is no longer the library.
  for (auto l = library_code.begin(); l != library_code.end();) l = l->first < end && l->second > start ? library_code.erase(l) : std::next(l);
}

// The others, and maybe the caller too, still finish the block they are in. That
// is enough: a program needs an ISB after such a change, and a block ends there.
void discard_code(u64 start, size_t length) {
  const SignalsWait wait;
  std::lock_guard guard(thread_lock);
  for (Thread* t : threads) {
    a64_discard(t->cpu, start, length);
    if (code_cache()) break;  // it has the translations of all threads
  }
}

void add_thread(Thread* t) {
  const SignalsWait wait;
  std::lock_guard guard(thread_lock);
  threads.insert(t);
}

void replace_cpu(Thread& t, a64_cpu* cpu) {
  a64_cpu* old;
  {
    const SignalsWait wait;
    std::lock_guard guard(thread_lock);
    old = t.cpu;
    t.cpu = cpu;
    t.registers = a64_registers(cpu);
    t.vectors = a64_vectors(cpu);
  }
  a64_destroy(old);
}

void remove_thread(Thread* t) {
  const SignalsWait wait;
  std::lock_guard guard(thread_lock);
  threads.erase(t);
}

// Another thread may be translating while one forks. The child has only the
// thread that forked: nobody would release the locks of the others there.
void hold_for_fork() {
  code_lock.lock();
  thread_lock.lock();
}

void release_after_fork(bool child, Thread* only) {
  if (child) {
    std::erase_if(threads, [&](Thread* t) { return t != only; });
    // Only the thread that locked it can unlock it, and that one has a new number.
    new (&code_lock) std::shared_mutex;
  } else {
    code_lock.unlock();
  }
  thread_lock.unlock();
}

void* tls_block(Thread& t, size_t module) {
  if (t.tls.size() < module) t.tls.resize(module);
  void*& block = t.tls[module - 1];
  if (!block) {
    std::lock_guard guard(load_lock);
    const Module& m = modules[module - 1];
    block = memalign(m.align, m.size);
    memcpy(block, m.image, m.file_size);
    memset(static_cast<char*>(block) + m.file_size, 0, m.size - m.file_size);
  }
  return block;
}

int each_library(int (*callback)(dl_phdr_info*, size_t, void*), void* data) {
  std::vector<Library*> all;
  {
    std::lock_guard guard(load_lock);
    all = libraries;
  }
  for (Library* l : all) {
    if (l->native) continue;
    dl_phdr_info info{};
    info.dlpi_addr = l->bias;
    info.dlpi_name = l->path.c_str();
    info.dlpi_phdr = l->phdr;
    info.dlpi_phnum = l->phnum;
    info.dlpi_adds = all.size();
    const u64 args[] = {reinterpret_cast<u64>(&info), sizeof info, reinterpret_cast<u64>(data)};
    if (const int r = call_guest(reinterpret_cast<u64>(callback), args, 3)) return r;
  }
  return 0;
}

bool find_address(u64 address, void* dl_info) {
  auto* info = static_cast<Dl_info*>(dl_info);
  std::lock_guard guard(load_lock);
  for (Library* l : libraries) {
    if (l->native || address - l->start >= l->size) continue;
    *info = {l->path.c_str(), at(l->start), nullptr, nullptr};
    if (const u32* h = l->gnu_hash) {
      // The table has no count. The last chain ends it.
      const u32 *bucket = h + 4 + 2 * h[2], *chain = bucket + h[0];
      u32 last = 0;
      for (u32 i = 0; i < h[0]; i++) last = std::max(last, bucket[i]);
      while (last && !(chain[last - h[1]] & 1)) last++;
      for (u32 i = h[1]; last && i <= last; i++) {
        const Elf64_Sym& s = l->symbols[i];
        if (s.st_shndx != SHN_UNDEF && address - l->bias - s.st_value < std::max<u64>(s.st_size, 1)) {
          info->dli_sname = l->strings + s.st_name;
          info->dli_saddr = at(l->bias + s.st_value);
        }
      }
    }
    return true;
  }
  return false;
}

void note(const char* format, ...) {
  va_list args;
  va_start(args, format);
  __android_log_vprint(ANDROID_LOG_INFO, "axebridge", format, args);
  va_end(args);
}

void show_place(u64 address) {
  Dl_info i;
  if (find_address(address, &i)) note("  %s+%#llx %s", i.dli_fname, (long long)(address - reinterpret_cast<u64>(i.dli_fbase)), i.dli_sname ? i.dli_sname : "");
}

// Follows the frame pointers, as far as they stay on the stack.
void show_calls(Thread& t) {
  show_place(t.x(A64_PC));
  show_place(t.x(30));
  const u64 low = reinterpret_cast<u64>(t.stack), high = low + t.stack_size;
  u64 frame = t.x(29);
  for (int i = 0; i < 24 && frame >= low && frame < high - 16 && frame % 8 == 0; i++) {
    const u64* f = at<u64>(frame);
    show_place(f[1]);
    if (f[0] <= frame) break;
    frame = f[0];
  }
}

void die(const char* format, ...) {
  va_list args;
  va_start(args, format);
  char text[512];
  vsnprintf(text, sizeof text, format, args);
  __android_log_print(ANDROID_LOG_FATAL, "axebridge", "%s", text);
  show_place(self().x(A64_PC));
  show_place(self().x(30));
  abort();
}
