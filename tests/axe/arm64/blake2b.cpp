// blake2b.cpp: reads a key of 0 or 32 bytes as hex, then a size. Prints the
// digest of the bytes 0, 1, 2, … in pieces of different sizes.
#include "../../../libs/liba64/src/blake2b.h"

#include <cstdio>
#include <cstdlib>
#include <vector>

int main(int, char** argv) {
    unsigned char key[32];
    for (int i = 0; argv[1][0] && i < 32; i++) sscanf(argv[1] + 2 * i, "%2hhx", key + i);
    std::vector<unsigned char> data(atoi(argv[2]));
    for (size_t i = 0; i < data.size(); i++) data[i] = i;
    for (size_t piece : {size_t{1}, size_t{7}, size_t{128}, data.size() + 1}) {
        Blake2b hash(argv[1][0] ? key : nullptr);
        for (size_t at = 0; at < data.size(); at += piece) hash.add(data.data() + at, std::min(piece, data.size() - at));
        for (unsigned char c : hash.end()) printf("%02x", c);
        puts("");
    }
}
