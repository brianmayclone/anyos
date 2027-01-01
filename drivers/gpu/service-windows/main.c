/* SPDX-License-Identifier: MIT
 *
 * The graphics service with a Vulkan driver that is made for Windows, see
 * docs/graphics-api.md. It does the same as ../service/main.c: it keeps workers ready,
 * and each serves one instance of one program. So programs of every kind draw
 * with the card, whatever system they are made for.
 *
 *   graphics-service.exe DESCRIPTION             the service
 *   graphics-service.exe /caps SECTION DESCRIPTION     asks the driver
 *   graphics-service.exe /work NUMBER EVENT DESCRIPTION  a worker
 *
 * DESCRIPTION is the JSON file that a card maker installs for the Vulkan
 * loader. The kernel takes all rights from a worker before its first job. */
#include "anyos_posix.h"
#include "worker.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <windows.h>

#include "venus-protocol/vulkan.h"

#include "virglrenderer.h"
#include "venus_hw.h"
#include "vkr_renderer.h"

enum { VENUS = 4, CAPS_BYTES = 256, SPARE = 2, JOB_MS = 10000 };
/* The same as in kernel/src/drivers/gpu/service.rs */
enum { OPEN = 1, MEMORY = 3, CONTROL = 4, FREE = 5, COMMANDS = 6, FENCE = 7 };
enum { LONGEST = 64 << 10 };
struct job {
   uint32_t id, op, instance, resource;
   uint64_t bytes, memory;
   uint32_t count, words[35];
};
struct order {
   struct job job;
   uint64_t commands[LONGEST / 8];
};
_Static_assert(sizeof(struct job) == 176 && offsetof(struct order, commands) == 176, "layout shared with the kernel");
union caps {
   struct virgl_renderer_capset_venus venus;
   uint32_t words[CAPS_BYTES / 4];
};

Door door;
static PFN_vkGetInstanceProcAddr driver;

static void say(const char *what)
{
   fprintf(stderr, "graphics service: %s (%lu)\n", what, GetLastError());
   fflush(stderr);
}

static void retired(uint32_t context, uint32_t ring, uint64_t fence)
{
   (void)context; /* a worker has only one */
   door(REACHED, ring, fence, 0);
}

static void message(enum virgl_log_level_flags level, const char *text, void *data)
{
   (void)data;
   if (level >= VIRGL_LOG_LEVEL_WARNING)
      fprintf(stderr, "graphics service: %s", text), fflush(stderr);
}

VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance, const char *name)
{
   return driver(instance, name);
}

/* The value of "library_path", which names the driver. */
static bool library(const char *description, char *path, size_t room)
{
   char text[4096];
   FILE *file = fopen(description, "rb");
   if (!file)
      return false;
   text[fread(text, 1, sizeof text - 1, file)] = 0;
   fclose(file);
   const char *at = strstr(text, "\"library_path\"");
   at = at ? strchr(at + 14, ':') : NULL;
   at = at ? strchr(at, '"') : NULL;
   if (!at)
      return false;
   char name[MAX_PATH];
   size_t n = 0;
   for (at++; *at && *at != '"' && n < sizeof name - 1; at++) {
      if (*at == '\\' && at[1])
         at++;
      name[n++] = *at == '/' ? '\\' : *at;
   }
   name[n] = 0;
   if (*at != '"' || !n)
      return false;
   /* Beside the description, unless it is a whole path or only a name. */
   const char *end = strrchr(description, '\\'), *other = strrchr(description, '/');
   end = !end || (other && other > end) ? other : end;
   const bool whole = name[1] == ':' || name[0] == '\\', alone = !strchr(name, '\\');
   const int written = whole || alone || !end
      ? snprintf(path, room, "%s", name)
      : snprintf(path, room, "%.*s%s", (int)(end - description + 1), description, name);
   return written > 0 && (size_t)written < room;
}

/* Libraries that a driver loads only for some devices. Without the first one NVIDIA's makes
 * no device for Direct3D 12, without the second one it offers no ray tracing. By then the
 * worker is locked in and can load nothing. later.dll is for the tests. */
static void load_early(const char *driver)
{
   static const char *const names[] = { "nvcuda64.dll", "nvrtum64.dll", "later.dll" };
   const char *end = strrchr(driver, '\\');
   char path[2 * MAX_PATH];
   for (size_t i = 0; end && i < sizeof names / sizeof *names; i++) {
      const int written = snprintf(path, sizeof path, "%.*s%s", (int)(end - driver + 1), driver, names[i]);
      if (written > 0 && (size_t)written < sizeof path && GetFileAttributesA(path) != INVALID_FILE_ATTRIBUTES &&
          !LoadLibraryExA(path, NULL, LOAD_WITH_ALTERED_SEARCH_PATH))
         fprintf(stderr, "graphics service: cannot load %s, %lu\n", names[i], GetLastError());
   }
}

/* Opens the driver and a device of it, so that it has read all its files. */
static bool load(const char *description, bool early)
{
   char path[2 * MAX_PATH];
   if (!library(description, path, sizeof path)) {
      say("no driver in the description");
      return false;
   }
   HMODULE module = LoadLibraryExA(path, NULL, strchr(path, '\\') ? LOAD_WITH_ALTERED_SEARCH_PATH : 0);
   if (!module) {
      say("cannot load the driver");
      return false;
   }
   if (early)
      load_early(path);
   typedef VkResult(VKAPI_CALL * Negotiate)(uint32_t *);
   Negotiate negotiate = (Negotiate)(void *)GetProcAddress(module, "vk_icdNegotiateLoaderICDInterfaceVersion");
   uint32_t version = 5;
   if (negotiate && negotiate(&version))
      return false;
   driver = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vk_icdGetInstanceProcAddr");
   if (!driver)
      driver = (PFN_vkGetInstanceProcAddr)(void *)GetProcAddress(module, "vkGetInstanceProcAddr");
   if (!driver) {
      say("not a Vulkan driver");
      return false;
   }

#define GET(name) PFN_##name name = (PFN_##name)(void *)driver(instance, #name)
   VkInstance instance = NULL;
   GET(vkCreateInstance);
   const VkApplicationInfo app = { .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1 };
   const VkInstanceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app };
   VkResult result = vkCreateInstance ? vkCreateInstance(&info, NULL, &instance) : VK_ERROR_INITIALIZATION_FAILED;
   if (result) {
      fprintf(stderr, "graphics service: the driver makes no instance, %d\n", result);
      return false;
   }
   GET(vkEnumeratePhysicalDevices);
   GET(vkGetPhysicalDeviceProperties);
   GET(vkCreateDevice);
   GET(vkDestroyDevice);
   uint32_t count = 1;
   VkPhysicalDevice card;
   result = vkEnumeratePhysicalDevices(instance, &count, &card);
   if ((result && result != VK_INCOMPLETE) || !count) {
      fprintf(stderr, "graphics service: the driver has no card, %d\n", result);
      return false;
   }
   VkPhysicalDeviceProperties about;
   vkGetPhysicalDeviceProperties(card, &about);
   const float priority = 1;
   const VkDeviceQueueCreateInfo queue = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO, .queueCount = 1, .pQueuePriorities = &priority,
   };
   const VkDeviceCreateInfo wanted = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .queueCreateInfoCount = 1, .pQueueCreateInfos = &queue,
   };
   VkDevice device;
   result = vkCreateDevice(card, &wanted, NULL, &device);
   if (result) {
      fprintf(stderr, "graphics service: %s makes no device, %d\n", about.deviceName, result);
      return false;
   }
   vkDestroyDevice(device, NULL);
   fprintf(stderr, "graphics service: %s is ready\n", about.deviceName);
   return true;
}

/* Returns success and, for memory, the descriptor of its pages. */
static bool work(struct order *order, int *fd)
{
   struct job *job = &order->job;
   switch (job->op) {
   case OPEN:
#ifdef ANYOS_TRACE_SUBMITS
      fprintf(stderr, "graphics open: worker=%lu\n", (unsigned long)GetCurrentProcessId());
      fflush(stderr);
#endif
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

/* When the current job has to be done, 0 without one. */
static volatile LONG64 due;
static DWORD WINAPI watch(void *unused)
{
   (void)unused;
   for (;;) {
      Sleep(500);
      const LONG64 end = InterlockedCompareExchange64(&due, 0, 0);
      /* A driver that hangs must not keep the worker for ever. */
      if (end && (LONG64)GetTickCount64() > end)
         TerminateProcess(GetCurrentProcess(), 1);
   }
}

static int worker(HANDLE taken, const char *description)
{
   static const struct vkr_renderer_callbacks callbacks = { message, retired };
   if (!door(JOIN, 0, 0, 0)) {
      say("no worker");
      return 1;
   }
   if (!load(description, true) || !vkr_renderer_init(VKR_RENDERER_THREAD_SYNC | VKR_RENDERER_ASYNC_FENCE_CB, &callbacks) ||
       !CreateThread(NULL, 0, watch, NULL, 0, NULL))
      return 1;
   static struct order order;
   for (struct job *job = &order.job;;) {
      if (!door(NEXT, (uint64_t)&order, sizeof order, 0)) {
         /* Nothing for a while, or the service has ended. */
         if (!door(WAKE, (uint64_t)&order, 0, 0))
            return 1;
         continue;
      }
      if (job->op == OPEN)
         SetEvent(taken);
      InterlockedExchange64(&due, GetTickCount64() + JOB_MS);
      int fd = -1;
      const bool good = work(&order, &fd);
      InterlockedExchange64(&due, 0);
      if ((job->op == COMMANDS || job->op == FENCE) && !job->count) {
         /* The program has gone on and builds on this. The kernel tells it. */
         if (!good)
            return 1;
         continue;
      }
      /* Nobody waits any more after a timeout. That is no error. */
      door(ANSWER, job->id, good, fd < 0 ? 0 : shared_address(fd));
      if (fd >= 0)
         anyos_close(fd);
   }
}

/* Starts this program once more. */
static HANDLE again(const char *arguments, const char *description)
{
   char self[MAX_PATH], line[1024];
   if (!GetModuleFileNameA(NULL, self, sizeof self) ||
       snprintf(line, sizeof line, "\"%s\" %s %s", self, arguments, description) >= (int)sizeof line)
      return NULL;
   STARTUPINFOA start = { .cb = sizeof start };
   PROCESS_INFORMATION child;
   if (!CreateProcessA(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child)) {
      say("cannot start a process");
      return NULL;
   }
   CloseHandle(child.hThread);
   return child.hProcess;
}

/* Asks the driver in a process of its own, so that the service stays small. */
static bool ask(const char *description, union caps *caps)
{
   SECURITY_ATTRIBUTES inherit = { sizeof inherit, NULL, TRUE };
   HANDLE section = CreateFileMappingA(INVALID_HANDLE_VALUE, &inherit, PAGE_READWRITE, 0, 4096, NULL);
   char arguments[64];
   snprintf(arguments, sizeof arguments, "/caps %llu", (unsigned long long)(uintptr_t)section);
   HANDLE child = section ? again(arguments, description) : NULL;
   DWORD status = 1;
   if (child) {
      if (WaitForSingleObject(child, 60000))
         TerminateProcess(child, 1);
      GetExitCodeProcess(child, &status);
      CloseHandle(child);
   }
   const void *view = status == 0 ? MapViewOfFile(section, FILE_MAP_READ, 0, 0, 0) : NULL;
   if (view)
      memcpy(caps, view, sizeof *caps);
   return view != NULL;
}

static int capabilities(HANDLE section, const char *description)
{
   union caps *caps = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
   return !(caps && load(description, false) && vkr_get_capset(caps, 0));
}

static int service(const char *description)
{
   union caps caps = { 0 };
   if (!ask(description, &caps))
      return 1;
   /* After the standard ones: rings wake whoever sleeps, see the patch. */
   _Static_assert(sizeof caps.venus == 160, "words[40] is free");
   caps.words[40] = 1;
   if (!door(REGISTER, (uint64_t)&caps, sizeof caps, 0)) {
      say("not accepted by the kernel");
      return 1;
   }
   /* For each spare worker its process and the event that it has work. */
   HANDLE wait[2 * SPARE] = { 0 };
   for (int i = 0; i < SPARE; i++)
      if (!(wait[SPARE + i] = CreateEventA(NULL, FALSE, FALSE, NULL)))
         return 1;
   for (;;) {
      bool all = true;
      for (int i = 0; i < SPARE; i++) {
         if (wait[i])
            continue;
         char arguments[64];
         snprintf(arguments, sizeof arguments, "/work %llu", (unsigned long long)(uintptr_t)wait[SPARE + i]);
         /* A worker only gets its own event, or it could make the service start others all the time. */
         SetHandleInformation(wait[SPARE + i], HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
         wait[i] = again(arguments, description);
         SetHandleInformation(wait[SPARE + i], HANDLE_FLAG_INHERIT, 0);
         all = all && wait[i];
      }
      if (!all) {
         Sleep(1000);
         continue;
      }
      const DWORD which = WaitForMultipleObjects(2 * SPARE, wait, FALSE, INFINITE) - WAIT_OBJECT_0;
      if (which >= 2 * SPARE)
         return 1;
      if (which < SPARE)
         Sleep(1000); /* a worker that cannot start must not keep the processor busy */
      /* One that has work ends by itself or by the kernel. */
      CloseHandle(wait[which % SPARE]);
      wait[which % SPARE] = NULL;
   }
}

int main(void)
{
   door = (Door)(void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "WxeGraphicsWorker");
   if (!door)
      return 1;
   /* The description comes last and may have spaces. */
   const char *line = GetCommandLineA();
   line = *line == '"' ? strchr(line + 1, '"') : strchr(line, ' ');
   if (!line)
      return 1;
   line += strspn(line, "\" ");
   char *end;
   if (!strncmp(line, "/caps ", 6)) {
      const uint64_t section = strtoull(line + 6, &end, 10);
      return capabilities((HANDLE)(uintptr_t)section, end + strspn(end, " "));
   }
   if (!strncmp(line, "/work ", 6)) {
      const uint64_t taken = strtoull(line + 6, &end, 10);
      return worker((HANDLE)(uintptr_t)taken, end + strspn(end, " "));
   }
   return *line ? service(line) : 1;
}
