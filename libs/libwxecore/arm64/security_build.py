# SPDX-License-Identifier: MIT
"""Compile PE32+ identity, registry and strong random support for Windows ARM64."""
import re
import bcrypt_build

services = dict(WxeService=0x2c2, WxeNamedPrincipal=0x310, WxeCurrentPrincipal=0x2aa, WxeRandomStrong=0x2af, WxeRegistryStore=0x336,
                WxeLocalUserName=0x2ab, WxeRestrict=0x31d, WxeProcessDetail=0x2dd)

TOKEN = ('SetEntriesInAclA SetEntriesInAclW GetNamedSecurityInfoW InitializeSecurityDescriptor SetSecurityDescriptorDacl '
         'GetSecurityDescriptorSacl SetSecurityDescriptorSacl '
         'GetUserProfileDirectoryW LookupAccountSidA LookupAccountSidW '
         'CreateRestrictedToken IsTokenRestricted CreateProcessAsUserW '
         'OpenProcessToken GetTokenInformation CheckTokenMembership IsValidSid GetLengthSid '
         'GetSidSubAuthority GetSidSubAuthorityCount EqualSid CreateWellKnownSid IsWellKnownSid '
         'GetSidLengthRequired CopySid InitializeSid AllocateAndInitializeSid FreeSid')
RANDOM = 'SystemFunction036 ProcessPrng'


def section(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin)]


def registry_support(src):
    # Reuse the PE32+ slot table (including generation checks), canonical
    # encoding, and the kernel hive protocol. App hives, transaction handles
    # and directory watches are not part of this persistent-key subset.
    registry = (src / 'registry.c').read_text()
    store = (src / 'registry_store.h').read_text()
    handles = section(registry, 'static int principal(', 'static void tell_change(')
    handles = handles.replace('static void app_count(const Unit *path, int change);', '')
    handles = handles.replace('app_count(key->path, 1);', '')
    close = section(registry, 'static long close_key(', '    close_cursors(h, NULL, 0);')
    return '\n'.join((
        section(registry, 'enum {\n    MISSING', '// UNICODE_STRING and OBJECT_ATTRIBUTES'),
        handles, 'static void close_cursors(Handle, const Unit *, int);', close, '    close_cursors(h, NULL, 0); return 0;\n}',
        section(registry, 'static int equal(', '#include "registry_app.h"'),
        section(registry, 'static int append(', 'static int directory('),
        section(registry, 'static void control_set(', '// Both views share'),
        section(registry, 'static int value_filter(', '// No path to a value'),
        section(store, 'enum { STORE_FIND', '// ---- The calls'),
        '#include "registry_volatile.h"',
        section(registry, 'static int staging_file(', '#include "registry_security.h"'),
        # Use the same RAM-hive record format and atomic replace as PE32+.
        'static int volatile_put(const Key *key, unsigned kind, const void *data, unsigned n) {',
        '    int err;',
        section(registry, '    Unit temp[260];', '\n}').replace('&key, temp', 'key, temp').replace('key.path', 'key->path'),
        '}',
        'static int volatile_get(const Key *key, unsigned *type, void *data, unsigned *bytes) {',
        '    int err = 0;',
        section(registry, '    Handle file = CreateFileW(key.path, 0x80000000u', '\n}').replace('key.path', 'key->path'),
        '}',
        section(registry, 'static int directory(', '// HKLM').replace(' || in_app(path)', ''),
    )).replace('"pause"', '"yield"')


def build(work, src, cc, run, thunks, dll, registry):
    shared = src / 'win32'
    arm = src / 'arm64'
    temp = work / 'security'
    temp.mkdir()
    version = re.search(r'clang version (\d+)', run('clang', '--version'))[1]

    def select(unit, names, source):
        # Drop unrelated PE exports before instruction selection.
        path = temp / (unit + '.c')
        path.write_text(source)
        run(*cc, '-I', temp, '-I', shared, '-I', src.parent.parent / 'third_party/bearssl/inc',
            '-emit-llvm', '-D__declspec(x)=WXE_##x', '-DWXE_dllexport=',
            '-DWXE_dllimport=__attribute__((dllimport))', '-DWXE_noreturn=__attribute__((noreturn))',
            path, '-o', temp / 'all.bc')
        run('opt-' + version, '-passes=internalize,globaldce',
            '-internalize-public-api-list=' + ','.join(names.split()),
            temp / 'all.bc', '-o', temp / 'selected.bc')
        run(*cc, temp / 'selected.bc', '-o', work / (unit + '.obj'))

    def adapt(name):
        return ((shared / name).read_text().replace('movq %%gs:0x30, %0', 'mov %0, x18')
                .replace('movq %%gs:0x60, %0', 'ldr %0, [x18, #0x60]').replace('"pause"', '"yield"'))

    (temp / 'session.h').write_text(adapt('session.h'))
    table = section(adapt('schannel.c'), 'typedef U (*operation)(void);', '#define TABLE(')
    (work / 'sspi_table.h').write_text(table)
    run(*cc, '-I', work, arm / 'security_interface.c', '-o', work / 'sspi.obj')
    dll('secur32', 'sspi', '', ['kernel32', 'ntdll'])
    events = 'RegisterEventSourceW RegisterEventSourceA DeregisterEventSource ReportEventW ReportEventA'
    select('events', events, adapt('event_log.c'))
    etw = 'EventRegister EventSetInformation EventUnregister'
    select('etw', etw, adapt('events.c'))
    token = adapt('token.c').replace('#ifdef _M_X64', '#ifdef _WIN64')
    # There is no ARM64 RPC server runtime. Keep TEB impersonation state
    # and the kernel's process and thread restrictions as in token.c.
    token = token.replace(section(token, '    if (wxe_rpc_thread_identity(out)) {',
                                  '    *level = *thread_level()'), '')
    token += '''
__declspec(dllimport) int WxeProcessDetail(uintptr_t, unsigned, unsigned *);
int wxe_process_owner(uintptr_t h, unsigned *out) { return WxeProcessDetail(h, 3, out); }
'''
    # Named registry ACLs require the registry's private key handles.
    # Limit this entry point to files, retaining the caller and mode checks
    # performed by the native WXE ownership service.
    token = token.replace('if (key_object(type)) return named_key_descriptor(name, type, info, owner, group, dacl, descriptor);',
                          'if (key_object(type)) return 50;')
    files = adapt('file_security.c').replace(
        ' || (wxe_rpc_thread_identity(&caller) && caller != process && !wxe_thread_only_names())', '')
    select('file-security', 'wxe_file_descriptor', files)
    select('sid-text', 'ConvertSidToStringSidA ConvertSidToStringSidW', adapt('sddl.c'))
    # Validate same-user primary tokens in the DLL that owns their handles.
    # Kernel32 owns the startup structures and environment conversion.
    token += '''
typedef void Startup;
typedef void Result;
DISPATCH_IMPORT int WxeCreateProcessWithLimits(
    const void *, void *, void *, void *, int, u32, void *, const void *,
    Startup *, Result *, int, const uint64_t *);
'''
    token += section(adapt('children.c'), 'int WIN(CreateProcessAsUserW,', '#ifdef _WIN64').replace(
        'return spawn(', 'return WxeCreateProcessWithLimits(')
    select('security-token', TOKEN + ' close_token wxe_token_flags', token)
    # Query the guest service database using the shared access checks.
    # No service creation, controller or registration entry points.
    database = (src / 'services.c').read_text()
    ansi = adapt('system64.c')
    scm = 'OpenSCManagerA OpenSCManagerW OpenServiceA OpenServiceW QueryServiceStatusEx CloseServiceHandle'
    query = '\n'.join((
        database[:database.index('int WIN(QueryServiceStatus,')],
        section(database, 'DISPATCH_IMPORT Handle __stdcall GetProcessHeap', '// Stage the complete reply'),
        section(adapt('service_config.h'), 'enum { READ_CONTROL', 'int WIN(SetServiceObjectSecurity'),
        'DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);',
        section(ansi, 'static const u16 *wide(', '// Services, privileges'),
        section(ansi, 'EXPORT uintptr_t OpenSCManagerA(', 'EXPORT int StartServiceA('),
    )).replace('"win32/', '"').replace('extern u16 wxe_uppercase(u16);',
        'DISPATCH_IMPORT u16 RtlUpcaseUnicodeChar(u16);\n#define wxe_uppercase RtlUpcaseUnicodeChar')
    query = query.replace('long __stdcall Reg', 'DISPATCH_IMPORT long __stdcall Reg')
    select('service-query', scm, query.replace('EXPORT uintptr_t', 'uintptr_t'))
    select('security-random', RANDOM, adapt('random.c'))
    (temp / 'string.h').write_text((src.parent / 'libc64/include/string.h').read_text())
    # Legacy random providers use the same kernel-backed SystemFunction036
    # as CNG. Keep the provider table and its handles inside advapi32.
    capi = 'CryptAcquireContextA CryptAcquireContextW CryptReleaseContext CryptGenRandom'
    provider = adapt('capi.h').split('// RSA. BearSSL')[0]
    select('providers', capi, bcrypt_build.portable(adapt('bcrypt.c')) + '\n' + provider)
    # All three public libraries share the handle table in kernel32.
    thunks(work, 'reg_aliases', registry, local='Adv_')
    aliases = ' '.join(f'{name}=Adv_{name}' for name in registry)
    thunks(work, 'user_name', ['GetUserNameW'], local='Adv_')
    aliases += ' GetUserNameW=Adv_GetUserNameW ConvertSidToStringSidA ConvertSidToStringSidW'
    dll('advapi32', 'reg_aliases user_name file-security sid-text security-token service-query security-random events etw providers',
        aliases + ' ' + scm + ' ' + TOKEN + ' WxeCloseToken=close_token WxeTokenFlags=wxe_token_flags ' + RANDOM + ' ' + events + ' ' + etw + ' ' + capi, ['kernel32', 'ntdll', 'secur32'])
    # The token handle table belongs to advapi32.
    thunks(work, 'profile', ['GetUserProfileDirectoryW'], local='Profile_')
    dll('userenv', 'profile', 'GetUserProfileDirectoryW=Profile_GetUserProfileDirectoryW', ['advapi32'])
    bcrypt_build.build(work, src, cc, run, dll, select, adapt("bcrypt.c"))
    thunks(work, 'prng', ['ProcessPrng'], local='Prng_')
    dll('bcryptprimitives', 'prng', 'ProcessPrng=Prng_ProcessPrng', ['advapi32'])


def build_registry(work, src, cc, run):
    shared = src / 'win32'
    arm = src / 'arm64'
    temp = work
    (temp / 'security_shared.h').write_text(registry_support(src))
    registry = (src / 'registry.c').read_text()
    api = (shared / 'registry_api.h').read_text()
    (temp / 'registry_lists.h').write_text(registry_lists(src))
    (temp / 'security_values.h').write_text('\n'.join((
        section(api, 'long API(RegGetValueW,', 'long API(RegQueryInfoKeyW,'),
        section(registry, 'OS int MultiByteToWideChar(', 'long API(RegSetValueExA,'),
        section(registry, 'long API(RegSetValueExA,', '#include "registry_hive.h"'),
    )))
    run(*cc, '-I', temp, '-I', arm, arm / 'security.c', '-o', work / 'security.obj')


def registry_lists(src):
    """Use the shared inventory, cursor cache and tree walk on persistent hives."""
    reg = (src / 'registry.c').read_text()
    store = (src / 'registry_store.h').read_text()
    api = (src / 'win32/registry_api.h').read_text()
    walk = section(reg, 'static int remove_contents(Key *key, int tree, int keep, int can_set) {',
                   'static long delete_subkey(')
    # Keep volatile shadow traversal. Neither backend needs list files.
    walk = walk.replace(section(walk, '        Unit list[MAX_PATH_UNITS];', '        if (!key_rmdir'), '')
    walk = walk.replace('value_path(key, pick.name, ACCESS_SET)', 'append_value(key, pick.name)')
    remove = section(reg, 'static long delete_subkey(', 'long API(RegDeleteKeyW,')
    remove = remove.replace('    h = redirected(h);', '')
    # Single key deletion already uses STORE_REMOVE directly on ARM64.
    remove = remove.replace(section(remove, '        if (!tree) {', '        err = lookup(sub,'), '')
    return '\n'.join((
        'typedef struct FindData FindData;',
        section(reg, 'struct FindData {', 'static int app_next('),
        section(store, 'enum { LIST_KEYS', 'static int store_search('),
        section(reg, 'typedef struct {\n    unsigned subkeys, longest_key', '#include "appv_registry.h"'),
        section(reg, 'static int add_entry(', '// Start a pass'),
        '#include "registry_scan.h"',
        section(reg, 'static int scan(const Key *key,', 'static int inventory(const Key *key,'),
        '#include "registry_inventory.h"',
        section(reg, '// Programs list a key with index', '// Create a file for a value'),
        section(api, '// A list is read entry by entry.', 'long API(RegEnumValueW,'),
        '#include "registry_queries.h"',
        section(reg, 'long API(RegQueryInfoKeyA,', 'static int value_filter('),
        walk, remove, section(reg, 'long API(RegDeleteTreeW,', 'static int delete_value('),
    )).replace('"pause"', '"yield"')
