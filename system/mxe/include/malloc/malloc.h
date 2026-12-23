/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <mach/kern_return.h>
#include <mach/vm_types.h>
#include <stddef.h>
#include <sys/cdefs.h>
struct _malloc_zone_t;
struct malloc_introspection_t { kern_return_t (*enumerator)(task_t, void *, unsigned, vm_address_t, void *, void *); size_t (*good_size)(struct _malloc_zone_t *, size_t);
  unsigned (*check)(struct _malloc_zone_t *); void (*print)(struct _malloc_zone_t *, unsigned); void (*log)(struct _malloc_zone_t *, void *); void (*force_lock)(struct _malloc_zone_t *);
  void (*force_unlock)(struct _malloc_zone_t *); void (*statistics)(struct _malloc_zone_t *, void *); };
typedef struct _malloc_zone_t { void *reserved1, *reserved2; size_t (*size)(struct _malloc_zone_t *, const void *); void *(*malloc)(struct _malloc_zone_t *, size_t);
  void *(*calloc)(struct _malloc_zone_t *, size_t, size_t); void *(*valloc)(struct _malloc_zone_t *, size_t); void (*free)(struct _malloc_zone_t *, void *);
  void *(*realloc)(struct _malloc_zone_t *, void *, size_t); void (*destroy)(struct _malloc_zone_t *); const char *zone_name; unsigned (*batch_malloc)(struct _malloc_zone_t *, size_t, void **, unsigned);
  void (*batch_free)(struct _malloc_zone_t *, void **, unsigned); struct malloc_introspection_t *introspect; unsigned version; void *(*memalign)(struct _malloc_zone_t *, size_t, size_t);
  void (*free_definite_size)(struct _malloc_zone_t *, void *, size_t); } malloc_zone_t;
__BEGIN_DECLS
size_t malloc_size(const void *); size_t malloc_good_size(size_t); malloc_zone_t *malloc_default_zone(void); malloc_zone_t *malloc_create_zone(vm_size_t, unsigned); void malloc_destroy_zone(malloc_zone_t *);
void *malloc_zone_malloc(malloc_zone_t *, size_t); void *malloc_zone_calloc(malloc_zone_t *, size_t, size_t); void *malloc_zone_valloc(malloc_zone_t *, size_t); void malloc_zone_free(malloc_zone_t *, void *);
void *malloc_zone_realloc(malloc_zone_t *, void *, size_t); void *malloc_zone_memalign(malloc_zone_t *, size_t, size_t); malloc_zone_t *malloc_zone_from_ptr(const void *);
void malloc_set_zone_name(malloc_zone_t *, const char *); const char *malloc_get_zone_name(malloc_zone_t *);
__END_DECLS
