// SPDX-License-Identifier: MIT
// QueryDisplayConfig names a source and a target mode, and both agree with
// EnumDisplaySettings. Exits with 0 or a line number.
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#define CHECK(x) do { if (!(x)) { printf("line %d\n", __LINE__); fflush(stdout); ExitProcess(__LINE__); } } while (0)
int main(void) {
    UINT32 paths = 0, modes = 0;
    CHECK(!GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &paths, &modes) && paths == 1 && modes == 2);
    DISPLAYCONFIG_PATH_INFO path;
    DISPLAYCONFIG_MODE_INFO mode[4];
    UINT32 few = 1, room = 4;
    CHECK(QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &paths, &path, &few, mode, NULL) == ERROR_INSUFFICIENT_BUFFER);
    CHECK(!QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &paths, &path, &room, mode, NULL) && paths == 1 && room == 2);
    CHECK(path.flags & DISPLAYCONFIG_PATH_ACTIVE);
    CHECK(path.sourceInfo.modeInfoIdx < room && path.targetInfo.modeInfoIdx < room);
    const DISPLAYCONFIG_MODE_INFO *s = mode + path.sourceInfo.modeInfoIdx, *t = mode + path.targetInfo.modeInfoIdx;
    CHECK(s->infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE && s->id == path.sourceInfo.id);
    CHECK(t->infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET && t->id == path.targetInfo.id);
    DEVMODEW now = {.dmSize = sizeof now};
    CHECK(EnumDisplaySettingsW(NULL, ENUM_CURRENT_SETTINGS, &now));
    CHECK(s->sourceMode.width == now.dmPelsWidth && s->sourceMode.height == now.dmPelsHeight);
    const DISPLAYCONFIG_VIDEO_SIGNAL_INFO *v = &t->targetMode.targetVideoSignalInfo;
    CHECK(v->activeSize.cx == now.dmPelsWidth && v->activeSize.cy == now.dmPelsHeight);
    CHECK(v->vSyncFreq.Denominator && v->vSyncFreq.Numerator / v->vSyncFreq.Denominator == now.dmDisplayFrequency);
    CHECK(path.targetInfo.refreshRate.Numerator == v->vSyncFreq.Numerator && v->hSyncFreq.Denominator && v->pixelRate);
    return 0;
}
