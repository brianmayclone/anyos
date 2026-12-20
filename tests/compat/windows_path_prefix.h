// SPDX-License-Identifier: MIT
API int PathCommonPrefixW(const uint16_t *, const uint16_t *, uint16_t *);
static int test_path_prefix(void) {
    uint16_t path[260];
    return PathCommonPrefixW(L"C:\\Docs\\app", L"c:\\DOCS\\apple", path) == 7 &&
           path[0] == 'C' && path[3] == 'D' && path[4] == 'o' && path[6] == 's' && !path[7] &&
           PathCommonPrefixW(L"c:\\kit", L"C:\\bin", path) == 3 && path[2] == '\\' && !path[3] &&
           !PathCommonPrefixW(L"C:\\kit", L"D:\\kit", path) && !path[0] &&
           PathCommonPrefixW(L"\\\\srv\\share\\a", L"\\\\SRV\\share\\b", path) == 11 && !path[11] &&
           !PathCommonPrefixW(L"\\\\srv\\share", L"\\\\other\\share", path) && !path[0] &&
           PathCommonPrefixW(L"C:\\äöü", L"c:\\ÄÖÜ\\child", 0) == 6 &&
           PathCommonPrefixW(L"folder", L"folder", path) == 6 && !path[6] &&
           !PathCommonPrefixW(L"folder", L"folder2", path) && !path[0];
}
