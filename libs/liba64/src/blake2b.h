// BLAKE2b (RFC 7693) with 32 bytes of output, with or without a key.
#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>

// Android's C library has no explicit_bzero. The empty instruction reads the
// memory for the compiler, so that it has to clear it.
inline void wipe(void *memory, size_t size) {
    std::memset(memory, 0, size);
    __asm__ volatile("" : : "r"(memory) : "memory");
}

struct Blake2b {
    using Digest = std::array<unsigned char, 32>;
    static constexpr size_t key_size = 32;

    explicit Blake2b(const unsigned char* key = nullptr) {
        for (int i = 0; i < 8; i++) h[i] = iv[i];
        h[0] ^= 0x01010000 ^ (key ? key_size << 8 : 0) ^ sizeof(Digest);
        if (!key) return;
        std::memcpy(block, key, key_size);
        have = sizeof block;
        secret = true;
    }
    // The state of a keyed one is as good as the key.
    ~Blake2b() { wipe(this, sizeof *this); }
    Blake2b(const Blake2b&) = delete;
    Blake2b& operator=(const Blake2b&) = delete;

    Blake2b& add(const void* data, size_t size) {
        const auto* p = static_cast<const unsigned char*>(data);
        while (size) {
            // The last block is known only at the end, so a full one waits.
            if (have == sizeof block) {
                length += have;
                mix(false);
                have = 0;
            }
            const size_t n = size < sizeof block - have ? size : sizeof block - have;
            std::memcpy(block + have, p, n);
            have += n; p += n; size -= n;
        }
        return *this;
    }
    Digest end() {
        length += have;
        std::memset(block + have, 0, sizeof block - have);
        mix(true);
        Digest d;
        std::memcpy(d.data(), h, d.size());
        return d;
    }

private:
    static constexpr std::uint64_t iv[8] = {
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179};
    static constexpr unsigned char order[10][16] = {
        {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15}, {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
        {11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4}, {7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8},
        {9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13}, {2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9},
        {12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11}, {13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10},
        {6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5}, {10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0}};

    std::uint64_t h[8], length = 0;
    unsigned char block[128] = {};  // zeros follow the key
    size_t have = 0;
    bool secret = false;

    void mix(bool last) {
        std::uint64_t m[16], v[16];
        std::memcpy(m, block, sizeof m);
        for (int i = 0; i < 8; i++) v[i] = h[i], v[i + 8] = iv[i];
        v[12] ^= length;
        if (last) v[14] = ~v[14];
        const auto turn = [](std::uint64_t x, int n) { return x >> n | x << (64 - n); };
        const auto g = [&](int a, int b, int c, int d, std::uint64_t x, std::uint64_t y) {
            v[a] += v[b] + x; v[d] = turn(v[d] ^ v[a], 32);
            v[c] += v[d];     v[b] = turn(v[b] ^ v[c], 24);
            v[a] += v[b] + y; v[d] = turn(v[d] ^ v[a], 16);
            v[c] += v[d];     v[b] = turn(v[b] ^ v[c], 63);
        };
        for (int round = 0; round < 12; round++) {
            const unsigned char* s = order[round % 10];
            g(0, 4, 8, 12, m[s[0]], m[s[1]]);   g(1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(2, 6, 10, 14, m[s[4]], m[s[5]]);  g(3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(0, 5, 10, 15, m[s[8]], m[s[9]]);  g(1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(2, 7, 8, 13, m[s[12]], m[s[13]]); g(3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for (int i = 0; i < 8; i++) h[i] ^= v[i] ^ v[i + 8];
        if (secret) {
            wipe(m, sizeof m);
            wipe(v, sizeof v);
        }
    }
};
