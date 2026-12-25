// Passwords, with SecItem and with the functions before it.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>
extern const CFStringRef kSecClass, kSecClassInternetPassword, kSecAttrServer, kSecAttrAccount, kSecAttrProtocol, kSecValueData, kSecReturnData;
OSStatus SecItemAdd(CFDictionaryRef, CFTypeRef *);
OSStatus SecItemCopyMatching(CFDictionaryRef, CFTypeRef *);
OSStatus SecItemDelete(CFDictionaryRef);
OSStatus SecKeychainAddInternetPassword(CFTypeRef, UInt32, const char *, UInt32, const char *, UInt32, const char *, UInt32, const char *, UInt16, UInt32, UInt32, UInt32, const void *, CFTypeRef *);
OSStatus SecKeychainFindInternetPassword(CFTypeRef, UInt32, const char *, UInt32, const char *, UInt32, const char *, UInt32, const char *, UInt16, UInt32, UInt32, UInt32 *, void **, CFTypeRef *);
OSStatus SecKeychainAddGenericPassword(CFTypeRef, UInt32, const char *, UInt32, const char *, UInt32, const void *, CFTypeRef *);
OSStatus SecKeychainFindGenericPassword(CFTypeRef, UInt32, const char *, UInt32, const char *, UInt32 *, void **, CFTypeRef *);
OSStatus SecKeychainItemModifyContent(CFTypeRef, const void *, UInt32, const void *);
OSStatus SecKeychainItemCopyContent(CFTypeRef, UInt32 *, void *, UInt32 *, void **);
OSStatus SecKeychainItemDelete(CFTypeRef);
OSStatus SecKeychainItemFreeContent(void *, void *);
enum { MISSING = -25300, THERE = -25299 };
static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("keychain: line %d: %s\n", __LINE__, #c); } } while (0)
#define FTP 'ftp '

int main(void) { @autoreleasepool {
    UInt32 n = 0; void *secret = NULL; CFTypeRef item = NULL;
    CHECK(SecKeychainFindInternetPassword(NULL, 4, "host", 0, NULL, 4, "user", 0, NULL, 21, FTP, 0, &n, &secret, &item) == MISSING && !item);
    CHECK(SecKeychainAddInternetPassword(NULL, 4, "host", 0, NULL, 4, "user", 0, NULL, 21, FTP, 0, 3, "abc", NULL) == 0);
    CHECK(SecKeychainAddInternetPassword(NULL, 4, "host", 0, NULL, 4, "user", 0, NULL, 21, FTP, 0, 3, "abc", NULL) == THERE);
    CHECK(SecKeychainFindInternetPassword(NULL, 4, "host", 0, NULL, 4, "user", 0, NULL, 0, 0, 0, &n, &secret, &item) == 0 && n == 3 && !memcmp(secret, "abc", 3) && item);
    CHECK(SecKeychainItemFreeContent(NULL, secret) == 0);
    CHECK(SecKeychainItemModifyContent(item, NULL, 5, "other") == 0);
    struct { UInt32 tag, length; void *data; } asked[] = {{'acct', 0, NULL}, {'none', 9, NULL}}; struct { UInt32 count; void *all; } list = {2, asked}; UInt32 size = 0, kind = 0; void *text = NULL;
    CHECK(SecKeychainItemCopyContent(item, &kind, &list, &size, &text) == 0 && size == 5 && !memcmp(text, "other", 5) && (kind == 'genp' || kind == 'inet') && asked[0].length > 0 && asked[0].data && !asked[1].length && !asked[1].data);
    CHECK(SecKeychainItemFreeContent(&list, text) == 0 && !asked[0].data);

    // Both see the same passwords.
    NSDictionary *q = @{(__bridge id)kSecClass: (__bridge id)kSecClassInternetPassword, (__bridge id)kSecAttrServer: @"host", (__bridge id)kSecAttrProtocol: @"ftp ", (__bridge id)kSecReturnData: @YES};
    CFTypeRef data = NULL;
    CHECK(SecItemCopyMatching((__bridge CFDictionaryRef)q, &data) == 0 && [(__bridge NSData *)data isEqual:[@"other" dataUsingEncoding:NSUTF8StringEncoding]]);
    if (data) CFRelease(data);
    CHECK(SecKeychainItemDelete(item) == 0);
    CFRelease(item);
    CHECK(SecItemCopyMatching((__bridge CFDictionaryRef)q, NULL) == MISSING);

    NSDictionary *a = @{(__bridge id)kSecClass: (__bridge id)kSecClassInternetPassword, (__bridge id)kSecAttrServer: @"two", (__bridge id)kSecAttrAccount: @"me", (__bridge id)kSecValueData: [NSData dataWithBytes:"x" length:1]};
    CHECK(SecItemAdd((__bridge CFDictionaryRef)a, NULL) == 0);
    CHECK(SecKeychainFindInternetPassword(NULL, 3, "two", 0, NULL, 2, "me", 0, NULL, 0, 0, 0, &n, NULL, NULL) == 0 && n == 1);
    CHECK(SecItemDelete((__bridge CFDictionaryRef)a) == 0 && SecItemDelete((__bridge CFDictionaryRef)a) == MISSING);

    CHECK(SecKeychainAddGenericPassword(NULL, 3, "app", 2, "me", 0, "", &item) == 0);
    CHECK(SecKeychainFindGenericPassword(NULL, 3, "app", 2, "me", &n, &secret, NULL) == 0 && n == 0 && secret);
    SecKeychainItemFreeContent(NULL, secret);
    CHECK(SecKeychainFindGenericPassword(NULL, 3, "app", 3, "you", &n, NULL, NULL) == MISSING);
    CFRelease(item);
    printf("keychain: %d checks, %d failures\n", checks, failures);
    return failures != 0;
} }
