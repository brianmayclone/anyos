/* What Metal.framework asks of the graphics part in mxe-host. Both sides include
 * this file. There is one way in, so programs for Intel and ARM64 share it. */
#pragma once
#include <stddef.h>
#include <stdint.h>
#include "../msl/msl.h"

enum MXEMetalCall {
  MXE_METAL_OPEN,          /* () -> 1 if there is a device */
  MXE_METAL_NAME,          /* (text, bytes, three uint32_t or 0): name, numbers of the maker and of the card, 1 if it has memory of its own */
  MXE_METAL_BUFFER,        /* (MXEMetalBuffer *, storage mode as in Metal) -> object */
  MXE_METAL_TEXTURE,       /* (const MXEMetalTexture *) -> object */
  MXE_METAL_INSIDE,        /* (buffer, const MXEMetalTexture *, offset, bytes per row) -> texture that lies in the buffer */
  MXE_METAL_ROWS,          /* (format) -> what the bytes per row of such a texture are a multiple of */
  MXE_METAL_VIEW,          /* (texture, const MXEMetalTexture *) -> object */
  MXE_METAL_SAMPLER,       /* (const MXEMetalSampler *) -> object */
  MXE_METAL_FREE,          /* (object), once no command uses it any more */
  MXE_METAL_COPY_IN,       /* (texture, const MXEMetalRegion *) -> 1 */
  MXE_METAL_COPY_OUT,      /* (texture, const MXEMetalRegion *) -> 1 */
  MXE_METAL_PIPELINE,      /* (const MXEMetalPipeline *, error text, its bytes) -> object */
  MXE_METAL_COMMANDS,      /* () -> object that takes everything below */
  MXE_METAL_BYTES,         /* (commands, bytes, length, MXEMetalSlot *): a copy that lives as long as the commands */
  MXE_METAL_PASS,          /* (commands, const MXEMetalPass *) -> 1 */
  MXE_METAL_DRAW,          /* (commands, const MXEMetalState *, const MXEMetalDraw *) -> 1 */
  MXE_METAL_PASS_END,      /* (commands) */
  MXE_METAL_DISPATCH,      /* (commands, const MXEMetalState *, const MXEMetalDispatch *) -> 1 */
  MXE_METAL_COPY,          /* (commands, const MXEMetalCopy *) -> 1 */
  MXE_METAL_COMMIT,        /* (commands) -> 1 */
  MXE_METAL_WAIT,          /* (commands, nanoseconds) -> 1 finished, 0 not yet, 2 failed */
  MXE_METAL_COMPILE,       /* (const MXESource *, MXECompiled *) */
  MXE_METAL_COMPILED_FREE, /* (MXECompiled *) */
  MXE_METAL_TILES,         /* (commands, const MXEMetalState *, threads of a tile): a kernel over the targets of the open pass */
  MXE_METAL_FENCE,         /* (0, commands, opaque fence identity, update) outside rendering */
  MXE_METAL_VOLUME,        /* (0, const MXEMetalTexture *, buffer or 0 for layout only, MXEMetalVolume *) */
};

typedef struct { uint64_t offset, bytes, row, alignment; } MXEMetalVolume;
typedef struct { uint64_t bytes; void *contents; uint64_t address; } MXEMetalBuffer; /* the last two are answers; `contents` may bring memory of the program to share */
typedef struct { uint32_t type, format, width, height, depth, mipmaps, samples, layers, usage, first_mipmap, first_layer; uint8_t swizzle[4]; } MXEMetalTexture; /* numbers as in Metal */
typedef struct { uint32_t min, mag, mip, s, t, r, border, compare, anisotropy, unnormalized; float least, most; } MXEMetalSampler;
typedef struct { uint32_t x, y, z, width, height, depth, mipmap, layer; void *bytes; uint64_t row, image; } MXEMetalRegion;

/* `code` is the bitcode of one function. */
typedef struct { const void *code; uint64_t bytes; const char *name; } MXEMetalFunction;
typedef struct { uint32_t format, blends, source, target, operation, source_alpha, target_alpha, operation_alpha, mask; } MXEMetalTarget;
typedef struct { uint32_t format, offset, buffer; } MXEMetalAttribute;    /* format 0: not used */
typedef struct { uint32_t stride, step, rate; } MXEMetalLayout;
typedef struct {
  MXEMetalFunction first, fragment;  /* a kernel, or a vertex function and perhaps a fragment function */
  uint32_t draws, samples, depth, stencil, alpha_to_coverage; MXEMetalTarget targets[8]; MXEMetalAttribute attributes[31]; MXEMetalLayout layouts[31];
} MXEMetalPipeline;

typedef struct { uint64_t object, offset; } MXEMetalSlot;
typedef struct { MXEMetalSlot buffers[31]; uint64_t textures[128], samplers[16]; } MXEMetalStage;
typedef struct { uint32_t compare, fail, depth_fail, pass, read, write, reference; } MXEMetalStencil;
/* Everything that a draw or a kernel depends on. Encoders of Metal keep it, so nothing is remembered on this side. */
typedef struct {
  uint64_t pipeline; MXEMetalStage stages[2];  /* kernel or vertex, fragment */
  double viewport[6]; uint32_t scissor[4], cull, winding, lines, clamps, depth_compare, depth_write, stencil_on; MXEMetalStencil front, back; float bias, slope, bias_clamp, blend[4];
  uint32_t group_memory[31];
  uint32_t block[2];           ///< width and height of the imageblock, 0 as the thread group
} MXEMetalState;
typedef struct { uint32_t primitive, index_type, first, count, instances, base_instance; int32_t base_vertex; uint32_t indexed; MXEMetalSlot indices, indirect; } MXEMetalDraw;
typedef struct { uint32_t threads[3], group[3]; MXEMetalSlot indirect; } MXEMetalDispatch;  /* threads of the whole grid */

typedef struct { uint64_t texture, resolve; uint32_t load, store, mipmap, layer, resolve_mipmap, resolve_layer; double clear[4]; } MXEMetalAttachment;
typedef struct { MXEMetalAttachment targets[8], depth, stencil; uint32_t width, height, layers; } MXEMetalPass;

enum { MXE_COPY_BUFFER, MXE_COPY_IN, MXE_COPY_OUT, MXE_COPY_TEXTURE, MXE_COPY_FILL, MXE_COPY_MIPMAPS };
typedef struct { uint32_t what, value; MXEMetalSlot from, to; uint64_t bytes, row, image, from_texture, to_texture; uint32_t from_at[3], to_at[3], size[3], from_mipmap, from_layer, to_mipmap, to_layer; } MXEMetalCopy;

#ifdef __cplusplus
extern "C"
#endif
uint64_t mxe_metal(uint64_t call, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e);
