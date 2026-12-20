// SPDX-License-Identifier: MIT
// Shared by the standalone Win64 test and the optional DXVK/Venus probe.
static void test_display_config(const LUID *expected) {
    UINT32 paths = 0, modes = 0;
    DISPLAYCONFIG_PATH_INFO path;
    DISPLAYCONFIG_MODE_INFO mode;
    const UINT32 flags = QDC_ONLY_ACTIVE_PATHS | QDC_VIRTUAL_MODE_AWARE;
    if (GetDisplayConfigBufferSizes(0, &paths, &modes) != ERROR_INVALID_PARAMETER ||
        GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &paths, &modes) != ERROR_NOT_SUPPORTED ||
        GetDisplayConfigBufferSizes(flags, &paths, &modes) || paths != 1 || modes != 1)
        ExitProcess(60);
    paths = 0;
    if (QueryDisplayConfig(flags, &paths, &path, &modes, &mode, NULL) != ERROR_INSUFFICIENT_BUFFER)
        ExitProcess(61);
    paths = 1;
    if (QueryDisplayConfig(flags, &paths, &path, &modes, &mode, NULL) ||
        path.flags != DISPLAYCONFIG_PATH_ACTIVE || path.sourceInfo.modeInfoIdx ||
        !path.targetInfo.targetAvailable || path.targetInfo.modeInfoIdx != DISPLAYCONFIG_PATH_MODE_IDX_INVALID ||
        mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE ||
        mode.sourceMode.width != (UINT32)GetSystemMetrics(SM_CXSCREEN) ||
        mode.sourceMode.height != (UINT32)GetSystemMetrics(SM_CYSCREEN) ||
        mode.sourceMode.pixelFormat != DISPLAYCONFIG_PIXELFORMAT_32BPP)
        ExitProcess(62);
    LUID id = mode.adapterId;
    if (id.LowPart != path.sourceInfo.adapterId.LowPart || id.HighPart != path.sourceInfo.adapterId.HighPart ||
        id.LowPart != path.targetInfo.adapterId.LowPart || id.HighPart != path.targetInfo.adapterId.HighPart ||
        (expected && (id.LowPart != expected->LowPart || id.HighPart != expected->HighPart)))
        ExitProcess(63);
    DISPLAYCONFIG_SOURCE_DEVICE_NAME source;
    source.header = (DISPLAYCONFIG_DEVICE_INFO_HEADER){DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                                                       sizeof(source) - 1, id, path.sourceInfo.id};
    if (DisplayConfigGetDeviceInfo(&source.header) != ERROR_INSUFFICIENT_BUFFER) ExitProcess(64);
    source.header.size++;
    if (DisplayConfigGetDeviceInfo(&source.header)) ExitProcess(65);
    static const WCHAR name[] = L"\\\\.\\DISPLAY1";
    for (unsigned i = 0; i < sizeof name / sizeof *name; ++i)
        if (source.viewGdiDeviceName[i] != name[i]) ExitProcess(66);
    DISPLAYCONFIG_TARGET_DEVICE_NAME target;
    target.header = (DISPLAYCONFIG_DEVICE_INFO_HEADER){DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                                                       sizeof target, id, path.targetInfo.id};
    if (DisplayConfigGetDeviceInfo(&target.header) || !target.monitorFriendlyDeviceName[0] ||
        target.outputTechnology != DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL)
        ExitProcess(67);
    target.header.id++;
    if (DisplayConfigGetDeviceInfo(&target.header) != ERROR_INVALID_PARAMETER) ExitProcess(68);
}
