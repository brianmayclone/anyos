/* SPDX-License-Identifier: MIT
 *
 * anyOS: the shader cache of Mesa for Windows programs, see disk_cache.h.
 * Mesa itself has none for Windows.
 *
 * Every entry is a file below %LOCALAPPDATA%\Mesa\Shaders\ACCOUNT, named after
 * its key. Entries hold code that runs in the program, and that folder can be
 * shared by all accounts. CryptProtectData therefore seals each entry for the
 * account that wrote it, together with its key. An entry of someone else, a
 * changed one and one under a wrong name count as missing.
 *
 * A thread writes the files, so a program never waits for the disk to store
 * something. It starts with the first entry.
 */
#include "util/detect_os.h"

#if defined(ENABLE_SHADER_CACHE) && DETECT_OS_WINDOWS

#include <windows.h>
#include <wincrypt.h>
#include <stdlib.h>
#include <string.h>
#include "util/disk_cache.h"
#include "util/mesa-sha1.h"
#include "util/u_debug.h"

enum {
   PATH_UNITS = 400,
   ENTRY_LIMIT = 16 << 20,      /* larger entries are not stored */
   QUEUE_LIMIT = 64 << 20,      /* bytes that may wait for the disk */
   TOTAL_LIMIT = 256 << 20,     /* bytes in the folder, oldest go first */
   FOLDERS = 16,
};

typedef BOOL(WINAPI *Protect)(DATA_BLOB *, LPCWSTR, DATA_BLOB *, void *, void *, DWORD, DATA_BLOB *);
typedef BOOL(WINAPI *Unprotect)(DATA_BLOB *, LPWSTR *, DATA_BLOB *, void *, void *, DWORD, DATA_BLOB *);

struct job {
   struct job *next;
   size_t size;
   cache_key key;
   unsigned char data[];
};

/* The thread keeps the state alive that it works with. */
struct store {
   LONG users;
   Protect protect;
   Unprotect unprotect;
   CRITICAL_SECTION lock;
   HANDLE work, idle;           /* events: something to do or closed, nothing left */
   struct job *first, **last;
   size_t waiting;
   bool running, closed;
   WCHAR folder[PATH_UNITS];
};

struct disk_cache {
   struct store *store;
   unsigned char driver[20];
};

static void
release(struct store *s)
{
   if (InterlockedDecrement(&s->users))
      return;
   DeleteCriticalSection(&s->lock);
   CloseHandle(s->work);
   CloseHandle(s->idle);
   free(s);
}

/* The name of an entry, "FOLDER\a\bcdef...". */
static void
name_entry(const struct store *s, const cache_key key, WCHAR *out)
{
   static const WCHAR digits[] = L"0123456789abcdef";
   size_t n = wcslen(s->folder);
   memcpy(out, s->folder, n * sizeof(WCHAR));
   for (int i = 0; i < 2 * CACHE_KEY_SIZE; i++) {
      if (i < 2)
         out[n++] = '\\';
      out[n++] = digits[key[i / 2] >> (i & 1 ? 0 : 4) & 15];
   }
   out[n] = 0;
}

static bool
make_folders(WCHAR *path)
{
   for (WCHAR *p = path + 3;; p++) {
      WCHAR c = *p;
      if (c && c != '\\')
         continue;
      *p = 0;
      BOOL made = CreateDirectoryW(path, NULL) || GetLastError() == ERROR_ALREADY_EXISTS;
      *p = c;
      if (!c)
         return made;
   }
}

static void
write_entry(struct store *s, struct job *job)
{
   DATA_BLOB data = {(DWORD)job->size, job->data}, name = {CACHE_KEY_SIZE, job->key}, sealed;
   if (!s->protect(&data, NULL, &name, NULL, NULL, CRYPTPROTECT_UI_FORBIDDEN, &sealed))
      return;

   /* Readers only ever see complete files. */
   WCHAR path[PATH_UNITS + 48], part[PATH_UNITS + 80];
   name_entry(s, job->key, path);
   wsprintfW(part, L"%s.%x-%x.tmp", path, GetCurrentProcessId(), GetCurrentThreadId());
   HANDLE file = CreateFileW(part, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
   if (file == INVALID_HANDLE_VALUE && GetLastError() == ERROR_PATH_NOT_FOUND) {
      WCHAR *slash = wcsrchr(part, '\\');
      *slash = 0;
      make_folders(part);
      *slash = '\\';
      file = CreateFileW(part, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
   }
   if (file != INVALID_HANDLE_VALUE) {
      DWORD written = 0;
      BOOL ok = WriteFile(file, sealed.pbData, sealed.cbData, &written, NULL) && written == sealed.cbData;
      CloseHandle(file);
      if (!ok || !MoveFileExW(part, path, MOVEFILE_REPLACE_EXISTING))
         DeleteFileW(part);
   }
   LocalFree(sealed.pbData);
}

struct found {
   ULONGLONG time, size;
   WCHAR name[80];              /* below the folder */
};

static int
by_time(const void *a, const void *b)
{
   ULONGLONG x = ((const struct found *)a)->time, y = ((const struct found *)b)->time;
   return x < y ? -1 : x > y;
}

/* Delete the oldest entries when the folder has grown too large. */
static void
clean(struct store *s)
{
   struct found *all = NULL;
   size_t count = 0, room = 0;
   ULONGLONG total = 0;
   WCHAR path[PATH_UNITS + 96];
   for (int i = 0; i < FOLDERS; i++) {
      WIN32_FIND_DATAW d;
      wsprintfW(path, L"%s\\%x\\*", s->folder, i);
      HANDLE find = FindFirstFileW(path, &d);
      if (find == INVALID_HANDLE_VALUE)
         continue;
      do {
         if (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY || wcslen(d.cFileName) > 72)
            continue;
         if (count == room) {
            size_t more = room ? room * 2 : 512;
            struct found *grown = realloc(all, more * sizeof(*all));
            if (!grown)
               break;
            all = grown, room = more;
         }
         struct found *f = &all[count++];
         f->time = (ULONGLONG)d.ftLastWriteTime.dwHighDateTime << 32 | d.ftLastWriteTime.dwLowDateTime;
         f->size = (ULONGLONG)d.nFileSizeHigh << 32 | d.nFileSizeLow;
         total += f->size;
         wsprintfW(f->name, L"%x\\%s", i, d.cFileName);
      } while (FindNextFileW(find, &d));
      FindClose(find);
   }
   if (total > TOTAL_LIMIT) {
      qsort(all, count, sizeof(*all), by_time);
      for (size_t i = 0; i < count && total > TOTAL_LIMIT / 4 * 3; i++) {
         wsprintfW(path, L"%s\\%s", s->folder, all[i].name);
         if (DeleteFileW(path))
            total -= all[i].size;
      }
   }
   free(all);
}

static DWORD WINAPI
writer(void *arg)
{
   struct store *s = arg;
   bool cleaned = false;
   for (;;) {
      EnterCriticalSection(&s->lock);
      struct job *job = s->first;
      if (job) {
         s->first = job->next;
         if (!s->first)
            s->last = &s->first;
         s->waiting -= job->size;
      } else {
         ResetEvent(s->work);
         SetEvent(s->idle);
      }
      bool closed = s->closed;
      LeaveCriticalSection(&s->lock);
      if (job) {
         write_entry(s, job);
         free(job);
      } else if (closed) {
         break;
      } else if (!cleaned) {
         cleaned = true;
         clean(s);
      } else {
         WaitForSingleObject(s->work, INFINITE);
      }
   }
   release(s);
   /* The thread holds this library, which may be unloaded by now. */
   HMODULE self;
   GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                      (LPCWSTR)writer, &self);
   FreeLibraryAndExitThread(self, 0);
}

static bool
start_writer(struct store *s)
{
   HMODULE self;
   if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, (LPCWSTR)writer, &self))
      return false;
   InterlockedIncrement(&s->users);
   HANDLE thread = CreateThread(NULL, 0, writer, s, 0, NULL);
   if (!thread) {
      InterlockedDecrement(&s->users);
      FreeLibrary(self);
      return false;
   }
   SetThreadPriority(thread, THREAD_PRIORITY_BELOW_NORMAL);
   CloseHandle(thread);
   return true;
}

struct disk_cache *
disk_cache_create(const char *gpu_name, const char *driver_id, uint64_t driver_flags)
{
   if (debug_get_bool_option("MESA_SHADER_CACHE_DISABLE", false))
      return NULL;
   HMODULE crypt = LoadLibraryW(L"crypt32.dll");
   if (!crypt)
      return NULL;
   struct disk_cache *cache = calloc(1, sizeof(*cache));
   struct store *s = calloc(1, sizeof(*s));
   if (!cache || !s)
      goto fail;
   s->protect = (Protect)(void *)GetProcAddress(crypt, "CryptProtectData");
   s->unprotect = (Unprotect)(void *)GetProcAddress(crypt, "CryptUnprotectData");

   WCHAR account[128];
   DWORD n = GetEnvironmentVariableW(L"USERNAME", account, ARRAY_SIZE(account));
   if (!n || n >= ARRAY_SIZE(account) || wcspbrk(account, L"\\/:*?\"<>|") || account[0] == '.')
      wcscpy(account, L"User");
   n = GetEnvironmentVariableW(L"LOCALAPPDATA", s->folder, 200);
   if (!s->protect || !s->unprotect || n < 4 || n >= 200 || s->folder[1] != ':')
      goto fail;
   wcscat(s->folder, L"\\Mesa\\Shaders\\");
   wcscat(s->folder, account);

   struct mesa_sha1 ctx;
   const uint32_t version = 1;
   _mesa_sha1_init(&ctx);
   _mesa_sha1_update(&ctx, &version, sizeof(version));
   _mesa_sha1_update(&ctx, gpu_name, strlen(gpu_name) + 1);
   _mesa_sha1_update(&ctx, driver_id, strlen(driver_id) + 1);
   _mesa_sha1_update(&ctx, &driver_flags, sizeof(driver_flags));
   _mesa_sha1_final(&ctx, cache->driver);

   s->work = CreateEventW(NULL, TRUE, FALSE, NULL);
   s->idle = CreateEventW(NULL, TRUE, TRUE, NULL);
   if (!s->work || !s->idle) {
      if (s->work)
         CloseHandle(s->work);
      if (s->idle)
         CloseHandle(s->idle);
      goto fail;
   }
   InitializeCriticalSection(&s->lock);
   s->last = &s->first;
   s->users = 1;
   cache->store = s;
   return cache;

 fail:
   free(cache);
   free(s);
   FreeLibrary(crypt);
   return NULL;
}

struct disk_cache *
disk_cache_create_custom(const char *gpu_name, const char *driver_id, uint64_t driver_flags,
                         const char *cache_dir_name, uint32_t max_size)
{
   return disk_cache_create(gpu_name, driver_id, driver_flags);
}

void
disk_cache_destroy(struct disk_cache *cache)
{
   if (!cache)
      return;
   struct store *s = cache->store;
   EnterCriticalSection(&s->lock);
   s->closed = true;
   SetEvent(s->work);
   LeaveCriticalSection(&s->lock);
   /* The thread writes what is left on its own. */
   release(s);
   free(cache);
}

void
disk_cache_wait_for_idle(struct disk_cache *cache)
{
   WaitForSingleObject(cache->store->idle, INFINITE);
}

void
disk_cache_remove(struct disk_cache *cache, const cache_key key)
{
   WCHAR path[PATH_UNITS + 48];
   name_entry(cache->store, key, path);
   DeleteFileW(path);
}

void
disk_cache_put(struct disk_cache *cache, const cache_key key, const void *data, size_t size,
               struct cache_item_metadata *metadata)
{
   if (!cache || !size || size > ENTRY_LIMIT)
      return;
   struct store *s = cache->store;
   struct job *job = malloc(sizeof(*job) + size);
   if (!job)
      return;
   job->next = NULL;
   job->size = size;
   memcpy(job->key, key, CACHE_KEY_SIZE);
   memcpy(job->data, data, size);

   EnterCriticalSection(&s->lock);
   if (!s->running)
      s->running = start_writer(s);
   if (s->running && s->waiting + size <= QUEUE_LIMIT) {
      *s->last = job;
      s->last = &job->next;
      s->waiting += size;
      ResetEvent(s->idle);
      SetEvent(s->work);
      job = NULL;
   }
   LeaveCriticalSection(&s->lock);
   free(job);
}

void
disk_cache_put_nocopy(struct disk_cache *cache, const cache_key key, void *data, size_t size,
                      struct cache_item_metadata *metadata)
{
   disk_cache_put(cache, key, data, size, metadata);
   free(data);
}

void *
disk_cache_get(struct disk_cache *cache, const cache_key key, size_t *size)
{
   if (size)
      *size = 0;
   if (!cache)
      return NULL;
   struct store *s = cache->store;
   WCHAR path[PATH_UNITS + 48];
   name_entry(s, key, path);
   HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING,
                             FILE_ATTRIBUTE_NORMAL, NULL);
   if (file == INVALID_HANDLE_VALUE)
      return NULL;
   void *result = NULL, *sealed = NULL;
   LARGE_INTEGER length;
   DWORD got = 0;
   if (GetFileSizeEx(file, &length) && length.QuadPart > 0 && length.QuadPart < ENTRY_LIMIT + 4096)
      sealed = malloc(length.QuadPart);
   if (sealed && ReadFile(file, sealed, length.QuadPart, &got, NULL) && got == length.QuadPart) {
      DATA_BLOB in = {got, sealed}, name = {CACHE_KEY_SIZE, (BYTE *)key}, out;
      if (s->unprotect(&in, NULL, &name, NULL, NULL, CRYPTPROTECT_UI_FORBIDDEN, &out)) {
         result = malloc(out.cbData);
         if (result) {
            memcpy(result, out.pbData, out.cbData);
            if (size)
               *size = out.cbData;
         }
         LocalFree(out.pbData);
      }
   }
   free(sealed);
   CloseHandle(file);
   return result;
}

/* Only OpenGL uses keys without data. Not finding one is always allowed. */
void
disk_cache_put_key(struct disk_cache *cache, const cache_key key)
{
}

bool
disk_cache_has_key(struct disk_cache *cache, const cache_key key)
{
   return false;
}

void
disk_cache_compute_key(struct disk_cache *cache, const void *data, size_t size, cache_key key)
{
   struct mesa_sha1 ctx;
   _mesa_sha1_init(&ctx);
   _mesa_sha1_update(&ctx, cache->driver, sizeof(cache->driver));
   _mesa_sha1_update(&ctx, data, size);
   _mesa_sha1_final(&ctx, key);
}

void
disk_cache_set_callbacks(struct disk_cache *cache, disk_cache_put_cb put, disk_cache_get_cb get)
{
}

#endif
