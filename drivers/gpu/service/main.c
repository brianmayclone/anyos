/* SPDX-License-Identifier: MIT
 *
 * The graphics service of anyOS, see docs/graphics-api.md. It runs the Vulkan
 * driver of the card, or the one for the processor, for all programs. The
 * kernel brings the jobs. Commands come through memory that is shared with the
 * program, virglrenderer's Venus part reads them there and calls the driver.
 *
 * Contents of that memory come from programs and are not trusted. Checking
 * them is up to Venus, and to the driver for shaders. */
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "virglrenderer.h"
#include "venus_hw.h"
#include "vkr_renderer.h"

/* The same as in kernel/src/drivers/gpu/service.rs */
enum { VENUS = 4 }; /* the number of this command format in virtio */
enum { DOOR = 0x41595653, REGISTER = 0, NEXT = 1, ANSWER = 2, CAPS_BYTES = 256 };
enum { OPEN = 1, CLOSE = 2, MEMORY = 3, CONTROL = 4 };
struct job {
   uint32_t id, op, instance, resource;
   uint64_t bytes, memory;
   uint32_t count, words[35];
};
_Static_assert(sizeof(struct job) == 176, "layout shared with the kernel");

static long door(const void *a, long b, long c, long op)
{
   return syscall(DOOR, a, b, c, op, 0L, 0L);
}

static void retired(uint32_t context, uint32_t ring, uint64_t fence)
{
   /* Programs wait through Vulkan, fences of the transport are not used. */
   (void)context, (void)ring, (void)fence;
}

static void message(enum virgl_log_level_flags level, const char *text, void *data)
{
   (void)data;
   if (level >= VIRGL_LOG_LEVEL_WARNING)
      fprintf(stderr, "graphics service: %s", text);
}

/* Returns success and, for memory, the descriptor of its pages. */
static bool work(struct job *job, int *fd)
{
   switch (job->op) {
   case OPEN:
      return vkr_renderer_create_context(job->instance, VENUS, 5, "anyos");
   case CLOSE:
      vkr_renderer_destroy_context(job->instance);
      return true;
   case CONTROL:
      return job->count <= 35 && vkr_renderer_submit_cmd(job->instance, job->words, job->count * 4);
   case MEMORY: {
      enum virgl_resource_fd_type type;
      uint32_t caching;
      struct virgl_resource_vulkan_info info;
      return vkr_renderer_create_resource(job->instance, job->resource, job->memory, job->bytes,
                                          VIRGL_RENDERER_BLOB_FLAG_USE_MAPPABLE, &type, fd, &caching, &info);
   }
   }
   return false;
}

int main(void)
{
   static const struct vkr_renderer_callbacks callbacks = { message, retired };
   union {
      struct virgl_renderer_capset_venus venus;
      uint32_t words[CAPS_BYTES / 4];
   } caps = { 0 };

   signal(SIGPIPE, SIG_IGN);
   if (!vkr_get_capset(&caps, 0) || !vkr_renderer_init(VKR_RENDERER_THREAD_SYNC | VKR_RENDERER_ASYNC_FENCE_CB, &callbacks)) {
      fprintf(stderr, "graphics service: no Vulkan driver\n");
      return 1;
   }
   /* After the standard ones: rings wake whoever sleeps, see the patch. */
   _Static_assert(sizeof caps.venus == 160, "words[40] is free");
   caps.words[40] = 1;
   if (door(&caps, sizeof caps, 0, REGISTER)) {
      perror("graphics service: not accepted by the kernel");
      return 1;
   }
   for (struct job job;;) {
      if (door(&job, sizeof job, 0, NEXT)) {
         if (errno == EINTR)
            continue;
         perror("graphics service");
         return 1;
      }
      int fd = -1;
      bool good = work(&job, &fd);
      /* Nobody waits after closing, or any more. That is no error. */
      syscall(DOOR, (long)job.id, (long)good, (long)fd, (long)ANSWER, 0L, 0L);
      if (fd >= 0)
         close(fd);
   }
}
