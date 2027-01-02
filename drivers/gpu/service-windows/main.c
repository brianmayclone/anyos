/* SPDX-License-Identifier: MIT
 *
 * The graphics service with a Vulkan driver that is made for Windows, see
 * docs/graphics-api.md. It does the same as ../service/main.c: it keeps workers ready,
 * and each serves one instance of one program. So programs of every kind draw
 * with the card, whatever system they are made for.
 *
 *   graphics-service.exe DESCRIPTION             the service
 *   graphics-service.exe /caps SECTION DESCRIPTION     asks the driver
 *   graphics-service.exe /work EVENT DESCRIPTION     a worker
 *   graphics-service.exe /plain EVENT DESCRIPTION    a worker, and the card makes no device with ray tracing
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
#include "device_probe.h"

#include "virglrenderer.h"
#include "venus_hw.h"
#include "vkr_physical_device.h"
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
static VkInstance instance;
static VkPhysicalDevice card;
static bool no_rays; /* ray tracing is not offered to programs */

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

#define GET(name) PFN_##name name = (PFN_##name)(void *)driver(instance, #name)
/* Whether the driver makes a device with the ray tracing that it offers. NVIDIA's 621.47 said
 * -3 on a real card, and Direct3D 12 asks for all that is offered and then has no device. */
static bool rays(const char *when)
{
   static const char *const wanted[] = {
      "VK_KHR_acceleration_structure", "VK_KHR_ray_tracing_pipeline", "VK_KHR_ray_query", "VK_KHR_deferred_host_operations",
      "VK_KHR_buffer_device_address", "VK_EXT_descriptor_indexing", "VK_KHR_spirv_1_4", "VK_KHR_shader_float_controls",
   };
   enum { STRUCTURE, PIPELINE, QUERY, KINDS = sizeof wanted / sizeof *wanted };
   GET(vkEnumerateDeviceExtensionProperties);
   GET(vkCreateDevice);
   GET(vkDestroyDevice);
   uint32_t count = 0;
   VkExtensionProperties *all = NULL;
   if (vkEnumerateDeviceExtensionProperties(card, NULL, &count, NULL) || !(all = calloc(count + 1, sizeof *all)) ||
       vkEnumerateDeviceExtensionProperties(card, NULL, &count, all)) {
      free(all);
      return true; /* then nothing is offered either */
   }
   const char *names[KINDS];
   bool has[KINDS] = { 0 };
   uint32_t used = 0;
   for (uint32_t k = 0; k < KINDS; k++) {
      for (uint32_t i = 0; i < count && !has[k]; i++)
         has[k] = !strcmp(all[i].extensionName, wanted[k]);
      if (has[k])
         names[used++] = wanted[k];
   }
   free(all);
   if (!has[STRUCTURE])
      return true;
   VkPhysicalDeviceBufferDeviceAddressFeatures address = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BUFFER_DEVICE_ADDRESS_FEATURES, .bufferDeviceAddress = VK_TRUE,
   };
   VkPhysicalDeviceAccelerationStructureFeaturesKHR structure = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_ACCELERATION_STRUCTURE_FEATURES_KHR, .pNext = &address, .accelerationStructure = VK_TRUE,
   };
   VkPhysicalDeviceRayTracingPipelineFeaturesKHR pipeline = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_TRACING_PIPELINE_FEATURES_KHR, .pNext = &structure, .rayTracingPipeline = VK_TRUE,
   };
   const void *chain = has[PIPELINE] ? (void *)&pipeline : (void *)&structure;
   VkPhysicalDeviceRayQueryFeaturesKHR query = {
      .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RAY_QUERY_FEATURES_KHR, .pNext = (void *)chain, .rayQuery = VK_TRUE,
   };
   if (has[QUERY])
      chain = &query;
   const float priority = 1;
   GET(vkGetPhysicalDeviceQueueFamilyProperties);
   const VkDeviceQueueCreateInfo queue = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO,
      .queueFamilyIndex = drawing_family(vkGetPhysicalDeviceQueueFamilyProperties, card), .queueCount = 1, .pQueuePriorities = &priority,
   };
   const VkDeviceCreateInfo info = {
      .sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO, .pNext = chain, .queueCreateInfoCount = 1, .pQueueCreateInfos = &queue,
      .enabledExtensionCount = used, .ppEnabledExtensionNames = names,
   };
   VkDevice device = VK_NULL_HANDLE;
   const VkResult result = vkCreateDevice(card, &info, NULL, &device);
   if (!result)
      vkDestroyDevice(device, NULL);
   fprintf(stderr, "graphics service: a device with ray tracing %s: %d%s\n", when, result, result ? ", programs do without" : "");
   fflush(stderr);
   return !result;
}

/* Asked when a program looks at the card. By then the worker is locked in, and the answer may be another one. */
static bool rays_for_programs(void)
{
   static bool asked;
   if (!no_rays && !asked)
      no_rays = !rays("in the locked worker");
   asked = true;
   return !no_rays;
}

static bool open_icd(const char *path, bool early)
{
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

   return true;
}

#ifdef ANYOS_VIDEO_DIAGNOSTIC
/* Isolated test process. No registration, worker jobs or client input. */
extern int anyos_video_nv12_model(void *pixels, size_t size);

/* Like /caps, use an inherited section. No client bitstream or driver. */
static int video_nv12_model(const char *arg)
{
   size_t n = strspn(arg, "0123456789");
   if (!n || n > 19 || arg[n])
      return 1;
   uintptr_t section = strtoull(arg, NULL, 10);
   if (!section)
      return 1;
   const size_t size = 128 * 96 * 3 / 2;
   void *pixels = MapViewOfFile((HANDLE)section, FILE_MAP_WRITE, 0, 0, size);
   if (!pixels)
      return 1;
   int result = anyos_video_nv12_model(pixels, size);
   return UnmapViewOfFile(pixels) ? result : 1;
}

extern unsigned anyos_video_select(const char *name, size_t len);
extern int anyos_video_clip(PFN_vkGetInstanceProcAddr get, unsigned selector, unsigned vendor, unsigned device);

extern int anyos_d3d11_idr(unsigned selector, unsigned vendor, unsigned device, unsigned seek);

static int video_d3d11(const char *args)
{
   const char *space = strchr(args, ' ');
   const char *id = space ? space + 1 : "";
   const char *hex = "0123456789abcdefABCDEF";
   if (!space || strlen(id) != 9 || strspn(id, hex) != 4 ||
       id[4] != ':' || strspn(id + 5, hex) != 4) {
      puts("D3D11 invalid arguments");
      return 1;
   }
   size_t length = (size_t)(space - args);
   unsigned seek = 0;
   if (length > 5 && !strncmp(space - 5, "-seek", 5)) {
      seek = 1;
      length -= 5;
   } else if (length > 7 && !strncmp(space - 7, "-replay", 7)) {
      seek = 2;
      length -= 7;
   }
   unsigned selector = anyos_video_select(args, length);
   return anyos_d3d11_idr(selector, strtoul(id, NULL, 16), strtoul(id + 5, NULL, 16), seek);
}

static bool absolute_file(const char *path, const char *suffix)
{
   const size_t n = strlen(path), ext = strlen(suffix);
   return n > ext + 3 && n < 2 * MAX_PATH &&
          ((path[0] >= 'A' && path[0] <= 'Z') || (path[0] >= 'a' && path[0] <= 'z')) &&
          path[1] == ':' && (path[2] == '\\' || path[2] == '/') &&
          !strchr(path + 3, ':') && !strchr(path, '"') && !_stricmp(path + n - ext, suffix);
}

static int video(const char *args)
{
   const char *space = strchr(args, ' ');
   if (!space)
      return 1;
   const unsigned selector = anyos_video_select(args, (size_t)(space - args));
   if (!selector) {
      puts("VIDEO invalid profile");
      return 1;
   }
   const char *id = space + 1;
   const char *hex = "0123456789abcdefABCDEF";
   if (strspn(id, hex) != 4 || id[4] != ':' || strspn(id + 5, hex) != 4 || id[9] != ' ')
      return 1;
   const char *description = id + 10;
   char path[2 * MAX_PATH];
   if (!absolute_file(description, ".json") || !library(description, path, sizeof path) ||
       !absolute_file(path, ".dll")) {
      puts("VIDEO invalid ICD manifest or library path");
      return 1;
   }
   if (!open_icd(path, false))
      return 1;
   return anyos_video_clip(driver, selector, strtoul(id, NULL, 16), strtoul(id + 5, NULL, 16));
}
#endif

/* The driver has no card any more, not even for a new process. Such a worker ends with
 * NO_CARD. While a driver is replaced, its card is away for about ten seconds. */
static bool no_card;
enum { NO_CARD = 2, NO_CARD_MS = 30000 };

/* Opens the driver and a device of it, so that it has read all its files. */
static bool load(const char *description, bool early, bool *cpu)
{
   char path[2 * MAX_PATH];
   if (!library(description, path, sizeof path)) {
      say("no driver in the description");
      return false;
   }
   if (!open_icd(path, early))
      return false;

   GET(vkCreateInstance);
   const VkApplicationInfo app = { .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO, .apiVersion = VK_API_VERSION_1_1 };
   const VkInstanceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO, .pApplicationInfo = &app };
   VkResult result = vkCreateInstance ? vkCreateInstance(&info, NULL, &instance) : VK_ERROR_INITIALIZATION_FAILED;
   if (result) {
      fprintf(stderr, "graphics service: the driver makes no instance, %d\n", result);
      no_card = result == VK_ERROR_DEVICE_LOST;
      return false;
   }
   /* A worker makes a second device. Its card can be lost while the first one ends, and then
    * it must not wait for a program. The service starts another worker. */
   if (!probe_device(driver, instance, cpu) || (early && !probe_device(driver, instance, NULL)))
      return false;
   /* The instance stays for `rays`, which also asks later. It ends with the process. */
   GET(vkEnumeratePhysicalDevices);
   uint32_t count = 1;
   result = vkEnumeratePhysicalDevices(instance, &count, &card);
   return (!result || result == VK_INCOMPLETE) && count;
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

static int worker(HANDLE taken, const char *description, bool plain)
{
   static const struct vkr_renderer_callbacks callbacks = { message, retired };
   if (!door(JOIN, 0, 0, 0)) {
      say("no worker");
      return 1;
   }
   vkr_ray_tracing_works = rays_for_programs;
   no_rays = plain;
   if (!load(description, true, NULL))
      return no_card ? NO_CARD : 1;
   if (!no_rays) /* the driver reads its files for it while it still can */
      no_rays = !rays("in the worker");
   if (!vkr_renderer_init(VKR_RENDERER_THREAD_SYNC | VKR_RENDERER_ASYNC_FENCE_CB, &callbacks) ||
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
static bool ask(const char *description, union caps *caps, bool *plain)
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
   if (view) {
      memcpy(caps, view, sizeof *caps);
      *plain = ((const union caps *)view)[1].words[0]; /* behind the capabilities */
   }
   return view != NULL;
}

static int capabilities(HANDLE section, const char *description)
{
   union caps *caps = MapViewOfFile(section, FILE_MAP_WRITE, 0, 0, 0);
   bool cpu = false;
   if (!caps || !load(description, false, &cpu) || !vkr_get_capset(caps, 0))
      return 1;
   /* The kernel filters card-only queries. Word 40 is for ring wakeups. */
   caps->words[41] = cpu;
   caps[1].words[0] = !rays("before the first worker");
   return 0;
}

static int service(const char *description)
{
   union caps caps = { 0 };
   bool plain = false;
   if (!ask(description, &caps, &plain))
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
   ULONGLONG gone = 0, last = 0; /* since when no new worker finds the card, and the latest */
   for (int i = 0; i < SPARE; i++)
      if (!(wait[SPARE + i] = CreateEventA(NULL, FALSE, FALSE, NULL)))
         return 1;
   for (;;) {
      bool all = true;
      for (int i = 0; i < SPARE; i++) {
         if (wait[i])
            continue;
         char arguments[64];
         snprintf(arguments, sizeof arguments, "/%s %llu", plain ? "plain" : "work", (unsigned long long)(uintptr_t)wait[SPARE + i]);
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
      if (which < SPARE) {
         /* A card that did not come back after a reset draws for nobody. The kernel
          * then asks the driver once more and lets another card or the processor draw. */
         DWORD status = 0;
         GetExitCodeProcess(wait[which], &status);
         const ULONGLONG now = GetTickCount64();
         if (status != NO_CARD) {
            gone = 0;
         } else if (!gone || now - last >= NO_CARD_MS) { /* workers that wait do not tell that all is well */
            gone = now;
         } else if (now - gone >= NO_CARD_MS) {
            say("the card is gone");
            return 1;
         }
         last = now;
         Sleep(1000); /* a worker that cannot start must not keep the processor busy */
      } else {
         gone = 0;
      }
      /* One that has work ends by itself or by the kernel. */
      CloseHandle(wait[which % SPARE]);
      wait[which % SPARE] = NULL;
   }
}

int main(void)
{
   /* The description comes last and may have spaces. */
   const char *line = GetCommandLineA();
   line = *line == '"' ? strchr(line + 1, '"') : strchr(line, ' ');
   if (!line)
      return 1;
   line += strspn(line, "\" ");
   char *end;
#ifdef ANYOS_VIDEO_DIAGNOSTIC
   if (!strncmp(line, "/video-d3d11 ", 13))
      return video_d3d11(line + 13);
   if (!strncmp(line, "/video-nv12-model ", 18))
      return video_nv12_model(line + 18);
   if (!strcmp(line, "/video-check"))
      return anyos_video_clip(NULL, 0, 0, 0);
   if (!strncmp(line, "/video ", 7))
      return video(line + 7);
#endif
   /* DXGI then lists the cards of running drivers, for the Vulkan driver of Intel. */
   SetEnvironmentVariableA("WXE_DRIVER_CARDS", "1");
   door = (Door)(void *)GetProcAddress(GetModuleHandleA("kernel32.dll"), "WxeGraphicsWorker");
   if (!door)
      return 1;
   if (!strncmp(line, "/caps ", 6)) {
      const uint64_t section = strtoull(line + 6, &end, 10);
      return capabilities((HANDLE)(uintptr_t)section, end + strspn(end, " "));
   }
   const bool plain = !strncmp(line, "/plain ", 7);
   if (plain || !strncmp(line, "/work ", 6)) {
      const uint64_t taken = strtoull(line + (plain ? 7 : 6), &end, 10);
      return worker((HANDLE)(uintptr_t)taken, end + strspn(end, " "), plain);
   }
   return *line ? service(line) : 1;
}
