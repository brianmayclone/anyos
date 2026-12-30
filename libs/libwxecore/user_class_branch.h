// SPDX-License-Identifier: MIT
// Shared by the registry walker and the MSI owner counter. Compare a
// complete ASCII component, without extending redirection to its neighbours.
static Unit class_upper(Unit c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static int user_class_branch(const Unit *part) {
    static const Unit *const branches[] = {
        L"CLSID", L"DIRECTSHOW", L"INTERFACE", L"MEDIA TYPE", L"MEDIAFOUNDATION"
    };
    for (unsigned i = 0; i < sizeof branches / sizeof *branches; ++i) {
        const Unit *p = part, *b = branches[i];
        while (*b && *b == class_upper(*p)) ++p, ++b;
        if (!*b && (!*p || *p == '\\')) return 1;
    }
    return 0;
}
