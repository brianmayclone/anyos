// SPDX-License-Identifier: MIT
// Why does a card make no device for Direct3D 12? (#3105)
//   device-parts.exe [SECONDS]
//
// vkd3d-proton runs as in every program, but its vkCreateDevice ends up here. If the
// driver refuses, the same request is made again with parts of it left out: extensions
// with their structures, single functions and the queues. Two answers come out of it:
//   guilty    the few parts that are enough to make it fail
//   left out  what has to go so that everything else works together
// Then a second process asks vkd3d for a device without these extensions, and nothing in between.
#define COBJMACROS
#define INITGUID
#define VK_NO_PROTOTYPES
#include <windows.h>
#include <d3d12.h>
#include <stdio.h>
#include <stdlib.h>
#include "device_request.h"

enum { LONGEST_LIST = 4096 };
static double end;
static PFN_vkGetInstanceProcAddr real_get;

static void say(const char *format, ...) {
    va_list list;
    va_start(list, format);
    printf("PARTS "), vprintf(format, list), putchar('\n');
    va_end(list);
    fflush(stdout);
}
static double now(void) {
    LARGE_INTEGER t, hz;
    QueryPerformanceCounter(&t), QueryPerformanceFrequency(&hz);
    return (double)t.QuadPart / hz.QuadPart;
}
static bool time_left(void *data) {
    (void)data;
    return now() < end;
}

static void asked(int request, int with, int answer) { say("request %d with %d of %d parts: %d", request, with, count, answer); }

static int second_process(const char *without) {
    char self[MAX_PATH], line[MAX_PATH + 16];
    GetModuleFileNameA(NULL, self, sizeof self);
    snprintf(line, sizeof line, "\"%s\" check", self);
    SetEnvironmentVariableA("VKD3D_DISABLE_EXTENSIONS", without);
    STARTUPINFOA start = {.cb = sizeof start, .dwFlags = STARTF_USESTDHANDLES, .hStdInput = GetStdHandle(STD_INPUT_HANDLE),
                          .hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE), .hStdError = GetStdHandle(STD_ERROR_HANDLE)};
    PROCESS_INFORMATION process;
    DWORD code = 1;
    if (!CreateProcessA(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &start, &process)) return say("no second process, error %lu", GetLastError()), 1;
    if (WaitForSingleObject(process.hProcess, 60000)) say("the second process does not end"), TerminateProcess(process.hProcess, 1);
    GetExitCodeProcess(process.hProcess, &code);
    return (int)code;
}

static void finish(int code) {
    say("%s", code ? "FAIL" : "PASS");
    ExitProcess(code);
}

static VKAPI_ATTR VkResult VKAPI_CALL create(VkPhysicalDevice card, const VkDeviceCreateInfo *info, const VkAllocationCallbacks *memory, VkDevice *device) {
    const double start = now();
    const VkResult first = real_create(card, info, memory, device);
    say("vkd3d asks for %u extensions, answer %d after %.0f ms", info->enabledExtensionCount, first, (now() - start) * 1e3);
    if (!first) say("the card makes this device, there is nothing to search"), finish(0);
    static Request r;
    r.card = card, r.info = info;
    if (info->pEnabledFeatures) r.features = *info->pEnabledFeatures;
    take_apart(&r);
    bool all[MOST_PARTS] = {0}, guilty[MOST_PARTS], works[MOST_PARTS] = {0};
    for (int i = 0; i < count; i++) all[i] = true;
    const int again = make(&r, all);
    say("%d parts, the same request again: %d", count, again);
    if (again != first) say("FAIL, the answer is not the same"), finish(1); // then a search proves nothing

    memcpy(guilty, all, sizeof guilty);
    const Search search = {count, first, make, time_left, &r};
    const bool done = smallest(&search, guilty);
    int left = 0;
    for (int i = 0; i < count; i++)
        if (guilty[i]) left++, say("guilty: %s", name_of(&parts[i]));
    say("%s after %d requests, %d parts are enough for %d", done ? "found" : "no time left", requests, left, first);
    if (!left) say("FAIL, the card makes no device at all"), finish(1);

    const int nothing = make(&r, works);
    if (nothing) say("FAIL, nothing of it: %d", nothing), finish(1);
    for (bool more = true; more && time_left(NULL);) { // one part may need another that comes later
        bool before[MOST_PARTS];
        memcpy(before, works, sizeof before);
        grow(&r, works, all, 0, count);
        more = memcmp(before, works, sizeof before);
    }
    static char without[LONGEST_LIST];
    bool other = false;
    for (int i = 0; i < count; i++) {
        if (works[i]) continue;
        bool plus[MOST_PARTS];
        memcpy(plus, works, sizeof plus), plus[i] = true;
        say("left out: %s, with it: %d", name_of(&parts[i]), time_left(NULL) ? make(&r, plus) : 1);
        if (parts[i].kind != EXTENSION) other = true;
        else if (strlen(without) + strlen(parts[i].name) + 2 < sizeof without) strcat(strcat(without, *without ? "," : ""), parts[i].name);
    }
    say("%d requests in %.1f s%s", requests, now() - start, time_left(NULL) ? "" : ", no time left, so more may work");
    if (other) say("vkd3d can only leave out extensions, so the second process may fail");
    say("VKD3D_DISABLE_EXTENSIONS=%s", without);
    finish(second_process(without));
    return first;
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL get(VkInstance of, const char *name) {
    const PFN_vkVoidFunction found = real_get(of, name);
    if (!found || !of || strcmp(name, "vkCreateDevice")) return found;
    real_create = (PFN_vkCreateDevice)found;
    destroy = (PFN_vkDestroyDevice)real_get(of, "vkDestroyDevice");
    return destroy ? (PFN_vkVoidFunction)create : found;
}
static FARPROC WINAPI get_address(HMODULE module, const char *name) {
    const FARPROC found = GetProcAddress(module, name);
    if (!found || (ULONG_PTR)name < 0x10000 || strcmp(name, "vk_icdGetInstanceProcAddr") || module != GetModuleHandleA("wxe-vulkan-card.dll")) return found;
    real_get = (PFN_vkGetInstanceProcAddr)(void *)found;
    return (FARPROC)(void *)get;
}
// Puts get_address in the place of GetProcAddress in the import table of a library.
static bool step_in(HMODULE library) {
    BYTE *base = (BYTE *)library;
    const IMAGE_NT_HEADERS *head = (void *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    const IMAGE_IMPORT_DESCRIPTOR *from = (void *)(base + head->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress);
    for (; from->Name; from++) {
        const IMAGE_THUNK_DATA *name = (void *)(base + from->OriginalFirstThunk);
        IMAGE_THUNK_DATA *place = (void *)(base + from->FirstThunk);
        for (; name->u1.AddressOfData; name++, place++) {
            if (IMAGE_SNAP_BY_ORDINAL(name->u1.Ordinal) || strcmp((char *)((IMAGE_IMPORT_BY_NAME *)(base + name->u1.AddressOfData))->Name, "GetProcAddress")) continue;
            DWORD before;
            if (!VirtualProtect(place, sizeof *place, PAGE_READWRITE, &before)) return false;
            place->u1.Function = (ULONG_PTR)get_address;
            VirtualProtect(place, sizeof *place, before, &before);
            return true;
        }
    }
    return false;
}

int main(int count_of, char **words) {
    const bool check = count_of > 1 && !strcmp(words[1], "check");
    end = now() + (count_of > 1 && atoi(words[1]) > 0 ? atoi(words[1]) : 60);
    const HMODULE core = LoadLibraryA("d3d12core.dll"), library = LoadLibraryA("d3d12.dll");
    const PFN_D3D12_CREATE_DEVICE make_device = library ? (PFN_D3D12_CREATE_DEVICE)(void *)GetProcAddress(library, "D3D12CreateDevice") : NULL;
    if (!core || !make_device) say("FAIL, no Direct3D 12"), ExitProcess(1);
    if (!check && !step_in(core)) say("FAIL, no way into vkd3d"), ExitProcess(1);
    ID3D12Device *device = NULL;
    const HRESULT result = make_device(NULL, D3D_FEATURE_LEVEL_11_0, &IID_ID3D12Device, (void **)&device);
    // WXE loads the driver of the processor only after that of the card has failed.
    const bool processor = GetModuleHandleA("wxe-vulkan.dll");
    say("%sDirect3D 12: %08lx, %s", check ? "without them, " : "", result, FAILED(result) ? "no device" : processor ? "the processor draws" : "the card makes a device");
    if (!check) say("FAIL, vkCreateDevice of the card was never called"); // create() does not return
    ExitProcess(!check || FAILED(result) || processor);
}
