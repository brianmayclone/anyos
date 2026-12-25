// SPDX-License-Identifier: MIT
// Narrow SHLWAPI path helpers, included at the end of dos_path.h. Every character
// they look for is ASCII, so bytes can be compared without a conversion.

DOS_PATH(PathFindFileNameA, 4) char *PathFindFileNameA(const char *path) {
    const char *leaf = path;
    for (; path && *path; ++path)
        if ((separator(*path) || *path == ':') && path[1] && !separator(path[1]))
            leaf = path + 1;
    return (char *)leaf;
}

int DOS_PATH(PathIsUNCA, 4) PathIsUNCA(const char *path) {
    return path && path[0] == '\\' && path[1] == '\\';
}

void DOS_PATH(PathRemoveExtensionA, 4) PathRemoveExtensionA(char *path) {
    char *dot = PathFindExtensionA(path);
    if (dot && *dot)
        *dot = 0;
}

int DOS_PATH(PathStripToRootA, 4) PathStripToRootA(char *path) {
    uint16_t wide[PATH_CAP];
    unsigned n = 0;
    for (; path && path[n] && n < PATH_CAP - 1; ++n)
        wide[n] = (unsigned char)path[n];
    wide[n] = 0;
    unsigned root = root_length(wide);
    if (!root)
        return 0;
    path[root] = 0;
    return 1;
}
