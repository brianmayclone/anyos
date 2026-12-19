// SPDX-License-Identifier: MIT
// Crypt32 SIP registration stores dispatch metadata only. It never loads
// a provider or grants trust to the provider, its DLL, or any signed file.
#ifndef _M_IX86
OS void SetLastError(unsigned);
#endif

typedef struct {
    uint32_t a;
    uint16_t b, c;
    uint8_t d[8];
} SipSubject;

typedef struct {
    unsigned size;
    const SipSubject *subject;
    const Unit *dll, *magic;
    const Unit *callbacks[8];
} SipProvider;
_Static_assert(sizeof(SipSubject) == 16, "GUID");
_Static_assert(sizeof(SipProvider) == 12 * sizeof(Handle), "SIP_ADD_NEWPROVIDER");

static const Unit *const sip_operations[] = {
    L"IsMyFileType", L"GetSignedDataMsg", L"PutSignedDataMsg", L"CreateIndirectData",
    L"VerifyIndirectData", L"RemoveSignedDataMsg", L"IsMyFileType2", L"GetCaps"
};
static void sip_path(Unit *path, const SipSubject *id, unsigned index) {
    // All components except the GUID are compile-time strings. The longest
    // path is below 128 UTF-16 units, within the registry path buffer.
    static const Unit prefix[] = L"Software\\Microsoft\\Cryptography\\OID\\EncodingType 0\\CryptSIPDll";
    unsigned n = sizeof(prefix) / sizeof(Unit) - 1;
    copy(path, prefix, sizeof(prefix));
    for (const Unit *p = sip_operations[index]; *p; ++p)
        append(path, &n, *p);
    append(path, &n, '\\');
    append(path, &n, '{');
    hex(path, &n, id->a, 8);
    append(path, &n, '-');
    hex(path, &n, id->b, 4);
    append(path, &n, '-');
    hex(path, &n, id->c, 4);
    for (unsigned j = 0; j < 8; ++j) {
        if (j == 0 || j == 2)
            append(path, &n, '-');
        hex(path, &n, id->d[j], 2);
    }
    append(path, &n, '}');
}
static int sip_error(unsigned error) {
    SetLastError(error);
    return 0;
}
static unsigned sip_string_bytes(const Unit *s) {
    if (s && s[0])
        for (unsigned n = 1; n < 32768; ++n)
            if (!s[n])
                return (n + 1) * sizeof(Unit);
    return 0;
}

int API(CryptSIPAddProvider, 4) CryptSIPAddProvider(const SipProvider *p) {
    // Windows 7 ends at IsMyFileType2. The GetCaps pointer is optional
    // and may be read only when the caller supplied the newer structure.
    if (!p || p->size < offsetof(SipProvider, callbacks[7]) || !p->subject)
        return sip_error(INVALID);
    unsigned count = p->size >= sizeof(*p) ? 8 : 7;
    unsigned dll_bytes = sip_string_bytes(p->dll), lengths[8];
    if (!dll_bytes)
        return sip_error(INVALID);
    for (unsigned i = 0; i < count; ++i) {
        lengths[i] = sip_string_bytes(p->callbacks[i]);
        if (!lengths[i] && (p->callbacks[i] || (i >= 1 && i <= 5)))
            return sip_error(INVALID);
    }
    for (unsigned i = 0; i < count; ++i) {
        if (!lengths[i])
            continue;
        Unit path[MAX_PATH_UNITS];
        sip_path(path, p->subject, i);
        Handle key;
        unsigned disposition;
        long err = RegCreateKeyExW(MACHINE, path, 0, NULL, 0, ACCESS_SET, NULL, &key, &disposition);
        if (err)
            return sip_error(err);
        err = RegSetValueExW(key, L"Dll", 0, 1, p->dll, dll_bytes);
        if (!err)
            err = RegSetValueExW(key, L"FuncName", 0, 1, p->callbacks[i], lengths[i]);
        RegCloseKey(key);
        if (err) {
            if (disposition == 1)
                RegDeleteKeyW(MACHINE, path);
            return sip_error(err);
        }
    }
    return 1;
}

int API(CryptSIPRemoveProvider, 4) CryptSIPRemoveProvider(const SipSubject *subject) {
    if (!subject)
        return sip_error(INVALID);
    int removed = 0;
    for (unsigned i = 0; i < sizeof(sip_operations) / sizeof(*sip_operations); ++i) {
        Unit path[MAX_PATH_UNITS];
        sip_path(path, subject, i);
        long err = RegDeleteKeyW(MACHINE, path);
        if (!err)
            removed = 1;
        else if (err != MISSING && err != 3)
            return sip_error(err);
    }
    return removed || sip_error(MISSING);
}
