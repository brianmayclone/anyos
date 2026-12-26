/* SPDX-License-Identifier: MIT
 *
 * The graphics service of anyOS, see docs/graphics-api.md. It keeps workers
 * ready. A worker runs the Vulkan driver of the card, or the one for the
 * processor, for one instance of one program. The kernel brings the jobs and
 * ends the worker with the instance. Commands come through memory that is shared with the
 * program, virglrenderer's Venus part reads them there and calls the driver.
 *
 * Contents of that memory come from programs and are not trusted. Venus checks
 * the commands, but drivers are large and compile the shaders of programs. So
 * a worker counts as lost from its first job on: before that it gives up its
 * rights and all system calls that reach files, the network or processes. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <math.h>
#include <poll.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#include <vulkan/vulkan.h>

#include "virglrenderer.h"
#include "venus_hw.h"
#include "vkr_renderer.h"

/* The same as in kernel/src/drivers/gpu/service.rs */
enum { VENUS = 4 }; /* the number of this command format in virtio */
enum { DOOR = 0x41595653, REGISTER = 0, NEXT = 1, ANSWER = 2, JOIN = 3, REACHED = 4, CAPS_BYTES = 256 };
enum { SPARE = 2, NOBODY = 65534, JOB_SECONDS = 10 };
enum { OPEN = 1, MEMORY = 3, CONTROL = 4, FREE = 5, COMMANDS = 6, FENCE = 7 };
enum { LONGEST = 64 << 10 };
struct job {
   uint32_t id, op, instance, resource;
   uint64_t bytes, memory;
   uint32_t count, words[35];
};
/* Commands of a guest follow the job, `bytes` of them. */
struct order {
   struct job job;
   uint64_t commands[LONGEST / 8];
};
_Static_assert(sizeof(struct job) == 176 && offsetof(struct order, commands) == 176, "layout shared with the kernel");

static long door(const void *a, long b, long c, long op)
{
   return syscall(DOOR, a, b, c, op, 0L, 0L);
}

static void retired(uint32_t context, uint32_t ring, uint64_t fence)
{
   (void)context; /* a worker has only one */
   syscall(DOOR, (long)ring, (long)fence, 0L, (long)REACHED, 0L, 0L);
}

static void message(enum virgl_log_level_flags level, const char *text, void *data)
{
   (void)data;
   if (level >= VIRGL_LOG_LEVEL_WARNING)
      fprintf(stderr, "graphics service: %s", text);
}

/* Returns success and, for memory, the descriptor of its pages. */
static bool work(struct order *order, int *fd)
{
   struct job *job = &order->job;
   switch (job->op) {
   case OPEN:
      return vkr_renderer_create_context(job->instance, VENUS, 5, "anyos");
   case CONTROL:
      return job->count <= 35 && vkr_renderer_submit_cmd(job->instance, job->words, job->count * 4);
   case COMMANDS:
      return job->bytes <= LONGEST && vkr_renderer_submit_cmd(job->instance, order->commands, job->bytes);
   case FENCE:
      return vkr_renderer_submit_fence(job->instance, VIRGL_RENDERER_FENCE_FLAG_MERGEABLE, job->resource, job->memory);
   case FREE:
      vkr_renderer_destroy_resource(job->instance, job->resource);
      return true;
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

/* The drivers are part of this program. A Vulkan loader would look for files
 * whenever a program opens Vulkan. */
VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_icdGetInstanceProcAddr(VkInstance instance, const char *name);
static const struct driver {
   const char *name;
   PFN_vkGetInstanceProcAddr get;
} drivers[] = {
   { "processor", vk_icdGetInstanceProcAddr },
};
static const struct driver *driver;

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char *name)
{
   return driver->get(instance, name);
}

/* Compiled shaders call these. LLVM cannot look them up in a static program. */
void LLVMAddSymbol(const char *name, void *value);
static void name_functions(void)
{
#define NAME(function) LLVMAddSymbol(#function, (void *)(uintptr_t)function);
#define BOTH(function) NAME(function) NAME(function##f)
   NAME(memcpy) NAME(memmove) NAME(memset)
   BOTH(sin) BOTH(cos) BOTH(tan) BOTH(asin) BOTH(acos) BOTH(atan) BOTH(atan2) BOTH(sinh) BOTH(cosh) BOTH(tanh)
   BOTH(exp) BOTH(exp2) BOTH(log) BOTH(log2) BOTH(log10) BOTH(pow) BOTH(fmod) BOTH(sqrt) BOTH(cbrt)
   BOTH(floor) BOTH(ceil) BOTH(trunc) BOTH(round) BOTH(rint) BOTH(nearbyint) BOTH(fma) BOTH(fmin) BOTH(fmax)
   BOTH(ldexp) BOTH(frexp)
}

/* Opens the driver and a device of it, so that it has read all its files. */
static bool load(const struct driver *wanted)
{
   uint32_t count = 1;
   driver = wanted;
   name_functions();
   PFN_vkCreateInstance create = (PFN_vkCreateInstance)driver->get(NULL, "vkCreateInstance");
   const VkApplicationInfo app = { .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1 };
   const VkInstanceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app };
   VkInstance instance;
   VkPhysicalDevice device;
   if (!create || create(&info, NULL, &instance))
      return false;
   PFN_vkEnumeratePhysicalDevices list = (PFN_vkEnumeratePhysicalDevices)driver->get(instance, "vkEnumeratePhysicalDevices");
   VkResult result = list(instance, &count, &device);
   return (result == VK_SUCCESS || result == VK_INCOMPLETE) && count == 1;
}

#define ANSWER_WITH(what) BPF_STMT(BPF_RET | BPF_K, what)
#define DENY (SECCOMP_RET_ERRNO | EPERM)
#define FIELD(name) BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, name))
#define ALLOW(call) BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, call, 0, 1), ANSWER_WITH(SECCOMP_RET_ALLOW)

static bool seal(void)
{
   static struct sock_filter rules[] = {
      FIELD(arch),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
      ANSWER_WITH(SECCOMP_RET_KILL_PROCESS),
      FIELD(nr),
      ALLOW(DOOR),
      ALLOW(SYS_futex), ALLOW(SYS_sched_yield), ALLOW(SYS_clock_gettime),
      ALLOW(SYS_clock_nanosleep), ALLOW(SYS_nanosleep), ALLOW(SYS_alarm),
      /* Memory. Drivers write machine code, so it may become executable. */
      ALLOW(SYS_mmap), ALLOW(SYS_munmap), ALLOW(SYS_mprotect), ALLOW(SYS_mremap),
      ALLOW(SYS_madvise), ALLOW(SYS_brk), ALLOW(SYS_memfd_create), ALLOW(SYS_ftruncate),
      /* Descriptors that are open already */
      ALLOW(SYS_read), ALLOW(SYS_readv), ALLOW(SYS_write), ALLOW(SYS_writev), ALLOW(SYS_close), ALLOW(SYS_fstat),
      ALLOW(SYS_lseek), ALLOW(SYS_fcntl), ALLOW(SYS_eventfd2), ALLOW(SYS_poll),
      /* Its own threads and signals */
      ALLOW(SYS_rt_sigaction), ALLOW(SYS_rt_sigprocmask), ALLOW(SYS_rt_sigreturn),
      ALLOW(SYS_sigaltstack), ALLOW(SYS_set_robust_list), ALLOW(SYS_rseq),
      ALLOW(SYS_gettid), ALLOW(SYS_getpid), ALLOW(SYS_sched_getaffinity),
      ALLOW(SYS_getrandom), ALLOW(SYS_exit), ALLOW(SYS_exit_group),
      /* The C library then uses clone, whose flags can be checked. */
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_clone3, 0, 1),
      ANSWER_WITH(SECCOMP_RET_ERRNO | ENOSYS),
      BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_clone, 0, 3),
      FIELD(args[0]),
      BPF_JUMP(BPF_JMP | BPF_JSET | BPF_K, CLONE_THREAD, 0, 1),
      ANSWER_WITH(SECCOMP_RET_ALLOW),
      ANSWER_WITH(DENY),
   };
   const struct sock_fprog program = { sizeof rules / sizeof *rules, rules };

   if (setgroups(0, NULL) || setresgid(NOBODY, NOBODY, NOBODY) || setresuid(NOBODY, NOBODY, NOBODY) ||
       prctl(PR_SET_DUMPABLE, 0, 0, 0, 0) || prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0) ||
       prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program, 0, 0))
      return false;
   /* Better no graphics than an open worker. */
   return open("/", O_RDONLY | O_CLOEXEC) < 0 && socket(AF_UNIX, SOCK_STREAM, 0) < 0 && fork() < 0 &&
          setresuid(0, 0, 0) < 0;
}

/* Serves one instance of a program. `taken` tells the service about it. */
static int worker(const struct driver *wanted, int taken)
{
   static const struct vkr_renderer_callbacks callbacks = { message, retired };
   if (door(NULL, 0, 0, JOIN)) {
      perror("graphics service: no worker");
      return 1;
   }
   prctl(PR_SET_NAME, "vulkan-spare", 0, 0, 0);
   if (!load(wanted) || !vkr_renderer_init(VKR_RENDERER_THREAD_SYNC | VKR_RENDERER_ASYNC_FENCE_CB, &callbacks))
      return 1;
   if (!seal()) {
      fprintf(stderr, "graphics service: cannot lock a worker in\n");
      return 1;
   }
   static struct order order;
   for (struct job *job = &order.job;;) {
      if (door(&order, sizeof order, 0, NEXT)) {
         if (errno == EINTR)
            continue;
         return 1;
      }
      if (job->op == OPEN) {
         const pid_t me = getpid();
         if (write(taken, &me, sizeof me) != sizeof me)
            return 1;
         close(taken);
      }
      /* A driver that hangs must not keep the worker for ever. */
      alarm(JOB_SECONDS);
      int fd = -1;
      const bool good = work(&order, &fd);
      alarm(0);
      if ((job->op == COMMANDS || job->op == FENCE) && !job->count) {
         /* The program has gone on and builds on this. The kernel tells it. */
         if (!good)
            return 1;
         continue;
      }
      /* Nobody waits any more after a timeout. That is no error. */
      syscall(DOOR, (long)job->id, (long)good, (long)fd, (long)ANSWER, 0L, 0L);
      if (fd >= 0)
         close(fd);
   }
}

union caps {
   struct virgl_renderer_capset_venus venus;
   uint32_t words[CAPS_BYTES / 4];
};

/* Asks the driver in a process of its own, so that the service stays small. */
static bool ask(const struct driver *wanted, union caps *caps)
{
   int ends[2];
   if (pipe2(ends, O_CLOEXEC))
      return false;
   const pid_t child = fork();
   if (child == 0) {
      const bool good = load(wanted) && vkr_get_capset(caps, 0) && write(ends[1], caps, sizeof *caps) == sizeof *caps;
      _exit(!good);
   }
   close(ends[1]);
   const bool good = child > 0 && read(ends[0], caps, sizeof *caps) == sizeof *caps;
   close(ends[0]);
   if (child > 0)
      waitpid(child, NULL, 0);
   return good;
}

static void ended(int signal)
{
   (void)signal; /* only interrupts the read below */
}

/* Uses the first driver that has a device. */
int main(void)
{
   union caps caps = { 0 };
   const struct driver *found = NULL;

   signal(SIGPIPE, SIG_IGN);
   setenv("MESA_SHADER_CACHE_DISABLE", "true", 1);
   for (size_t i = 0; i < sizeof drivers / sizeof *drivers && !found; i++)
      if (ask(&drivers[i], &caps))
         found = &drivers[i];
   if (!found) {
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

   int taken[2];
   if (pipe2(taken, O_CLOEXEC))
      return 1;
   sigaction(SIGCHLD, &(struct sigaction){ .sa_handler = ended }, NULL);
   pid_t spare[SPARE] = { 0 }, pid;
   for (;;) {
      for (int i = 0; i < SPARE; i++) {
         if (spare[i])
            continue;
         pid = fork();
         if (pid == 0) {
            signal(SIGCHLD, SIG_DFL);
            close(taken[0]);
            _exit(worker(found, taken[1]));
         }
         spare[i] = pid > 0 ? pid : 0;
      }
      bool failed = false;
      /* Wakes at the latest after a second, in case a signal came too early. */
      struct pollfd wait = { taken[0], POLLIN, 0 };
      if (poll(&wait, 1, 1000) == 1 && read(taken[0], &pid, sizeof pid) == sizeof pid)
         for (int i = 0; i < SPARE; i++)
            if (spare[i] == pid)
               spare[i] = 0;
      while ((pid = waitpid(-1, NULL, WNOHANG)) > 0)
         for (int i = 0; i < SPARE; i++)
            if (spare[i] == pid)
               spare[i] = 0, failed = true;
      if (failed)
         sleep(1); /* a worker that cannot start must not keep the processor busy */
   }
}
