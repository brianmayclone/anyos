// SPDX-License-Identifier: MIT
// The worker names a cabinet next to the package and the certificate that
// must have signed it. Trust is decided here, by the documented functions.
IMPORT int FreeLibrary(uintptr_t);

struct TrustFile {
    unsigned size;
    const Unit *path;
    uintptr_t handle;
    const void *subject;
};
struct TrustData {
    unsigned size;
    void *policy, *sip;
    unsigned ui, revocation, choice;
    const struct TrustFile *file;
    unsigned action;
    uintptr_t state;
    const Unit *url;
    unsigned flags, context;
    void *settings;
};
struct TrustCertificate {
    unsigned size;
    const struct { unsigned encoding; const Byte *data; unsigned size; } *context;
};

static unsigned signed_by(const Unit *path, const Byte *certificate, unsigned size) {
    static const unsigned generic[4] = {0x00aac56b, 0x11d0cd44, 0xc000c28c, 0xee95c24f};
    uintptr_t library = LoadLibraryW(L"wintrust.dll");
    if (!library)
        return 1603;
    unsigned(MSI_CALL *verify)(uintptr_t, const void *, struct TrustData *) =
        (void *)GetProcAddress(library, "WinVerifyTrust");
    void *(MSI_CALL *provider)(uintptr_t) = (void *)GetProcAddress(library, "WTHelperProvDataFromStateData");
    void *(MSI_CALL *signer)(void *, unsigned, int, unsigned) =
        (void *)GetProcAddress(library, "WTHelperGetProvSignerFromChain");
    const struct TrustCertificate *(MSI_CALL *leaf)(void *, unsigned) =
        (void *)GetProcAddress(library, "WTHelperGetProvCertFromChain");
    unsigned status = 1603;
    if (verify && provider && signer && leaf) {
        struct TrustFile file = {sizeof file, path, 0, NULL};
        struct TrustData data = {0};
        data.size = sizeof data;
        data.ui = 2;     // WTD_UI_NONE
        data.choice = 1; // WTD_CHOICE_FILE
        data.file = &file;
        data.action = 1; // WTD_STATEACTION_VERIFY
        unsigned trust = verify(UINTPTR_MAX, generic, &data);
        if (!trust) {
            void *chain = provider(data.state);
            chain = chain ? signer(chain, 0, 0, 0) : NULL;
            const struct TrustCertificate *found = chain ? leaf(chain, 0) : NULL;
            if (found && found->context && found->context->size == size) {
                status = 0;
                for (unsigned i = 0; i < size; ++i)
                    if (found->context->data[i] != certificate[i])
                        status = 1603;
            }
        }
        if (status)
            OutputDebugStringA(trust ? "[wxe-msi] cabinet has no valid signature\n"
                                     : "[wxe-msi] cabinet is signed by someone else\n");
        data.action = 2; // WTD_STATEACTION_CLOSE
        verify(UINTPTR_MAX, generic, &data);
    }
    FreeLibrary(library);
    return status;
}

static int signature_request(unsigned input, unsigned output, const Unit *package) {
    unsigned header[2];
    Unit path[261];
    if (!read_bytes(input, header, sizeof header) || !header[0] || header[0] > 220 ||
        !header[1] || header[1] > 65536)
        return 0;
    unsigned n = GetFullPathNameW(package, 261, path, NULL);
    while (n && n <= 260 && path[n - 1] != '\\')
        --n;
    if (!n || n + header[0] > 260 || !read_bytes(input, path + n, header[0] * 2))
        return 0;
    path[n + header[0]] = 0;
    for (unsigned i = n; path[i]; ++i)
        if (path[i] == '\\' || path[i] == '/' || path[i] == ':')
            return 0;
    Byte *certificate = allocate(header[1]);
    int ok = certificate && read_bytes(input, certificate, header[1]);
    if (ok) {
        unsigned status = signed_by(path, certificate, header[1]);
        ok = send_bytes(output, (const Byte *)&status, sizeof status);
    }
    discard(certificate);
    return ok;
}
