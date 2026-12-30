// SPDX-License-Identifier: MIT
// The later versions of a DXGI adapter. Unity asks for IDXGIAdapter3 before it
// uses Direct3D 12. Exit 0 means passed, other codes name the failed step.
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <dxgi1_6.h>
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)

int main(void) {
    IDXGIFactory1 *factory;
    IDXGIAdapter1 *first;
    CHECK(1, !CreateDXGIFactory1(&IID_IDXGIFactory1, (void **)&factory));
    CHECK(2, !IDXGIFactory1_EnumAdapters1(factory, 0, &first));
    DXGI_ADAPTER_DESC1 old;
    CHECK(3, !IDXGIAdapter1_GetDesc1(first, &old));

    IDXGIAdapter2 *two;
    DXGI_ADAPTER_DESC2 desc2;
    CHECK(4, !IDXGIAdapter1_QueryInterface(first, &IID_IDXGIAdapter2, (void **)&two));
    CHECK(5, !IDXGIAdapter2_GetDesc2(two, &desc2) && !memcmp(&desc2, &old, offsetof(DXGI_ADAPTER_DESC1, Flags) + 4));
    CHECK(6, IDXGIAdapter2_GetDesc2(two, NULL) == DXGI_ERROR_INVALID_CALL);
    IDXGIAdapter2_Release(two);

    IDXGIAdapter3 *three;
    DXGI_QUERY_VIDEO_MEMORY_INFO info;
    CHECK(10, !IDXGIAdapter1_QueryInterface(first, &IID_IDXGIAdapter3, (void **)&three));
    CHECK(11, !IDXGIAdapter3_QueryVideoMemoryInfo(three, 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &info));
    CHECK(12, info.Budget <= old.DedicatedVideoMemory && info.AvailableForReservation <= info.Budget);
    CHECK(13, !IDXGIAdapter3_QueryVideoMemoryInfo(three, 0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &info) && info.Budget);
    CHECK(14, IDXGIAdapter3_QueryVideoMemoryInfo(three, 0, 2, &info) == DXGI_ERROR_INVALID_CALL);
    CHECK(15, !IDXGIAdapter3_SetVideoMemoryReservation(three, 0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, 1 << 20));
    CHECK(16, !IDXGIAdapter3_QueryVideoMemoryInfo(three, 0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &info) &&
              info.CurrentReservation == 1 << 20);
    CHECK(17, IDXGIAdapter3_SetVideoMemoryReservation(three, 0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
              info.AvailableForReservation + 1) == DXGI_ERROR_INVALID_CALL);
    HANDLE event = CreateEventW(NULL, FALSE, FALSE, NULL);
    DWORD cookie = 0;
    CHECK(18, !IDXGIAdapter3_RegisterVideoMemoryBudgetChangeNotificationEvent(three, event, &cookie) && cookie);
    IDXGIAdapter3_UnregisterVideoMemoryBudgetChangeNotification(three, cookie);

    IDXGIAdapter4 *four;
    DXGI_ADAPTER_DESC3 desc3;
    CHECK(20, !IDXGIAdapter3_QueryInterface(three, &IID_IDXGIAdapter4, (void **)&four));
    CHECK(21, !IDXGIAdapter4_GetDesc3(four, &desc3) && !memcmp(&desc3, &desc2, sizeof desc2));
    IDXGIAdapter4_Release(four);
    CHECK(22, IDXGIAdapter3_Release(three) && !IDXGIAdapter1_Release(first));
    IDXGIFactory1_Release(factory);
    return 0;
}
