// SPDX-License-Identifier: MIT
#pragma once
__declspec(dllimport) unsigned __stdcall SHGetKnownFolderPath(const void *, unsigned, uintptr_t, uint16_t **);

__declspec(dllimport) uintptr_t __stdcall GetModuleHandleA(const char *);
__declspec(dllimport) void *__stdcall GetProcAddress(uintptr_t, const char *);

static int user_environment_test(void) {
    typedef uintptr_t (__stdcall *Load)(const char *);
    typedef int (__stdcall *Free)(uintptr_t);
    typedef int (__stdcall *Expand)(uintptr_t, const uint16_t *, uint16_t *, unsigned);
    typedef int (__stdcall *Token)(uintptr_t, unsigned, uintptr_t *);
    uintptr_t base = GetModuleHandleA("kernel32.dll");
    Load load = GetProcAddress(base, "LoadLibraryA");
    Free unload = GetProcAddress(base, "FreeLibrary");
    Free close = GetProcAddress(base, "CloseHandle");
    Token token = GetProcAddress(GetModuleHandleA("advapi32.dll"), "OpenProcessToken");
    if (!load || !unload || !token || !close)
        return 0;
    uintptr_t slc = load("slc.dll");
    unsigned (__stdcall *dword)(const uint16_t *, unsigned *) =
        GetProcAddress(slc, "SLGetWindowsInformationDWORD");
    unsigned (__stdcall *info)(const uint16_t *, unsigned *, unsigned *, void **) =
        GetProcAddress(slc, "SLGetWindowsInformation");
    unsigned (__stdcall *connect)(uintptr_t *) = GetProcAddress(slc, "SLOpen");
    typedef unsigned (__stdcall *Deposit)(uintptr_t);
    typedef uintptr_t (__stdcall *OpenFileW)(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
    OpenFileW open_file = GetProcAddress(base, "CreateFileW");
    Deposit deposit = GetProcAddress(slc, "SLDepositMigrationBlob");
    if (!deposit || !open_file || deposit(0) != 0x80070057u ||
        deposit(~(uintptr_t)0) != 0x80070057u)
        return 0;
    uintptr_t file = open_file(L"C:\\Windows\\System32\\slc.dll", 0x80000000u, 7, 0, 3, 0, 0);
    if (file == ~(uintptr_t)0 || deposit(file) != 0x80004001u || !close(file))
        return 0;
    unsigned value = 42, size = 1;
    void *data = &size;
    typedef unsigned (__stdcall *SlClose)(uintptr_t);
    typedef unsigned (__stdcall *Consume)(uintptr_t, const void *, const void *, const uint16_t *, void *);
    typedef unsigned (__stdcall *KeyId)(uintptr_t, const uint16_t *, const uint16_t *, unsigned, const void *, void *);
    KeyId key_id = GetProcAddress(slc, "SLGetPKeyId");
    KeyId register_key = GetProcAddress(slc, "SLInstallProofOfPurchase");
    unsigned (__stdcall *remove_key)(uintptr_t, const void *) =
        GetProcAddress(slc, "SLUninstallProofOfPurchase");
    unsigned (__stdcall *offline_id)(uintptr_t, const void *, uint16_t **) =
        GetProcAddress(slc, "SLGenerateOfflineInstallationId");
    unsigned (__stdcall *offline_deposit)(uintptr_t, const void *, const uint16_t *, const uint16_t *) =
        GetProcAddress(slc, "SLDepositOfflineConfirmationId");
    uint16_t *out_id = (uint16_t *)1;
    unsigned (__stdcall *persist_rts)(uintptr_t, const void *, const void *, const void *, unsigned) =
        GetProcAddress(slc, "SLPersistRTSPayloadOverride");
    static const unsigned char rts[] = {15, 255, 255};
    unsigned (__stdcall *set_auth)(uintptr_t, unsigned, const void *) =
        GetProcAddress(slc, "SLSetAuthenticationData");
    unsigned (__stdcall *get_auth)(uintptr_t, unsigned *, void **) =
        GetProcAddress(slc, "SLGetAuthenticationResult");
    unsigned missing[4] = {23,24,25,26};
    typedef unsigned (__stdcall *PolicyInfo)(uintptr_t, const uint16_t *, unsigned *, unsigned *, void **);
    PolicyInfo service = GetProcAddress(slc, "SLGetServiceInformation");
    PolicyInfo policy_info = GetProcAddress(slc, "SLGetPolicyInformation");
    unsigned (__stdcall *policy_dword)(uintptr_t, const uint16_t *, unsigned *) =
        GetProcAddress(slc, "SLGetPolicyInformationDWORD");
    Consume consume = GetProcAddress(slc, "SLConsumeRight");
    SlClose finish = GetProcAddress(slc, "SLClose");
    unsigned (__stdcall *status)(uintptr_t,const void *,const void *,const uint16_t *,unsigned *,void **) =
        GetProcAddress(slc, "SLGetLicensingStatusInformation");
    unsigned (__stdcall *store)(uintptr_t,unsigned,const void *,void *) =
        GetProcAddress(slc, "SLInstallLicense");
    unsigned (__stdcall *remove_file)(uintptr_t,const void *) =
        GetProcAddress(slc, "SLUninstallLicense");
    unsigned (__stdcall *lookup_ids)(uintptr_t,unsigned,const void *,unsigned,unsigned *,void **) =
        GetProcAddress(slc, "SLGetSLIDList");
    unsigned (__stdcall *rearm)(uintptr_t,const void *,const void *,unsigned) =
        GetProcAddress(slc, "SLReArm");
    unsigned (__stdcall *installed_keys)(uintptr_t,const void *,unsigned *,void **) =
        GetProcAddress(slc, "SLGetInstalledProductKeyIds");
    void *(__stdcall *local_free)(void *) = GetProcAddress(base, "LocalFree");
    unsigned (__stdcall *metadata)(uintptr_t,const void *,const uint16_t *,unsigned *,unsigned *,void **) =
        GetProcAddress(slc, "SLGetLicenseInformation");
    typedef unsigned (__stdcall *ProductInfo)(uintptr_t, const void *, const uint16_t *, unsigned *, unsigned *, void **);
    ProductInfo sku_info = GetProcAddress(slc, "SLGetProductSkuInformation");
    ProductInfo app_info = GetProcAddress(slc, "SLGetApplicationInformation");
    ProductInfo pkey_info = GetProcAddress(slc, "SLGetPKeyInformation");
    unsigned data_type = 0;
    static unsigned document_id[4];
    // Inert, padded transport fixture. Storing it must never grant rights.
    static char payload[1369735];
    static const char sample[] =
        "<r:license xmlns:r=\"urn:mpeg:mpeg21:2003:01-REL-R-NS\" "
        "licenseId=\"{28273571-1874-4554-9c98-da0edc0b3729}\">"
        "<r:description>Label</r:description><r:version>1</r:version>"
        "<r:issuer><Signature><SignedInfo/><SignatureValue>test</SignatureValue>"
        "</Signature></r:issuer></r:license>";
    for (unsigned i=0; i<sizeof sample; ++i) ((volatile char *)payload)[i]=sample[i];
    static const char malformed[] = "<license/>";
    unsigned app[4] = {1,2,3,4};
    uintptr_t context = 1;
    if (!slc || !dword || !info || !connect || dword(0, &value) != 0x80070057u ||
        dword(L"anyOS-MissingPolicy", &value) != 0xc004f012u || value != 42 ||
        info(L"anyOS-MissingPolicy", 0, &size, &data) != 0xc004f012u || size || data ||
        !finish || !status || connect(0) != 0x80070057u || connect(&context) || !context ||
        !service || !local_free || service(context,L"Version",&data_type,&size,&data) ||
        data_type != 1 || size < 4 || !data || ((uint16_t *)data)[size/2 - 1] || local_free(data) ||
        service(context,L"ActivePlugins",&data_type,&size,&data) ||
        data_type != 7 || size != 4 || !data || *(unsigned *)data || local_free(data) ||
        service(context,L"SecureStoreId",0,&size,&data) != 0xc004f012u || size || data ||
        service(0,L"Version",0,&size,&data) != 0x80070057u ||
        !set_auth || set_auth(context,1,rts) != 0xc004f016u ||
        set_auth(context,1,0) != 0x8007000du || set_auth(0,0,0) != 0x80070057u ||
        !get_auth || get_auth(context,&size,&data) != 0xc004f079u || size || data ||
        get_auth(0,&size,&data) != 0x80070057u ||
        !persist_rts || persist_rts(context,missing,0,rts,3) != 0xc004f014u ||
        persist_rts(context,missing,0,rts,2) != 0x80070057u ||
        persist_rts(context,missing,0,"bad",3) != 0x80070057u ||
        !offline_id || !offline_deposit || offline_id(context,missing,&out_id) != 0xc004f014u ||
        out_id || offline_id(context,0,&out_id) != 0x80070057u ||
        offline_deposit(context,missing,L"test",L"absent") != 0xc004f014u ||
        offline_deposit(context,missing,L"",L"absent") != 0x80070057u ||
        !remove_key || remove_key(context,missing) != 0xc004f014u ||
        remove_key(context,0) != 0x80070057u || remove_key(0,missing) != 0x80070057u ||
        !register_key || register_key(context,L"test",L"absent",0,0,missing) != 0xc004f014u ||
        register_key(context,L"test",L"",0,0,missing) != 0x80070057u || missing[0] != 23 ||
        !key_id || key_id(context,L"test",L"",0,0,missing) != 0x80070057u ||
        key_id(context,L"test",L"absent",1,0,missing) != 0x80070057u ||
        key_id(context,L"test",L"absent",0,0,missing) != 0xc004f014u || missing[0] != 23 ||
        !policy_info || !policy_dword || policy_info(context,0,0,&size,&data) != 0x80070057u ||
        policy_info(context,L"Absent",0,&size,&data) != 0xc004f012u || size || data ||
        policy_dword(context,L"", &value) != 0x80070057u ||
        policy_dword(context,L"Absent",&value) != 0xc004f012u ||
        !consume || consume(context,0,0,0,0) != 0x80070057u ||
        consume(context,app,0,L"",0) != 0x80070057u ||
        consume(context,app,0,0,app) != 0x80070057u ||
        consume(context,app,0,0,0) != 0xc004f015u ||
        status(context,app,0,0,&size,&data) != 0xc004f012u || size || data ||
        !store || !remove_file || store(context,0,malformed,document_id)!=0x80070057u ||
        store(context,sizeof malformed,malformed,document_id)!=0xc004f01fu ||
        remove_file(context,document_id)!=0xc004f011u ||
        store(context,sizeof payload,payload,document_id) || document_id[0]!=0x28273571 ||
        finish(context) || connect(&context) ||
        store(context,sizeof payload,payload,0) ||
        !lookup_ids || !local_free || lookup_ids(context,2,document_id,3,&size,&data) ||
        size!=1 || !data || *(unsigned *)data!=document_id[0] || local_free(data) ||
        !metadata || metadata(context,document_id,L"Description",&data_type,&size,&data) ||
        data_type != 1 || size != 12 || !data || ((uint16_t *)data)[0] != 'L' ||
        ((uint16_t *)data)[5] || local_free(data) ||
        metadata(context,document_id,L"Version",0,&size,&data) || size != 4 ||
        !data || ((uint16_t *)data)[0] != '1' || local_free(data) ||
        metadata(context,document_id,L"LicenseType",&data_type,&size,&data)!=0xc004f012u ||
        data_type || size || data ||
        metadata(context,0,L"Version",0,&size,&data)!=0x80070057u ||
        lookup_ids(context,3,document_id,2,&size,&data) ||
        size!=1 || !data || *(unsigned *)data!=document_id[0] || local_free(data) ||
        !rearm || rearm(context,app,0,0)!=0xc004f016u ||
        rearm(context,0,0,0)!=0x80070057u || rearm(context,app,0,2)!=0x80070057u ||
        !installed_keys || installed_keys(context,document_id,&size,&data)!=0xc004f012u || size || data ||
        installed_keys(context,0,&size,&data)!=0x80070057u ||
        installed_keys(context,document_id,0,&data)!=0x80070057u ||
        installed_keys(context,document_id,&size,0)!=0x80070057u ||
        lookup_ids(context,0,0,0,&size,&data)!=0xc004f012u || size || data ||
        status(context,document_id,0,0,&size,&data)!=0xc004f012u || size || data ||
        !sku_info || !app_info || !pkey_info ||
        sku_info(context,document_id,L"Description",&data_type,&size,&data) != 0xc004f012u ||
        size || data || data_type || sku_info(context,0,L"Description",0,&size,&data) != 0x80070057u ||
        app_info(context,app,L"Missing",0,&size,&data) != 0xc004f012u ||
        pkey_info(context,document_id,L"Missing",0,&size,&data) != 0xc004f014u ||
        consume(context,app,document_id,L"custom",0) != 0xc004f015u ||
        remove_file(context,document_id) || remove_file(context,document_id)!=0xc004f011u ||
        finish(context) || finish(context) != 0x80070057u ||
        consume(context,app,0,0,0) != 0x80070057u || !unload(slc))
        return 0;
    typedef unsigned (__stdcall *Persist)(const void *, const void *, unsigned);
    typedef unsigned (__stdcall *LoadPolicy)(const void *, const void *, unsigned, uintptr_t *);
    const unsigned app_id[4] = {0x01020304, 5, 6, 7};
    const unsigned sku_id[4] = {0x0a0b0c0d, 8, 9, 1};
    uintptr_t spp = load("sppc.dll");
    PolicyInfo app_policy = GetProcAddress(spp, "SLGetApplicationPolicy");
    unsigned (__stdcall *unload_policy)(uintptr_t, unsigned) =
        GetProcAddress(spp, "SLUnloadApplicationPolicies");
    Persist persist = GetProcAddress(spp, "SLPersistApplicationPolicies");
    LoadPolicy policy = GetProcAddress(spp, "SLLoadApplicationPolicies");
    uintptr_t ctx = 1;
    if (!spp || !persist || !policy || !app_policy || !unload_policy ||
        app_policy(0,L"Absent",0,&size,&data) != 0x80070057u ||
        app_policy(1,L"Absent",0,&size,&data) != 0xc004f073u || size || data ||
        unload_policy(1,1) != 0x80070057u || unload_policy(1,0) != 0xc004f073u ||
        persist(0, 0, 0) != 0x80070057u ||
        persist(app_id, 0, 0) || persist(app_id, sku_id, 0) ||
        policy(0, 0, 0, &ctx) != 0x80070057u || ctx ||
        policy(app_id, sku_id, 0, &ctx) != 0xc004f072u || ctx)
        return 0;
    connect = GetProcAddress(spp, "SLOpen");
    context = 1;
    finish = GetProcAddress(spp, "SLClose");
    service = GetProcAddress(spp, "SLGetServiceInformation");
    get_auth = GetProcAddress(spp, "SLGetAuthenticationResult");
    set_auth = GetProcAddress(spp, "SLSetAuthenticationData");
    persist_rts = GetProcAddress(spp, "SLPersistRTSPayloadOverride");
    offline_id = GetProcAddress(spp, "SLGenerateOfflineInstallationId");
    offline_deposit = GetProcAddress(spp, "SLDepositOfflineConfirmationId");
    out_id = (uint16_t *)1;
    rearm = GetProcAddress(spp, "SLReArm");
    installed_keys = GetProcAddress(spp, "SLGetInstalledProductKeyIds");
    remove_key = GetProcAddress(spp, "SLUninstallProofOfPurchase");
    register_key = GetProcAddress(spp, "SLInstallProofOfPurchase");
    key_id = GetProcAddress(spp, "SLGetPKeyId");
#ifdef _WIN64
    unsigned (*register_plugin)(void) = GetProcAddress(spp, "SLRegisterPlugin");
    unsigned (*unregister_plugin)(void) = GetProcAddress(spp, "SLUnregisterPlugin");
    if (!register_plugin || !unregister_plugin || register_plugin() != 0x80004001u ||
        unregister_plugin() != 0x80004001u)
        return 0;
#endif
    consume = GetProcAddress(spp, "SLConsumeRight");
    deposit = GetProcAddress(spp, "SLDepositMigrationBlob");
    if (!spp || !finish || !deposit || deposit(0) != 0x80070057u || !connect ||
        connect(&context) || !context || !consume || consume(context,app_id,sku_id,0,0) != 0xc004f015u ||
        !service || !local_free || service(context,L"Version",&data_type,&size,&data) ||
        data_type != 1 || size < 4 || !data || ((uint16_t *)data)[size/2 - 1] || local_free(data) ||
        service(context,L"ActivePlugins",&data_type,&size,&data) ||
        data_type != 7 || size != 4 || !data || *(unsigned *)data || local_free(data) ||
        service(context,L"SecureStoreId",0,&size,&data) != 0xc004f012u || size || data ||
        service(0,L"Version",0,&size,&data) != 0x80070057u ||
        !set_auth || set_auth(context,1,rts) != 0xc004f016u ||
        set_auth(context,1,0) != 0x8007000du || set_auth(0,0,0) != 0x80070057u ||
        !get_auth || get_auth(context,&size,&data) != 0xc004f079u || size || data ||
        get_auth(0,&size,&data) != 0x80070057u ||
        !persist_rts || persist_rts(context,missing,0,rts,3) != 0xc004f014u ||
        persist_rts(context,missing,0,rts,2) != 0x80070057u ||
        persist_rts(context,missing,0,"bad",3) != 0x80070057u ||
        !offline_id || !offline_deposit || offline_id(context,missing,&out_id) != 0xc004f014u ||
        out_id || offline_id(context,0,&out_id) != 0x80070057u ||
        offline_deposit(context,missing,L"test",L"absent") != 0xc004f014u ||
        offline_deposit(context,missing,L"",L"absent") != 0x80070057u ||
        !rearm || rearm(context,app_id,sku_id,1)!=0xc004f016u ||
        !installed_keys || installed_keys(context,sku_id,&size,&data)!=0xc004f012u || size || data ||
        !remove_key || remove_key(context,missing) != 0xc004f014u ||
        remove_key(context,0) != 0x80070057u || remove_key(0,missing) != 0x80070057u ||
        !register_key || register_key(context,L"test",L"absent",0,0,missing) != 0xc004f014u ||
        register_key(context,L"test",L"",0,0,missing) != 0x80070057u || missing[0] != 23 ||
        !key_id || key_id(context,L"test",L"absent",0,0,missing) != 0xc004f014u ||
        finish(context) || rearm(context,app_id,0,0)!=0x80070057u ||
        installed_keys(context,sku_id,&size,&data)!=0x80070057u || size || data ||
        key_id(context,L"test",L"absent",0,0,missing) != 0x80070057u ||
        !unload(spp))
        return 0;
    uintptr_t env = load("userenv.dll"), h;
    Expand expand = GetProcAddress(env, "ExpandEnvironmentStringsForUserW");
    uint16_t out[128];
    out[0] = 0x1234;
    if (!env || !expand || expand(0, L"%SystemDrive%", out, 2) ||
        GetLastError() != 122 || out[0] != 0x1234 ||
        !expand(0, L"%SystemDrive%", out, 3) || out[0] != 'C' || out[1] != ':' || out[2])
        return 0;
    if (!expand(0, L"%sYsTeMrOoT%\\%USERPROFILE%-%MISSING%", out, 128))
        return 0;
    const uint16_t *expected = L"C:\\Windows\\%USERPROFILE%-%MISSING%";
    for (unsigned i = 0; out[i] || expected[i]; ++i)
        if (out[i] != expected[i])
            return 0;
    if (expand(123, L"%USERPROFILE%", out, 128) || GetLastError() != 6 ||
        !token(UINTPTR_MAX, 8, &h) || expand(h, L"%USERPROFILE%", out, 128) ||
        GetLastError() != 5 || !close(h))
        return 0;
    return unload(env);
}

static int file_attributes_test(void) {
    typedef int (__stdcall *Set)(const uint16_t *, unsigned);
    typedef int (__stdcall *SetA)(const char *, unsigned);
    typedef unsigned (__stdcall *Get)(const uint16_t *);
    typedef int (__stdcall *GetEx)(const uint16_t *, unsigned, unsigned *);
    typedef uintptr_t (__stdcall *Open)(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
    typedef int (__stdcall *Close)(uintptr_t);
    typedef int (__stdcall *Delete)(const uint16_t *);
    typedef int (__stdcall *Info)(uintptr_t, unsigned *);
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    Set set = GetProcAddress(module, "SetFileAttributesW");
    SetA seta = GetProcAddress(module, "SetFileAttributesA");
    Get get = GetProcAddress(module, "GetFileAttributesW");
    GetEx getex = GetProcAddress(module, "GetFileAttributesExW");
    Open open = GetProcAddress(module, "CreateFileW");
    Close close = GetProcAddress(module, "CloseHandle");
    Delete del = GetProcAddress(module, "DeleteFileW");
    Info info = GetProcAddress(module, "GetFileInformationByHandle");
    if (!set || !seta || !get || !getex || !open || !close || !del || !info)
        return 0;
    const uint16_t *file = L"C:\\Windows\\Temp\\wxe-dos-test.tmp";
    unsigned data[13];
    if (set(file, 0x80) || GetLastError() != 2)
        return 0;
    uintptr_t h = open(file, 0x40000000u, 7, 0, 1, 0, 0);
    if (h == UINTPTR_MAX || !set(file, 0x27) || get(file) != 0x27 ||
        !info(h, data) || data[0] != 0x27 || !close(h))
        return 0;
    if (!getex(file, 0, data) || data[0] != 0x27 || del(file) ||
        open(file, 0x40000000u, 7, 0, 3, 0, 0) != UINTPTR_MAX)
        return 0;
    if (set(file, 0x800) || GetLastError() != 50 || get(file) != 0x27)
        return 0;
    return seta("C:\\Windows\\Temp\\wxe-dos-test.tmp", 0x80) && get(file) == 0x80 && del(file);
}

#ifdef _M_IX86
__declspec(dllimport) int __stdcall SHCreateDirectory(uintptr_t, const uint16_t *);
#endif

static int shell_directory_test(void) {
    typedef int (__stdcall *Create)(uintptr_t, const uint16_t *);
    typedef int (__stdcall *Remove)(const uint16_t *);
    uintptr_t shell = GetModuleHandleA("shell32.dll");
    Create create = GetProcAddress(shell, (const char *)(uintptr_t)165);
    Remove remove = GetProcAddress(GetModuleHandleA("kernel32.dll"), "RemoveDirectoryW");
    uint16_t long_name[261];
    for (unsigned i = 0; i < 260; ++i)
        long_name[i] = 'a';
    long_name[260] = 0;
    if (!create || create != GetProcAddress(shell, "SHCreateDirectory") || !remove ||
        create(0, L"relative") != 161 || create(0, long_name) != 206)
        return 0;
    const uint16_t *leaf = L"C:\\Windows\\Temp\\wxe-folder-test\\child";
    typedef int (__stdcall *CreateEx)(uintptr_t, const uint16_t *, const void *);
    CreateEx create_ex = GetProcAddress(shell, "SHCreateDirectoryExW");
    if (!create_ex || create_ex(0, L"relative", 0) != 161 ||
        create_ex(0, leaf, long_name) != 50 || create_ex(0, leaf, 0) ||
        create_ex(0, leaf, 0) != 183)
        return 0;
#ifdef _M_IX86
    int exists = SHCreateDirectory(0, leaf); // linked by ordinal 165
#else
    int exists = create(0, leaf);
#endif
    return remove(leaf) && remove(L"C:\\Windows\\Temp\\wxe-folder-test") && exists == 183;
}

// Packages store the canonical folder names, which differ from the names of
// the FOLDERID constants.
static int folder_names_test(void) {
    typedef struct Com { void *const *vt; } Com;
    typedef uintptr_t (__stdcall *Load)(const char *);
    uintptr_t ole = ((Load)GetProcAddress(GetModuleHandleA("kernel32.dll"), "LoadLibraryA"))("ole32.dll");
    unsigned (__stdcall *start)(void *, unsigned) = GetProcAddress(ole, "CoInitializeEx");
    void (__stdcall *stop)(void) = GetProcAddress(ole, "CoUninitialize");
    unsigned (__stdcall *make)(const void *, void *, unsigned, const void *, void **) =
        GetProcAddress(ole, "CoCreateInstance");
    static const uint32_t class[] = {0x4df0c730, 0x4ae3df9d, 0x6baa5391, 0x5a79e982};
    static const uint32_t type[] = {0x8be2d872, 0x4d4786aa, 0xcc3276b7, 0x18700ca4};
    static const struct {
        const uint16_t *name;
        uint32_t id;
    } names[] = {
        {L"Common AppData", 0x62ab5d82}, {L"AppData", 0x3eb685db}, {L"Local AppData", 0xf1b32785},
        {L"Personal", 0xfdd39ad0}, {L"Common Desktop", 0xc4aa340d}, {L"start menu", 0x625b53c3},
    };
    Com *manager = 0, *folder = 0;
    if (!start || !stop || !make)
        return 0;
    int started = start(0, 0) < 2, ok = !make(class, 0, 1, type, (void **)&manager) && manager;
    for (unsigned i = 0; ok && i < sizeof names / sizeof *names; ++i) {
        uint32_t id[4];
        id[0] = 0;
        ok = !((unsigned (__stdcall *)(Com *, const uint16_t *, Com **))manager->vt[7])(manager, names[i].name, &folder) &&
             !((unsigned (__stdcall *)(Com *, uint32_t *))folder->vt[3])(folder, id) && id[0] == names[i].id;
        if (folder)
            ((unsigned (__stdcall *)(Com *))folder->vt[2])(folder);
        folder = 0;
    }
    ok = ok && ((unsigned (__stdcall *)(Com *, const uint16_t *, Com **))manager->vt[7])(manager, L"ProgramData", &folder) >> 31;
    if (manager)
        ((unsigned (__stdcall *)(Com *))manager->vt[2])(manager);
    if (started)
        stop();
    return ok;
}

static int known_folder_test(void) {
    if (!folder_names_test() || !shell_directory_test() || !file_attributes_test() || !user_environment_test())
        return 0;
    static const uint32_t programs[] = {0x905e63b6, 0x494ec1bf, 0xb7659cb2, 0x1ad2d332};
    static const uint32_t unknown[4] = {0};
    static const uint32_t profiles[] = {0x0762d272, 0x4bb0c50a, 0x7d6982a3, 0x809b72cd};
    const uint16_t *expected = sizeof(uintptr_t) == 4 ? L"C:\\Program Files (x86)" : L"C:\\Program Files";
    uint16_t *one = 0, *two = 0;
    if (SHGetKnownFolderPath(programs, 0, 0, &one) || !one ||
        SHGetKnownFolderPath(programs, 0x4000, UINTPTR_MAX, &two) || !two || one == two)
        return 0;
    for (unsigned j = 0;; j++) {
        if (one[j] != expected[j] || two[j] != expected[j])
            return 0;
        if (!expected[j])
            break;
    }
    CoTaskMemFree(one);
    CoTaskMemFree(two);
    if (SHGetKnownFolderPath(profiles, 0, 0, &one) || !one)
        return 0;
    for (unsigned j = 0; j < sizeof L"C:\\Users" / 2; j++)
        if (one[j] != L"C:\\Users"[j])
            return 0;
    CoTaskMemFree(one);
    static const uint32_t common[][4] = {
        {0xa4115719, 0x491dd62e, 0x4be77caa, 0x67b0e38b}, // CommonStartMenu
        {0x0139d44e, 0x49f26afe, 0xaf3d9086, 0xb8ffe6ca}, // CommonPrograms
        {0xc4aa340d, 0x4863f20f, 0x7ef8efaf, 0x25bae6f2}, // PublicDesktop
        {0xed4824af, 0x45a8dce4, 0x79fce281, 0x34360865}, // PublicDocuments
        {0x1777f761, 0x4d8a68ad, 0xb730bd87, 0xdd33fa59}, // Favorites
        {0xb97d20bb, 0x4c97f46a, 0x365e10ba, 0x54084308}, // Startup
        {0x8983036c, 0x404b27c0, 0x2d10088f, 0x74fddc10}, // SendTo
        {0x4bd8d571, 0x48d36d19, 0x224297be, 0x430e0820}, // Music
        {0x18989b1d, 0x455b99b5, 0x7cab1c84, 0xfcdde474}, // Videos
        {0xc5abbf53, 0x4121e17f, 0x62860089, 0x73c9c26f}, // NetHood
        {0xa63293e8, 0x48db664e, 0x75df79a0, 0xf709059e}, // Templates
        {0x82a5ea35, 0x47c5d9cd, 0x5de12996, 0x6e4e712f}, // CommonStartup
        {0x9274bd8d, 0x41c3cfd1, 0x3fb15eb3, 0xf458a755}, // PrintHood
        {0x352481e8, 0x425133be, 0x076085ba, 0x9dcfedca}, // InternetCache
        {0x2b0f765d, 0x4171c0e9, 0xa6088e90, 0xf64fb811}, // Cookies
        {0xd9dc8a3b, 0x432eb784, 0x115a81a7, 0x6359a730}, // History
        {0x33e28130, 0x46764e1e, 0x39985a83, 0xbbc33b5c}, // Pictures
        {0xb94237e7, 0x434757ac, 0x8cb05191, 0xf7d1326c}, // CommonTemplates
        {0xd0384e7d, 0x4797bac3, 0xa2cb148f, 0xb592b329}, // CommonAdminTools
        {0x724ef170, 0x4fefa42d, 0x0eb6269f, 0x4fba6f84}, // AdminTools
        {0x3214fab5, 0x42989757, 0xa99261bb, 0xff44aade}, // PublicMusic
        {0xb6ebfb86, 0x413c6907, 0xc24ff79a, 0xc57cf0ab}, // PublicPictures
        {0x2400183a, 0x49fb6185, 0x394ad8a2, 0xa32b602a}, // PublicVideos
        {0x8ad10c31, 0x42962adb, 0x70e4f7a8, 0x72c93212}, // ResourceDir
        {0x9e52ab10, 0x49dff80d, 0x3043b8ac, 0x557868f5}, // CDBurning
        {0x374de290, 0x4565123f, 0xc4396491, 0x7b465e92}, // Downloads
        {0xdfdf76a2, 0x4d63c82a, 0x44566a90, 0x857345ac}, // Public
        {0x3d644c9b, 0x4f301fb8, 0x70f6459b, 0xc0795f23}, // PublicDownloads
        {0x4c5c32ff, 0x43b0bb9d, 0x722db4b5, 0xa4aa4ee5}, // SavedGames
        {0x56784854, 0x462bc6cb, 0xe3886981, 0x82b8ac50}, // Contacts
        {0xbfb9d5e0, 0x404cc6a9, 0x6daeb2b2, 0x6849afb6}, // Links
        {0x7d1d3a04, 0x4115debb, 0x292fcf95, 0xda2029da}, // SavedSearches
        {0x52a4f021, 0x48a97b75, 0x874b6b9f, 0x8fbc10a2}, // QuickLaunch
        {0xbcb5256f, 0x4cee79f6, 0x34dc25b7, 0x46fd02e4}, // ImplicitAppShortcuts
        {0x9e3995ab, 0x4f131f9c, 0xb24827b8, 0x74716c4b}, // UserPinned
        {0x5cd7aee2, 0x4a672219, 0x9c6c5db8, 0xcb6056e1}, // UserProgramFiles
        {0xbcbd3057, 0x4622ca5c, 0x56bc2db4, 0x16e50adb}, // UserProgramFilesCommon
    };
    for (unsigned j = 0; j < sizeof common / sizeof *common; ++j) {
        if (SHGetKnownFolderPath(common[j], 0, 0, &one) || !one || !*one)
            return 0;
        CoTaskMemFree(one);
    }
    return SHGetKnownFolderPath(unknown, 0, 0, &one) == 0x80070002 && !one &&
           SHGetKnownFolderPath(programs, 0, 123, &two) == 0x80070057 && !two;
}
