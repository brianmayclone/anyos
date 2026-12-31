// SPDX-License-Identifier: MIT
// Whether Direct3D 11 draws on a graphics card. The image has two Vulkan
// drivers for 64-bit programs. wxe-vulkan-card.dll hands the work to the card
// through the interface of anyOS and offers no functions while WxeVulkanCard
// says no. wxe-vulkan.dll then computes on the processor, inside the program.
#include "card.h"
#include "factory.h"

__declspec(dllimport) uintptr_t LoadLibraryW(const uint16_t *);
__declspec(dllimport) int FreeLibrary(uintptr_t);
__declspec(dllimport) int SwitchToThread(void);
__declspec(dllimport) void *GetProcAddress(uintptr_t, const char *);
__declspec(dllimport) unsigned WxeVenusCaps(unsigned *, unsigned);

enum { ONLY_A_CARD = 1u << 31 }; // Otherwise the processor would answer as well.
enum { UNKNOWN, CARD, PROCESSOR };
static unsigned choice;

// wxe-vulkan-card.dll asks this before each instance.
__declspec(dllexport) int WxeVulkanCard(void) {
    unsigned now = __atomic_load_n(&choice, __ATOMIC_ACQUIRE);
    if (now == UNKNOWN) {
        unsigned caps[64];
        unsigned found = WxeVenusCaps(caps, sizeof(caps) | ONLY_A_CARD) >= 156 && caps[4] && caps[38] ? CARD : PROCESSOR;
        // Another thread may already have given the card up.
        if (__atomic_compare_exchange_n(&choice, &now, found, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) now = found;
    }
    return now == CARD;
}
void card_use(int card) {
    __atomic_store_n(&choice, card ? CARD : PROCESSOR, __ATOMIC_RELEASE);
}

// The driver tells WxeVenusAdapter about each card while an instance lists
// its devices. Programs choose an adapter before they create a device, so
// this happens for the first factory.
typedef struct { unsigned type; const void *next; unsigned flags; const void *application;
                 unsigned layers; const void *layer_names; unsigned extensions; const void *extension_names; } InstanceInfo;
void card_find(void) {
    static unsigned state;
    unsigned fresh = 0;
    if (!WxeVulkanCard()) return;
    if (!__atomic_compare_exchange_n(&state, &fresh, 1, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
        while (__atomic_load_n(&state, __ATOMIC_ACQUIRE) == 1) SwitchToThread();
        return;
    }
    uintptr_t driver = LoadLibraryW(u"C:\\Windows\\System32\\wxe-vulkan-card.dll");
    void *(*get)(void *, const char *) = driver ? GetProcAddress(driver, "vk_icdGetInstanceProcAddr") : NULL;
    int (*create)(const InstanceInfo *, const void *, void **) = get ? get(NULL, "vkCreateInstance") : NULL;
    void *instance = NULL;
    const InstanceInfo info = {.type = 1};
    if (create && !create(&info, NULL, &instance)) {
        int (*list)(void *, unsigned *, void *) = get(instance, "vkEnumeratePhysicalDevices");
        void (*destroy)(void *, const void *) = get(instance, "vkDestroyInstance");
        unsigned count = 0;
        if (list) list(instance, &count, NULL);
        if (destroy) destroy(instance, NULL);
    }
    if (driver) FreeLibrary(driver);
    __atomic_store_n(&state, 2, __ATOMIC_RELEASE);
}
// The adapter of a device whose creator did not name one.
Object *card_adapter(void) {
    static DxBackend card = {{dx_adapter_methods, 0}, {dx_factory_methods, 0}, 1, NULL, NULL};
    const AdapterDesc *found = WxeVulkanCard() ? dx_venus_adapter(0) : NULL;
    if (!found) return &dx_backends[0].adapter;
    __atomic_store_n(&card.venus, found, __ATOMIC_RELEASE);
    return &card.adapter;
}
