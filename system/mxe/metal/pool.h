// Memory of the device in large blocks. To ask the driver takes milliseconds with a graphics card behind Venus, and
// programs make and drop hundreds of buffers for each picture.
#pragma once
#include <vulkan/vulkan.h>

namespace metal {
struct Block;
struct Piece { Block *block = nullptr; VkDeviceMemory memory = 0; uint64_t offset = 0, bytes = 0; char *contents = nullptr; };  // `contents`: NULL if the program cannot see it
/// `kind` is the number of a kind of memory. `seen`: for buffers, which the program sees if this kind of memory allows it; the others are for images. False if there is no memory left.
bool take(uint32_t kind, uint64_t bytes, uint64_t alignment, bool seen, Piece &out);
void give(Piece &p);
}  // namespace metal
