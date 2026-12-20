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

API uint32_t UrlUnescapeA(char *, char *, uint32_t *, uint32_t);
static int test_url_unescape(void) {
    char text[] = "%2f+%20?%41%";
    char out[16];
    uint32_t n = 6;
    out[6] = '!';
    if (UrlUnescapeA(text, out, &n, 0) != 0x80004003 || n != 7 || out[6] != '!') return 0;
    if (UrlUnescapeA(text, out, &n, 0) || n != 6 || out[0] != '/' || out[1] != '+' ||
        out[2] != ' ' || out[3] != '?' || out[4] != 'A' || out[5] != '%' || out[6]) return 0;
    if (UrlUnescapeA(text, 0, 0, 0x02100000) || text[0] != '/' || text[3] != '?' ||
        text[4] != '%' || text[5] != '4' || text[6] != '1' || text[7] != '%' || text[8]) return 0;
    n = sizeof(out);
    return !UrlUnescapeA("%G1#%42", out, &n, 0x02000000) && n == 7 &&
           out[0] == '%' && out[4] == '%' && !out[7] &&
           UrlUnescapeA(0, out, &n, 0) == 0x80070057 &&
           UrlUnescapeA("%C3%A4", out, &n, 0x40000) == 0x80070057 &&
           UrlUnescapeA(text, 0, 0, 0) == 0x80070057;
}
