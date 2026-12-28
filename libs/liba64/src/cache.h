// Translated blocks for all threads of a process and, in a file, for its next
// start. A block is only taken over if the ARM64 code it was made from is
// still the same, byte for byte.
#pragma once

#include <atomic>
#include <cerrno>
#include <cpuid.h>
#include <cstring>
#include <fcntl.h>
#include <link.h>
#include <memory>
#include <mutex>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>
#include <utility>
#include <vector>

#include <dynarmic/interface/A64/config.h>

#include "blake2b.h"

using Dynarmic::A64::StoredBlock;
using Dynarmic::A64::StoredFix;

inline std::uint64_t mix(const void* data, size_t size, std::uint64_t h) {
    const auto* p = static_cast<const unsigned char*>(data);
    const auto step = [&](std::uint64_t v) {
        const auto r = static_cast<unsigned __int128>(h ^ v) * 0x9e3779b97f4a7c15u;
        h = static_cast<std::uint64_t>(r) ^ static_cast<std::uint64_t>(r >> 64);
    };
    for (; size >= 8; p += 8, size -= 8) {
        std::uint64_t v;
        std::memcpy(&v, p, 8);
        step(v);
    }
    std::uint64_t v = size;
    std::memcpy(reinterpret_cast<unsigned char*>(&v) + 1, p, size);
    step(v);
    return h;
}

// Translated code fits this build of the library on this kind of processor.
inline std::uint64_t translator_identity() {
    static const std::uint64_t identity = [] {
        struct State { std::uint64_t place, hash; } state{reinterpret_cast<std::uint64_t>(&translator_identity), 1};
        dl_iterate_phdr([](dl_phdr_info* info, size_t, void* data) {
            auto& s = *static_cast<State*>(data);
            for (int pass = 0; pass < 2; pass++) {
                // The build ID of the linker covers the whole content, and strip keeps it.
                for (int i = 0; pass && i < info->dlpi_phnum; i++) {
                    const auto& h = info->dlpi_phdr[i];
                    if (h.p_type != PT_NOTE) continue;
                    const auto* note = reinterpret_cast<const unsigned char*>(info->dlpi_addr + h.p_vaddr);
                    for (std::uint64_t at = 0; at + 12 <= h.p_memsz;) {
                        std::uint32_t n[3];  // sizes of name and content, kind
                        std::memcpy(n, note + at, sizeof n);
                        const std::uint64_t align = h.p_align == 8 ? 7 : 3;
                        const std::uint64_t content = (at + 12 + n[0] + align) & ~align, end = content + n[1];
                        if (end > h.p_memsz) break;
                        // Shorter ones are not made from the content.
                        if (n[2] == NT_GNU_BUILD_ID && n[0] == 4 && !std::memcmp(note + at + 12, "GNU", 4) && n[1] >= 16) {
                            s.hash = mix(note + content, n[1], s.hash);
                            return 1;
                        }
                        at = (end + align) & ~align;
                    }
                }
                for (int i = 0; i < info->dlpi_phnum; i++) {
                    const auto& h = info->dlpi_phdr[i];
                    const std::uint64_t start = info->dlpi_addr + h.p_vaddr;
                    if (h.p_type != PT_LOAD || !(h.p_flags & PF_X)) continue;
                    if (pass) s.hash = mix(reinterpret_cast<const void*>(start), h.p_filesz, s.hash);
                    else if (s.place >= start && s.place < start + h.p_memsz) goto found;
                }
                return 0;
            found:;
            }
            return 1;
        }, &state);
        unsigned a, b, c, d;
        const auto add = [&](std::initializer_list<unsigned> v) { state.hash = mix(v.begin(), v.size() * 4, state.hash); };
        if (__get_cpuid(1, &a, &b, &c, &d)) add({a, c, d});  // b differs between cores
        if (__get_cpuid_count(7, 0, &a, &b, &c, &d)) add({b, c, d});
        if (__get_cpuid(0x80000001, &a, &b, &c, &d)) add({c, d});
        return state.hash;
    }();
    return identity;
}

struct a64_cache {
    // In the file: Head, then parts. A part: Part, its entries, their data.
    struct Head { std::uint64_t magic, translator, owner, unused; };
    struct Part { std::uint64_t magic, count, size, check; };  // check covers the entries
    struct Entry {
        std::uint64_t location;
        std::uint64_t data;  // from the start of the data; in memory the address
        std::uint32_t guest_size, code_size, fix_count, check;

        // Guest code, places to fix, translated code
        size_t fixes_at() const { return (guest_size + 7) & ~size_t{7}; }
        size_t code_at() const { return fixes_at() + fix_count * sizeof(StoredFix); }
        size_t size() const { return (code_at() + code_size + 7) & ~size_t{7}; }
        const unsigned char* bytes() const { return reinterpret_cast<const unsigned char*>(data); }
        // The guest code is that from the program counter on, then what
        // StoredFix::Guest names. f(address, size, bytes) until one is false.
        template<typename F>
        bool each_piece(std::uint64_t pc, F&& f) const {
            const auto* fixes = reinterpret_cast<const StoredFix*>(bytes() + fixes_at());
            std::uint64_t more = 0;
            for (std::uint32_t i = 0; i < fix_count; i++) if (fixes[i].kind == StoredFix::Guest) more += fixes[i].offset;
            if (more >= guest_size) return false;
            const unsigned char* at = bytes();
            const std::uint32_t first = guest_size - static_cast<std::uint32_t>(more);
            if (!f(pc, first, at)) return false;
            at += first;
            for (std::uint32_t i = 0; i < fix_count; i++) {
                if (fixes[i].kind != StoredFix::Guest) continue;
                if (!fixes[i].offset || !f(fixes[i].target, fixes[i].offset, at)) return false;
                at += fixes[i].offset;
            }
            return true;
        }
    };
    static constexpr std::uint64_t head_magic = 0x3165686361633461, part_magic = 0x3174726170343661;
    static constexpr std::uint64_t sealed_magic = 0x31656c6165733461;

    // A sealed file is for places where other programs can write. After the
    // start of a part follow its seal, the entries, a digest for each of them
    // and the data. The seal is made with the key and covers all but the data,
    // which the digests cover. So the key is needed to open the file and to add
    // to it, but not to use it: a process can forget the key before it gives up
    // its rights. An old part that somebody puts back is harmless, as every
    // block is compared with the code of the program.
    using Digest = Blake2b::Digest;
    bool sealed = false, has_key = false;
    unsigned char key[Blake2b::key_size] = {};
    int source = -1;  // the sealed file, read piece by piece: what was checked must not change
    std::vector<Digest> digests;  // Entry::check of a loaded entry is its place here

    Digest seal(const Part& part, const void* entries, const void* sums) const {
        Blake2b hash(key);
        const std::uint64_t about[] = {sealed_magic, translator_identity(), owner};
        hash.add(about, sizeof about).add(&part, sizeof part).add(entries, part.count * sizeof(Entry));
        return hash.add(sums, part.count * sizeof(Digest)).end();
    }
    static bool same(const Digest& a, const Digest& b) {
        unsigned char differs = 0;
        for (size_t i = 0; i < a.size(); i++) differs |= a[i] ^ b[i];
        return !differs;
    }
    void forget_key() {
        explicit_bzero(key, sizeof key);
        has_key = false;
    }
    static constexpr size_t max_block = 1 << 20;

    static std::uint32_t check(const void* p, size_t n, std::uint64_t seed) {
        const std::uint64_t h = mix(p, n, seed);
        return static_cast<std::uint32_t>(h ^ h >> 32);
    }

    // Open addressing. Entries are never removed, only replaced by newer ones.
    struct Table {
        std::vector<Entry> slots;
        size_t used = 0;
        Entry* place(std::uint64_t location) {
            const size_t mask = slots.size() - 1;
            size_t i = (location * 0x9e3779b97f4a7c15u) >> 20 & mask;
            while (slots[i].data && slots[i].location != location) i = (i + 1) & mask;
            return &slots[i];
        }
        void reserve(size_t more) {
            size_t size = slots.empty() ? 1 << 10 : slots.size();
            while ((used + more) * 2 > size) size *= 2;
            if (size == slots.size()) return;
            std::vector<Entry> old(size);
            old.swap(slots);
            for (const Entry& e : old) if (e.data) *place(e.location) = e;
        }
        void put(const Entry& e) {
            reserve(1);
            Entry* to = place(e.location);
            used += !to->data;
            *to = e;
        }
    };

    Table loaded;  // constant once threads run
    std::mutex lock;
    // What this process has translated. Other threads mostly need a block soon
    // after the first one or not at all, so only the last ones stay: the
    // younger generation, and the one before until the younger is full. A
    // generation lives longer while some of it is not in the file yet.
    struct Generation {
        static constexpr size_t full = 8 << 20;
        Table table;
        std::vector<Entry> unsaved;
        std::vector<std::unique_ptr<unsigned char[]>> chunks;
        unsigned char* next = nullptr;
        size_t left = 0, size = 0;
    };
    std::shared_ptr<Generation> young = std::make_shared<Generation>(), old;
    std::vector<std::shared_ptr<Generation>> waiting;  // full and not in the file
    bool saves = true;
    std::vector<std::pair<void*, size_t>> maps;
    std::uint64_t file_end = 0, owner = 0;
    std::atomic<std::uint64_t> reused{0}, added{0};

    ~a64_cache() {
        for (const auto& [p, n] : maps) munmap(p, n);
        if (source >= 0) close(source);
        forget_key();
    }

    // What is not from the file is copied to `copy`: it may go at any time.
    bool get(std::uint64_t location, Entry& e, std::vector<unsigned char>& copy) {
        if (!loaded.slots.empty()) {
            const Entry* found = loaded.place(location);
            if (found->data) {
                e = *found;
                if (sealed) {
                    // First the copy, then the check: others can write the file.
                    copy.resize(e.size());
                    if (take(source, copy.data(), copy.size(), e.data) && same(Blake2b().add(copy.data(), copy.size()).end(), digests[e.check])) {
                        e.data = reinterpret_cast<std::uint64_t>(copy.data());
                        return true;
                    }
                }
                // The file may be damaged. Everything else in it was checked.
                else if (check(e.bytes(), e.code_at() + e.code_size, location) == e.check) return true;
            }
        }
        std::lock_guard guard(lock);
        for (Generation* g : {young.get(), old.get()}) {
            if (!g || g->table.slots.empty()) continue;
            const Entry* found = g->table.place(location);
            if (!found->data) continue;
            e = *found;
            copy.assign(e.bytes(), e.bytes() + e.size());
            e.data = reinterpret_cast<std::uint64_t>(copy.data());
            return true;
        }
        return false;
    }

    void add(std::uint64_t key, const StoredBlock& b, const std::vector<unsigned char>& guest) {
        Entry e{key, 0, static_cast<std::uint32_t>(guest.size()), b.code_size, b.fix_count, 0};
        const size_t size = e.size();
        if (size > max_block) return;
        std::lock_guard guard(lock);
        if (young->size > Generation::full) {
            if (!young->unsaved.empty()) waiting.push_back(young);
            old = std::exchange(young, std::make_shared<Generation>());
        }
        Generation& g = *young;
        if (g.left < size) {
            g.left = std::max<size_t>(size, 1 << 18);
            g.chunks.emplace_back(new unsigned char[g.left]);
            g.next = g.chunks.back().get();
        }
        unsigned char* const to = g.next;
        g.next += size;
        g.left -= size;
        g.size += size;
        std::memset(to, 0, size);
        std::memcpy(to, guest.data(), guest.size());
        std::memcpy(to + e.fixes_at(), b.fixes, b.fix_count * sizeof(StoredFix));
        std::memcpy(to + e.code_at(), b.code, b.code_size);
        e.data = reinterpret_cast<std::uint64_t>(to);
        e.check = check(to, e.code_at() + e.code_size, e.location);
        g.table.put(e);
        if (saves) g.unsaved.push_back(e);
        added.fetch_add(1, std::memory_order_relaxed);
    }

    // Before threads run. False if the file has to be started anew.
    bool open(int fd, std::uint64_t owner_) {
        owner = owner_;
        struct stat s;
        Head head;
        if (fstat(fd, &s) || pread(fd, &head, sizeof head, 0) != sizeof head) return false;
        if (head.magic != head_magic || head.translator != translator_identity() || head.owner != owner) return false;
        const size_t length = s.st_size;
        void* map = mmap(nullptr, length, PROT_READ, MAP_SHARED, fd, 0);
        if (map == MAP_FAILED) return false;
        maps.emplace_back(map, length);
        const auto* base = static_cast<const unsigned char*>(map);
        size_t at = sizeof head;
        // The last part may be incomplete. The next one goes in its place.
        while (length - at >= sizeof(Part)) {
            Part part;
            std::memcpy(&part, base + at, sizeof part);
            const size_t room = length - at - sizeof part;
            if (part.magic != part_magic || part.count > room / sizeof(Entry) || part.size > room - part.count * sizeof(Entry) || part.size % 8) break;
            const auto* entries = reinterpret_cast<const Entry*>(base + at + sizeof part);
            if (mix(entries, part.count * sizeof(Entry), part.count ^ part.size) != part.check) break;
            const std::uint64_t data = reinterpret_cast<std::uint64_t>(entries + part.count);
            loaded.reserve(part.count);
            for (size_t i = 0; i < part.count; i++) {
                Entry e = entries[i];
                if (e.guest_size > max_block || e.code_size > max_block || e.fix_count > max_block || e.data % 8 || e.data > part.size || e.size() > part.size - e.data) continue;
                e.data += data;
                loaded.put(e);
            }
            at += sizeof part + part.count * sizeof(Entry) + part.size;
        }
        file_end = at;
        return true;
    }

    // The same for a sealed file. It is read through a descriptor of its own.
    bool open_sealed(int fd, std::uint64_t owner_, const unsigned char* key_) {
        owner = owner_;
        sealed = has_key = true;
        std::memcpy(key, key_, sizeof key);
        struct stat s;
        Head head;
        if (fstat(fd, &s) || !take(fd, &head, sizeof head, 0)) return false;
        if (head.magic != sealed_magic || head.translator != translator_identity() || head.owner != owner) return false;
        if ((source = fcntl(fd, F_DUPFD_CLOEXEC, 3)) < 0) return false;
        const std::uint64_t length = s.st_size;
        std::uint64_t at = sizeof head;
        std::vector<Entry> entries;
        std::vector<Digest> sums;
        constexpr size_t each = sizeof(Entry) + sizeof(Digest), before = sizeof(Part) + sizeof(Digest);
        while (length > at && length - at >= before) {
            Part part;
            Digest mark;
            if (!take(source, &part, sizeof part, at) || !take(source, &mark, sizeof mark, at + sizeof part)) break;
            const std::uint64_t room = length - at - before;
            if (part.magic != part_magic || part.count > room / each || part.size > room - part.count * each || part.size % 8) break;
            entries.resize(part.count);
            sums.resize(part.count);
            const std::uint64_t list = at + before, data = list + part.count * each;
            if (!take(source, entries.data(), part.count * sizeof(Entry), list) ||
                !take(source, sums.data(), part.count * sizeof(Digest), list + part.count * sizeof(Entry))) break;
            if (!same(seal(part, entries.data(), sums.data()), mark)) break;
            loaded.reserve(part.count);
            for (size_t i = 0; i < part.count; i++) {
                Entry e = entries[i];
                if (e.guest_size > max_block || e.code_size > max_block || e.fix_count > max_block || e.data % 8 || e.data > part.size || e.size() > part.size - e.data) continue;
                e.data += data;
                e.check = static_cast<std::uint32_t>(digests.size());
                digests.push_back(sums[i]);
                loaded.put(e);
            }
            at = data + part.size;
        }
        file_end = at;
        return true;
    }

    // This process will not write the file.
    void only_read() {
        std::lock_guard guard(lock);
        forget_key();
        saves = false;
        waiting.clear();
        std::vector<Entry>().swap(young->unsaved);
    }

    static bool take(int fd, void* data, size_t size, std::uint64_t at) {
        auto* p = static_cast<unsigned char*>(data);
        while (size) {
            const ssize_t n = pread(fd, p, size, at);
            if (n < 0 && errno == EINTR) continue;
            if (n <= 0) return false;
            p += n; size -= n; at += n;
        }
        return true;
    }
    static bool put(int fd, const void* data, size_t size, std::uint64_t at) {
        const auto* p = static_cast<const unsigned char*>(data);
        while (size) {
            const ssize_t n = pwrite(fd, p, size, at);
            if (n <= 0) return false;
            p += n; size -= n; at += n;
        }
        return true;
    }

    // Appends what is new. By one thread of one process at a time.
    std::int64_t save(int fd) {
        std::vector<Entry> list;
        std::vector<std::shared_ptr<Generation>> from_these;
        {
            std::lock_guard guard(lock);
            if (sealed && !has_key) return -1;
            from_these.swap(waiting);
            from_these.push_back(young);
            for (const auto& g : from_these) {
                list.insert(list.end(), g->unsaved.begin(), g->unsaved.end());
                std::vector<Entry>().swap(g->unsaved);
            }
        }
        if (!file_end) {
            const Head head{sealed ? sealed_magic : head_magic, translator_identity(), owner, 0};
            if (ftruncate(fd, 0) || !put(fd, &head, sizeof head, 0)) return -1;
            file_end = sizeof head;
        }
        if (list.empty()) return file_end;
        // The data goes out in pieces: a second copy of all of it would be large.
        std::vector<const unsigned char*> from;
        std::vector<Digest> sums;
        std::uint64_t size = 0;
        for (Entry& e : list) {
            from.push_back(e.bytes());
            if (sealed) sums.push_back(Blake2b().add(e.bytes(), e.size()).end());
            e.data = size;
            size += e.size();
        }
        const size_t entries = list.size() * sizeof(Entry);
        const Part part{part_magic, list.size(), size, mix(list.data(), entries, list.size() ^ size)};
        // The start last: without it the part does not count.
        std::uint64_t at = file_end + sizeof part;
        if (sealed) {
            const Digest mark = seal(part, list.data(), sums.data());
            if (!put(fd, &mark, sizeof mark, at)) return -1;
            at += sizeof mark;
        }
        if (!put(fd, list.data(), entries, at)) return -1;
        at += entries;
        if (!put(fd, sums.data(), sums.size() * sizeof(Digest), at)) return -1;
        at += sums.size() * sizeof(Digest);
        std::vector<unsigned char> piece;
        for (size_t i = 0; i < list.size(); i++) {
            piece.insert(piece.end(), from[i], from[i] + list[i].size());
            if (piece.size() < 1 << 20 && i + 1 < list.size()) continue;
            if (!put(fd, piece.data(), piece.size(), at)) return -1;
            at += piece.size();
            piece.clear();
        }
        if (!put(fd, &part, sizeof part, file_end)) return -1;
        return file_end = at;
    }
};
