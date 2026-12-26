/* What the generated headers of Mesa's Venus need to write commands. */
#pragma once
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <vulkan/vulkan.h>
typedef uint64_t vn_object_id;
struct vn_cs_encoder { uint8_t *at, *end; };
struct vn_cs_decoder { int x; };
static inline bool vn_cs_renderer_protocol_has_api_version(uint32_t v) { (void)v; return true; }
static inline bool vn_cs_renderer_protocol_has_extension(uint32_t v) { (void)v; return true; }
static inline size_t vn_cs_encoder_get_len(const struct vn_cs_encoder *e) { (void)e; return 0; }
static inline bool vn_cs_encoder_reserve(struct vn_cs_encoder *e, size_t n) { return n <= (size_t)(e->end - e->at); }
static inline void vn_cs_encoder_write(struct vn_cs_encoder *e, size_t size, const void *v, size_t n) {
  if (size > (size_t)(e->end - e->at)) abort();
  memset(e->at, 0, size); memcpy(e->at, v, n); e->at += size;
}
static inline void vn_cs_decoder_set_fatal(const struct vn_cs_decoder *d) { (void)d; abort(); }
static inline void vn_cs_decoder_read(struct vn_cs_decoder *d, size_t s, void *v, size_t n) { (void)d; (void)s; memset(v, 0, n); }
static inline void vn_cs_decoder_peek(const struct vn_cs_decoder *d, size_t s, void *v, size_t n) { (void)d; (void)s; memset(v, 0, n); }
static inline vn_object_id vn_cs_handle_load_id(const void **h, VkObjectType t) { (void)t; return (uintptr_t)*h; }
static inline void vn_cs_handle_store_id(void **h, vn_object_id id, VkObjectType t) { (void)t; *h = (void *)(uintptr_t)id; }
