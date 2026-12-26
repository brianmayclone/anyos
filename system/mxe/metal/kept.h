// Buffers and textures that the program has given back wait here for the next one of the same kind: programs make the
// same ones for each picture of a film, and each new one costs several questions to the driver.
#pragma once
#include "device.h"

namespace metal {
/// True if it was taken. It has no other users then, and the caller forgets it.
bool keep(Buffer *b);
bool keep(Texture *t);
/// NULL if there is none. The contents are left over from the last use.
Buffer *kept_buffer(uint64_t bytes, bool own);
Texture *kept_texture(const MXEMetalTexture &m);
/// Frees all of them, when memory is short. True if there were any.
bool drop_kept();
}  // namespace metal
