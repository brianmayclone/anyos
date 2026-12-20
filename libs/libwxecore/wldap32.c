// SPDX-License-Identifier: MIT
// Win64 LDAP text helpers. Session and bind APIs are not implemented.
#include <stddef.h>

__declspec(dllimport) int MultiByteToWideChar(unsigned, unsigned, const char *, int, wchar_t *, int);
__declspec(dllimport) int WideCharToMultiByte(unsigned, unsigned, const wchar_t *, int, char *, int,
                                             const char *, int *);

int LdapUTF8ToUnicode(const char *src, int count, wchar_t *dest, int capacity) {
    return MultiByteToWideChar(65001, 0, src, count, dest, capacity);
}

int LdapUnicodeToUTF8(const wchar_t *src, int count, char *dest, int capacity) {
    return WideCharToMultiByte(65001, 0, src, count, dest, capacity, NULL, NULL);
}

typedef struct {
    unsigned code;
    const char *ansi;
    const wchar_t *wide;
} Status;

static const Status *description(unsigned code) {
#define ENTRY(value, text) {value, text, L##text}
    static const Status messages[] = {
        ENTRY(0, "Success"),
        ENTRY(1, "Operations error"),
        ENTRY(2, "Protocol error"),
        ENTRY(3, "Time limit exceeded"),
        ENTRY(4, "Size limit exceeded"),
        ENTRY(5, "Compare false"),
        ENTRY(6, "Compare true"),
        ENTRY(7, "Authentication method not supported"),
        ENTRY(8, "Stronger authentication required"),
        ENTRY(10, "Referral"),
        ENTRY(11, "Administrative limit exceeded"),
        ENTRY(12, "Unavailable critical extension"),
        ENTRY(13, "Confidentiality required"),
        ENTRY(14, "SASL bind in progress"),
        ENTRY(16, "No such attribute"),
        ENTRY(17, "Undefined attribute type"),
        ENTRY(18, "Inappropriate matching"),
        ENTRY(19, "Constraint violation"),
        ENTRY(20, "Attribute or value already exists"),
        ENTRY(21, "Invalid attribute syntax"),
        ENTRY(32, "No such object"),
        ENTRY(33, "Alias problem"),
        ENTRY(34, "Invalid DN syntax"),
        ENTRY(36, "Alias dereferencing problem"),
        ENTRY(48, "Inappropriate authentication"),
        ENTRY(49, "Invalid credentials"),
        ENTRY(50, "Insufficient access rights"),
        ENTRY(51, "Busy"),
        ENTRY(52, "Unavailable"),
        ENTRY(53, "Unwilling to perform"),
        ENTRY(54, "Loop detected"),
        ENTRY(64, "Naming violation"),
        ENTRY(65, "Object class violation"),
        ENTRY(66, "Operation not allowed on non-leaf"),
        ENTRY(67, "Operation not allowed on RDN"),
        ENTRY(68, "Entry already exists"),
        ENTRY(69, "Object class modifications prohibited"),
        ENTRY(71, "Operation affects multiple servers"),
        ENTRY(80, "Other error"),
        ENTRY(81, "Server unavailable"),
        ENTRY(82, "Local error"),
        ENTRY(83, "Encoding error"),
        ENTRY(84, "Decoding error"),
        ENTRY(85, "Timeout"),
        ENTRY(86, "Unknown authentication method"),
        ENTRY(87, "Filter error"),
        ENTRY(88, "Operation cancelled by user"),
        ENTRY(89, "Parameter error"),
        ENTRY(90, "Out of memory"),
        ENTRY(91, "Connection error"),
        ENTRY(92, "Operation not supported"),
        ENTRY(93, "Control not found"),
        ENTRY(94, "No results returned"),
        ENTRY(95, "More results to return"),
        ENTRY(96, "Client loop"),
        ENTRY(97, "Referral limit exceeded"),
    };
    static const Status unknown = ENTRY(~0u, "Unknown LDAP error");
#undef ENTRY
    for (size_t i = 0; i < sizeof messages / sizeof *messages; ++i)
        if (messages[i].code == code)
            return &messages[i];
    return &unknown;
}

const char *ldap_err2stringA(unsigned code) { return description(code)->ansi; }
const wchar_t *ldap_err2stringW(unsigned code) { return description(code)->wide; }
