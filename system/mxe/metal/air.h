// Translates compiled Metal functions (AIR, a form of LLVM bitcode) to SPIR-V.
#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/// The memory whose address each stage gets in its push constant: 8 bytes at 0
/// for kernels and vertex functions, at 8 for fragment functions.
struct MXEArguments {
  uint64_t buffers[31];   ///< addresses of the buffers
  uint64_t constants;     ///< address of the constants that `MXEShader` returns
  uint64_t textures[2];   ///< a bit for each texture that is set
  uint32_t grid[3];       ///< threads of a kernel in all directions
  uint32_t block;         ///< size of the imageblock: width, height from bit 16, bit 31 if it has the targets
  uint64_t group[32];     ///< where each threadgroup memory starts; it has numbers of its own, 31 is the imageblock
};

/// Set 0 belongs to kernels and vertex functions, set 1 to fragment functions.
/// The binding is the index in Metal plus one of these.
enum { MXE_TEXTURES = 0, MXE_IMAGES = 128, MXE_SAMPLERS = 256, MXE_FIXED_SAMPLERS = 272, MXE_TARGETS = 384, MXE_TILES = 392 };

typedef struct MXEShader {
  uint32_t *words; size_t count;          ///< SPIR-V, entry point "main"
  uint8_t *constants; size_t constant_bytes;
  uint32_t group_memory;                  ///< bytes of threadgroup memory that the function itself declares
  /// One line each: "buffer N", "group N", "texture N DIMENSION KIND sample|read|write", "sampler N",
  /// "fixed N VALUE", "attribute N KIND WIDTH", "varying LOCATION NAME", "target N KIND"
  char *layout;
  char *error;                            ///< NULL if it worked
} MXEShader;

/// `varyings` is the layout of the vertex function, for a fragment function.
/// `several`: the targets have several samples. A fragment function that reads them runs for each one.
/// Specialization constants of kernels: 0 to 2 the threads of a group, 3 the words of threadgroup memory.
void mxe_air_translate(const void *bitcode, size_t bytes, const char *function, const char *varyings, bool several, MXEShader *out);
void mxe_air_free(MXEShader *shader);
#ifdef __cplusplus
}
#endif
