// SPDX-License-Identifier: MIT
// Shared SHLWAPI path helpers. Operate on DOS strings before translation
// to the native filesystem, without probing or opening the target.
#ifdef _M_IX86
#define DOS_PATH(name, bytes) WIN(name, bytes)
#else
#define DOS_PATH(name, bytes) EXPORT
#endif

DOS_PATH(PathBuildRootW, 8) uint16_t *PathBuildRootW(uint16_t *root, int drive) {
    if (root && (unsigned)drive < 26) {
        root[0] = 'A' + drive;
        root[1] = ':';
        root[2] = '\\';
        root[3] = 0;
    }
    return root;
}

int DOS_PATH(PathGetDriveNumberW, 4) PathGetDriveNumberW(const uint16_t *path) {
    // A verbatim DOS path still names a drive. UNC shares and volume
    // GUIDs have no letter and fail the same check as ordinary UNC paths.
    if (path && path[0] == '\\' && path[1] == '\\' && path[2] == '?' && path[3] == '\\')
        path += 4;
    if (!path || !*path || path[1] != ':')
        return -1;
    unsigned drive = (*path | 32u) - 'a';
    return drive < 26 ? (int)drive : -1;
}

int DOS_PATH(PathIsRelativeW, 4) PathIsRelativeW(const uint16_t *path) {
    return !path || !*path || (*path != '\\' && path[1] != ':');
}

int DOS_PATH(PathIsUNCW, 4) PathIsUNCW(const uint16_t *path) {
    return path && path[0] == '\\' && path[1] == '\\';
}

DOS_PATH(PathGetArgsW, 4) const uint16_t *PathGetArgsW(const uint16_t *path) {
    if (!path)
        return NULL;
    int quotes = 0;
    for (; *path; ++path) {
        if (*path == '"')
            quotes ^= 1;
        if (!quotes && *path == ' ')
            return path + 1;
    }
    return path;
}

uint32_t DOS_PATH(PathGetCharTypeW, 4) PathGetCharTypeW(uint16_t c) {
    enum { LONG = 1, SHORT = 2, WILD = 4, SEPARATOR = 8 };
    if (c < 32 || c == '"' || c == '<' || c == '>' || c == '|')
        return 0;
    if (c == ':' || c == '\\' || c == '/')
        return SEPARATOR;
    if (c == '*' || c == '?')
        return WILD;
    if (c >= 128 || (c >= '0' && c <= '9') || ((c | 32) >= 'a' && (c | 32) <= 'z'))
        return LONG | SHORT;
    for (const char *allowed = "!#$%&'()-@^_`{}~"; *allowed; ++allowed)
        if (c == *allowed)
            return LONG | SHORT;
    return LONG;
}

#undef DOS_PATH
