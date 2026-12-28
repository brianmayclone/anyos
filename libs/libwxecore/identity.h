// SPDX-License-Identifier: MIT
// Query only the local machine and the caller's effective anyOS user.
// Convert UTF-8 once the optional machine prefix is in place.
#pragma once
#ifdef _M_IX86
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
static u32 WxeLocalHostName(char *out, u32 cap) { return wxe_call(0x2ac, U(out), cap, 0, 0); }
static u32 WxeLocalUserName(char *out, u32 cap) { return wxe_call(0x2ab, U(out), cap, 0, 0); }
#else
#define WIN(name, bytes) EXPORT
typedef uint32_t u32;
typedef uint16_t u16;
typedef uint8_t u8;
__declspec(dllimport) int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
__declspec(dllimport) void SetLastError(u32);
__declspec(dllimport) u32 WxeLocalHostName(char *, u32);
__declspec(dllimport) u32 WxeLocalUserName(char *, u32);
#endif
static int identity_error(u32 code) {
    SetLastError(code);
    return 0;
}
static int identity_name(u16 *out, u32 *size, int user, int qualified) {
    if (!size)
        return identity_error(87);
    char bytes[514];
    u32 n = 0;
    // Only the kernel may mark an effective account as a directory identity.
    // The extension returns UPN, NUL and the configured NetBIOS domain.
    char directory[256];
    u32 length = user ? WxeLocalUserName(directory, 0x80000100u) : 0;
    u32 split = 0, at = 0;
    while (split < length && split < 256 && directory[split]) {
        if (directory[split] == '@') at = split;
        ++split;
    }
    if (length <= 256 && at && split + 1 < length) {
        if (qualified == 1) {
            for (u32 i = split + 1; i < length; ++i) bytes[n++] = directory[i];
            bytes[n++] = 92;
        }
        for (u32 i = 0; i < (qualified == 2 ? split : at); ++i) bytes[n++] = directory[i];
    } else if (qualified == 2) {
        return identity_error(1332);
    } else if (!user || qualified) {
        n = WxeLocalHostName(bytes, 256);
        if (!n || n > 256)
            return identity_error(1355);
        // The local computer component excludes the DNS suffix.
        for (u32 i = 0; i < n; i++) {
            if (bytes[i] == '.') {
                n = i;
                break;
            }
            if (bytes[i] >= 'a' && bytes[i] <= 'z')
                bytes[i] -= 32;
        }
        if (!n)
            return identity_error(1355);
        if (qualified)
            bytes[n++] = '\\';
    }
    if (user && (!n || bytes[n - 1] == 92)) {
        u32 count = WxeLocalUserName(bytes + n, 256);
        if (!count || count > 256)
            return identity_error(1332);
        n += count;
    }
    bytes[n] = 0;
    int units = MultiByteToWideChar(65001, 0, bytes, -1, NULL, 0);
    if (!units)
        return 0;
    if (!out || *size < (u32)units) {
        *size = units;
        return identity_error(qualified ? 234 : (user ? 122 : 111));
    }
    if (MultiByteToWideChar(65001, 0, bytes, -1, out, units) != units)
        return 0;
    *size = units - (!user || qualified);
    return 1;
}
#ifndef _M_IX86
__declspec(dllimport)
#endif
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int identity_ansi(char *out, u32 *size, int user) {
    if (!size)
        return identity_error(87);
    u16 name[257];
    u32 units = 257;
    if (!identity_name(name, &units, user, 0))
        return 0;
    int bytes = WideCharToMultiByte(0, 0, name, -1, NULL, 0, NULL, NULL);
    if (!bytes)
        return 0;
    if (!out || *size < (u32)bytes) {
        *size = bytes;
        return identity_error(user ? 122 : 111);
    }
    if (WideCharToMultiByte(0, 0, name, -1, out, bytes, NULL, NULL) != bytes)
        return 0;
    // GetUserName includes the NUL, GetComputerName excludes it.
    *size = bytes - !user;
    return 1;
}
// WXE has one machine name and no cluster alias. Physical formats 4..7
// therefore select the same fields as the corresponding logical names.
int WIN(GetComputerNameExW, 12) GetComputerNameExW(u32 format, u16 *out, u32 *size) {
    if (format > 7 || !size) return identity_error(87);
    format &= 3;
    if (!format) {
        u16 local[257];
        u32 n = 257;
        if (!identity_name(local, &n, 0, 0)) return 0;
        if (!out || *size <= n) {
            *size = n + 1;
            return identity_error(234);
        }
        for (u32 i = 0; i <= n; ++i) out[i] = local[i];
        *size = n;
        return 1;
    }
    char host[257];
    u32 length = WxeLocalHostName(host, 256);
    if (!length || length > 256) return identity_error(1355);
    host[length] = 0;
    u32 dot = 0;
    while (dot < length && host[dot] != '.') ++dot;
    if (format == 1) host[dot] = 0;
    // A standalone host can have an empty DNS suffix.
    const char *part = format == 2 ? host + dot + (dot < length) : host;
    int units = MultiByteToWideChar(65001, 0, part, -1, NULL, 0);
    if (!units) return 0;
    if (!out || *size < (u32)units) {
        *size = (u32)units;
        return identity_error(234);
    }
    if (!MultiByteToWideChar(65001, 0, part, -1, out, units)) return 0;
    *size = (u32)units - 1;
    return 1;
}
int WIN(GetComputerNameA, 8) GetComputerNameA(char *out, u32 *size) { return identity_ansi(out, size, 0); }
int WIN(GetUserNameA, 8) GetUserNameA(char *out, u32 *size) { return identity_ansi(out, size, 1); }
int WIN(GetComputerNameW, 8) GetComputerNameW(u16 *out, u32 *size) { return identity_name(out, size, 0, 0); }
int WIN(GetUserNameW, 8) GetUserNameW(u16 *out, u32 *size) { return identity_name(out, size, 1, 0); }
u8 WIN(GetUserNameExW, 12) GetUserNameExW(int format, u16 *out, u32 *size) {
    // A non-domain account has no principal name or AD attributes.
    if (format == 8) return identity_name(out, size, 1, 2);
    if (format != 2)
        return identity_error(1332);
    return identity_name(out, size, 1, 1);
}
u8 WIN(GetUserNameExA, 12) GetUserNameExA(int format, char *out, u32 *size) {
    u16 wide[514];
    u32 units = 514;
    if (!size) return identity_error(87);
    if (!GetUserNameExW(format, wide, &units)) return 0;
    int bytes = WideCharToMultiByte(0, 0, wide, -1, NULL, 0, NULL, NULL);
    if (!bytes) return 0;
    if (!out || *size < (u32)bytes) {
        *size = (u32)bytes;
        return identity_error(234);
    }
    if (!WideCharToMultiByte(0, 0, wide, -1, out, bytes, NULL, NULL)) return 0;
    *size = (u32)bytes - 1;
    return 1;
}
u8 WIN(GetComputerObjectNameW, 12) GetComputerObjectNameW(int format, u16 *out, u32 *size) {
    (void)out;
    if (!size || format < 1 || format > 14 || format == 4 || format == 5 || format == 11)
        return identity_error(87);
    // WXE currently exposes NetSetupUnjoined. The local host name is not
    // a directory computer account, even for NameSamCompatible.
    return identity_error(1351); // ERROR_CANT_ACCESS_DOMAIN_INFO
}
