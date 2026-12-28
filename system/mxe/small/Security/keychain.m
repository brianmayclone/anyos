// Passwords of a program. Those of installed programs with windows are kept in
// the anyOS keyring, see kept.h, all others until the program ends.
#import <Foundation/Foundation.h>
#import "kept.h"
#include <stdlib.h>
#include <string.h>
#define KEY(k, v) const CFStringRef k = CFSTR(v);
KEY(kSecClass, "class") KEY(kSecClassGenericPassword, "genp") KEY(kSecClassInternetPassword, "inet") KEY(kSecClassKey, "keys") KEY(kSecClassCertificate, "cert") KEY(kSecClassIdentity, "idnt") KEY(kSecAttrAccount, "acct") KEY(kSecAttrService, "svce") KEY(kSecAttrServer, "srvr") KEY(kSecAttrLabel, "labl") KEY(kSecAttrComment, "icmt") KEY(kSecAttrDescription, "desc") KEY(kSecAttrGeneric, "gena") KEY(kSecAttrAccessGroup, "agrp") KEY(kSecAttrAccessible, "pdmn") KEY(kSecAttrSynchronizable, "sync") KEY(kSecAttrCreationDate, "cdat") KEY(kSecAttrModificationDate, "mdat") KEY(kSecAttrPort, "port") KEY(kSecAttrProtocol, "ptcl") KEY(kSecAttrPath, "path")
KEY(kSecAttrAccessibleWhenUnlocked, "ak") KEY(kSecAttrAccessibleAfterFirstUnlock, "ck") KEY(kSecAttrAccessibleWhenUnlockedThisDeviceOnly, "aku") KEY(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, "cku") KEY(kSecValueData, "v_Data") KEY(kSecValueRef, "v_Ref") KEY(kSecReturnData, "r_Data") KEY(kSecReturnAttributes, "r_Attributes") KEY(kSecReturnRef, "r_Ref") KEY(kSecReturnPersistentRef, "r_PersistentRef") KEY(kSecMatchLimit, "m_Limit") KEY(kSecMatchLimitOne, "m_LimitOne") KEY(kSecMatchLimitAll, "m_LimitAll") KEY(kSecMatchCaseInsensitive, "m_CaseInsensitive") KEY(kSecUseDataProtectionKeychain, "nleg")
enum { MISSING = -25300, THERE = -25299, NOT_AVAILABLE = -25291, WRONG = -50 };
static NSMutableArray *items(void) { static NSMutableArray *a; static dispatch_once_t once; dispatch_once(&once, ^{ a = [[NSMutableArray alloc] init]; }); return a; }
// Call it inside of `@synchronized(items())`.
static BOOL all_here;
static void recall(void) { all_here = kept_load(items()); }
// Nothing was found. A program takes "missing" for the permission to make a new
// one, so it only hears that if no password is left out.
static OSStatus missing(void) { return all_here ? MISSING : NOT_AVAILABLE; }
static BOOL wish(NSString *k) { return [k hasPrefix:@"r_"] || [k hasPrefix:@"m_"] || [k isEqual:@"nleg"] || [k isEqual:@"v_Data"]; }
static NSArray *found(NSDictionary *q) { recall(); NSMutableArray *a = [NSMutableArray array]; for (NSDictionary *d in items()) { BOOL same = YES; for (NSString *k in q) if (!wish(k) && ![[d objectForKey:k] isEqual:[q objectForKey:k]]) { same = NO; break; } if (same) [a addObject:d]; } return a; }
static NSDictionary *place(NSDictionary *d) { NSMutableDictionary *p = [NSMutableDictionary dictionary]; for (NSString *k in [NSArray arrayWithObjects:@"class", @"acct", @"svce", @"srvr", @"port", @"path", nil]) if ([d objectForKey:k]) [p setObject:[d objectForKey:k] forKey:k]; return p; }
static id answer(NSDictionary *d, NSDictionary *q) { BOOL data = [[q objectForKey:@"r_Data"] boolValue], all = [[q objectForKey:@"r_Attributes"] boolValue]; if (all) { NSMutableDictionary *m = [NSMutableDictionary dictionaryWithDictionary:d]; if (!data) [m removeObjectForKey:@"v_Data"]; [m removeObjectForKey:kept_number]; return m; } return data ? [d objectForKey:@"v_Data"] : nil; }
OSStatus SecItemAdd(CFDictionaryRef q, CFTypeRef *out) { NSDictionary *d = (id)q; if (![d objectForKey:@"class"]) return WRONG; @synchronized(items()) { if ([found(place(d)) count]) return THERE; if (!all_here) return NOT_AVAILABLE; NSMutableDictionary *m = [NSMutableDictionary dictionary]; for (NSString *k in d) if (!wish(k) || [k isEqual:@"v_Data"]) [m setObject:[d objectForKey:k] forKey:k]; if (!kept_store(m)) return NOT_AVAILABLE; [items() addObject:m]; if (out) *out = [answer(m, d) retain]; } return 0; }
OSStatus SecItemCopyMatching(CFDictionaryRef q, CFTypeRef *out) { NSDictionary *d = (id)q; if (out) *out = NULL; @synchronized(items()) { NSArray *a = found(d); if (![a count]) return missing(); if (!out) return 0; id limit = [d objectForKey:@"m_Limit"]; if ([limit isEqual:@"m_LimitAll"] || ([limit isKindOfClass:[NSNumber class]] && [limit integerValue] > 1)) { if (!all_here) return NOT_AVAILABLE; NSMutableArray *all = [NSMutableArray array]; for (NSDictionary *i in a) { id v = answer(i, d); if (v) [all addObject:v]; } *out = [all retain]; } else *out = [answer([a objectAtIndex:0], d) retain]; } return 0; }
OSStatus SecItemUpdate(CFDictionaryRef q, CFDictionaryRef n) { @synchronized(items()) { NSArray *a = found((id)q); for (NSMutableDictionary *d in a) { NSMutableDictionary *m = [[d mutableCopy] autorelease]; [m addEntriesFromDictionary:(id)n]; if (!kept_store(m)) return NOT_AVAILABLE; [d setDictionary:m]; } return [a count] ? 0 : missing(); } }
OSStatus SecItemDelete(CFDictionaryRef q) { @synchronized(items()) { NSArray *a = found((id)q); for (id d in a) { if (!kept_delete(d)) return NOT_AVAILABLE; [items() removeObjectIdenticalTo:d]; } return [a count] ? 0 : missing(); } }

// ---- The interface before SecItem

// Protocols and kinds of login are four letters there, and texts in SecItem.
static NSString *letters(uint32_t code) {
    const char c[] = {(char)(code >> 24), (char)(code >> 16), (char)(code >> 8), (char)code, 0};
    return code ? [NSString stringWithUTF8String:c] : nil;
}
static NSString *words(uint32_t n, const char *s) {
    return s ? [[[NSString alloc] initWithBytes:s length:n encoding:NSUTF8StringEncoding] autorelease] : nil;
}
static NSMutableDictionary *internet(uint32_t servers, const char *server, uint32_t domains, const char *domain, uint32_t accounts, const char *account,
                                     uint32_t paths, const char *path, uint16_t port, uint32_t protocol, uint32_t kind) {
    NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObject:@"inet" forKey:@"class"];
    [d setValue:words(servers, server) forKey:@"srvr"];
    if (domains) [d setValue:words(domains, domain) forKey:@"sdmn"];
    [d setValue:words(accounts, account) forKey:@"acct"];
    if (paths) [d setValue:words(paths, path) forKey:@"path"];
    if (port) [d setObject:[NSNumber numberWithInt:port] forKey:@"port"];
    [d setValue:letters(protocol) forKey:@"ptcl"];
    [d setValue:letters(kind) forKey:@"atyp"];
    return d;
}
static NSMutableDictionary *generic(uint32_t services, const char *service, uint32_t accounts, const char *account) {
    NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObject:@"genp" forKey:@"class"];
    [d setValue:words(services, service) forKey:@"svce"];
    [d setValue:words(accounts, account) forKey:@"acct"];
    return d;
}
static OSStatus keep(NSMutableDictionary *d, uint32_t n, const void *secret, CFTypeRef *item) {
    if (n && !secret) return WRONG;
    [d setObject:[NSData dataWithBytes:secret length:n] forKey:@"v_Data"];
    @synchronized(items()) {
        if ([found(place(d)) count]) return THERE;
        if (!all_here || !kept_store(d)) return NOT_AVAILABLE;
        [items() addObject:d];
        if (item) *item = [d retain];
    }
    return 0;
}
static OSStatus look(NSDictionary *q, uint32_t *n, void **secret, CFTypeRef *item) {
    if (item) *item = NULL;
    @synchronized(items()) {
        NSDictionary *d = [found(q) firstObject];
        if (!d) return missing();
        NSData *data = [d objectForKey:@"v_Data"];
        if (n) *n = (uint32_t)[data length];
        if (secret) {
            *secret = malloc([data length] + 1);
            memcpy(*secret, [data bytes], [data length]);
        }
        if (item) *item = [d retain];
    }
    return 0;
}

OSStatus SecKeychainAddInternetPassword(CFTypeRef k, uint32_t servers, const char *server, uint32_t domains, const char *domain, uint32_t accounts, const char *account,
                                        uint32_t paths, const char *path, uint16_t port, uint32_t protocol, uint32_t kind, uint32_t n, const void *secret, CFTypeRef *item) {
    return keep(internet(servers, server, domains, domain, accounts, account, paths, path, port, protocol, kind), n, secret, item);
}
OSStatus SecKeychainFindInternetPassword(CFTypeRef k, uint32_t servers, const char *server, uint32_t domains, const char *domain, uint32_t accounts, const char *account,
                                         uint32_t paths, const char *path, uint16_t port, uint32_t protocol, uint32_t kind, uint32_t *n, void **secret, CFTypeRef *item) {
    return look(internet(servers, server, domains, domain, accounts, account, paths, path, port, protocol, kind), n, secret, item);
}
OSStatus SecKeychainAddGenericPassword(CFTypeRef k, uint32_t services, const char *service, uint32_t accounts, const char *account, uint32_t n, const void *secret, CFTypeRef *item) {
    return keep(generic(services, service, accounts, account), n, secret, item);
}
OSStatus SecKeychainFindGenericPassword(CFTypeRef k, uint32_t services, const char *service, uint32_t accounts, const char *account, uint32_t *n, void **secret, CFTypeRef *item) {
    return look(generic(services, service, accounts, account), n, secret, item);
}
OSStatus SecKeychainItemModifyContent(CFTypeRef item, const void *attributes, uint32_t n, const void *secret) {
    if (!item) return WRONG;
    @synchronized(items()) {
        NSMutableDictionary *d = (NSMutableDictionary *)item;
        id before = [[[d objectForKey:@"v_Data"] retain] autorelease];
        if (secret) [d setObject:[NSData dataWithBytes:secret length:n] forKey:@"v_Data"];
        // An item that was deleted meanwhile stays so.
        if (secret && [items() indexOfObjectIdenticalTo:d] != NSNotFound && !kept_store(d)) { [d setValue:before forKey:@"v_Data"]; return NOT_AVAILABLE; }
    }
    return 0;
}
OSStatus SecKeychainItemModifyAttributesAndData(CFTypeRef item, const void *attributes, uint32_t n, const void *secret) { return SecKeychainItemModifyContent(item, attributes, n, secret); }
OSStatus SecKeychainItemDelete(CFTypeRef item) {
    if (!item) return WRONG;
    @synchronized(items()) { if ([items() indexOfObjectIdenticalTo:(id)item] != NSNotFound && !kept_delete((id)item)) return NOT_AVAILABLE; [items() removeObjectIdenticalTo:(id)item]; }
    return 0;
}

// What a program asks for by four letters, which are also the names in SecItem.
typedef struct { uint32_t tag, length; void *data; } Attribute;
typedef struct { uint32_t count; Attribute *all; } Attributes;
OSStatus SecKeychainItemCopyContent(CFTypeRef item, uint32_t *class, Attributes *wanted, uint32_t *n, void **secret) {
    if (!item) return WRONG;
    @synchronized(items()) {
        NSDictionary *d = (NSDictionary *)item;
        const char *c = [[d objectForKey:@"class"] UTF8String];
        if (class) *class = c && strlen(c) == 4 ? (uint32_t)c[0] << 24 | (uint32_t)c[1] << 16 | (uint32_t)c[2] << 8 | (uint32_t)c[3] : 0;
        for (uint32_t i = 0; wanted && i < wanted->count; i++) {
            Attribute *a = wanted->all + i;
            id v = [d objectForKey:letters(a->tag)];
            NSData *text = [v isKindOfClass:[NSString class]] ? [v dataUsingEncoding:NSUTF8StringEncoding] : nil;
            a->length = (uint32_t)[text length];
            a->data = NULL;
            if (text) { a->data = malloc([text length] + 1); memcpy(a->data, [text bytes], [text length]); }
        }
        NSData *data = [d objectForKey:@"v_Data"];
        if (n) *n = (uint32_t)[data length];
        if (secret) { *secret = malloc([data length] + 1); memcpy(*secret, [data bytes], [data length]); }
    }
    return 0;
}
OSStatus SecKeychainItemFreeContent(Attributes *wanted, void *secret) {
    for (uint32_t i = 0; wanted && i < wanted->count; i++) { free(wanted->all[i].data); wanted->all[i].data = NULL; }
    free(secret);
    return 0;
}

// The same with a list of wanted attributes, which belongs to the caller afterwards.
typedef struct { uint32_t count; uint32_t *tag, *format; } Wanted;
OSStatus SecKeychainItemFreeAttributesAndData(Attributes *all, void *secret) {
    SecKeychainItemFreeContent(all, secret);
    if (all) { free(all->all); free(all); }
    return 0;
}
OSStatus SecKeychainItemCopyAttributesAndData(CFTypeRef item, Wanted *info, uint32_t *class, Attributes **out, uint32_t *n, void **secret) {
    if (!item) return WRONG;
    Attributes *all = NULL;
    if (out) {
        all = calloc(1, sizeof *all);
        all->count = info ? info->count : 0;
        all->all = calloc(all->count + 1, sizeof *all->all);
        for (uint32_t i = 0; i < all->count; i++) all->all[i].tag = info->tag[i];
        *out = all;
    }
    return SecKeychainItemCopyContent(item, class, all, n, secret);
}
