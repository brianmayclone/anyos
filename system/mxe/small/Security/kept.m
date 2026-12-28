// Every password is a record of its own in the keyring: a property list with
// the attributes. `bin/mxe/src/secrets.rs` decides which programs have records.
#import "kept.h"
#include <dlfcn.h>
#include <stdlib.h>
#include <string.h>
enum { LIST, LOAD, STORE, DELETE };
enum { DONE = 1, FAILED, NOT_KEPT };
enum { LARGEST = 16384 };
NSString *const kept_number = @"mxe.record";
static BOOL loaded, keeps;

// AppKit has the connection to the desktop. 0 means that there is none.
static int ask(int what, uint32_t *number, NSData *in, NSData **out) {
    int (*secret)(int, uint32_t *, const void *, size_t, void **, size_t *) = dlsym(RTLD_DEFAULT, "MXESecret");
    if (!secret) return 0;
    void *data = NULL;
    size_t n = 0;
    int state = secret(what, number, [in bytes], [in length], &data, &n);
    if (out) *out = data ? [NSData dataWithBytes:data length:n] : nil;
    if (data) { memset_s(data, n, 0, n); free(data); }
    return state;
}

// The item of a record. nil if it cannot be read. `gone` if it never will be:
// another instance of the program has removed it, or it is damaged.
static NSMutableDictionary *read_record(uint32_t number, BOOL *gone) {
    uint32_t n = number;
    NSData *data = nil;
    if (ask(LOAD, &n, nil, &data) != DONE) return nil;
    if (!n) { *gone = YES; return nil; }
    NSMutableDictionary *d = [NSPropertyListSerialization propertyListWithData:data options:NSPropertyListMutableContainers format:NULL error:NULL];
    if (![d isKindOfClass:[NSMutableDictionary class]] || ![d objectForKey:@"class"]) { *gone = YES; return nil; }
    [d setObject:[NSNumber numberWithUnsignedInt:number] forKey:kept_number];
    return d;
}

BOOL kept_load(NSMutableArray *items) {
    if (loaded) return YES;
    uint32_t none = 0;
    NSData *list = nil;
    int state = ask(LIST, &none, nil, &list);
    if (!state) return YES;
    if (state == NOT_KEPT) return loaded = YES;
    if (state != DONE) return NO;
    keeps = loaded = YES;
    // After an error some are here already. Programs hold these objects.
    NSMutableDictionary *here = [NSMutableDictionary dictionary];
    for (id item in items) if ([item objectForKey:kept_number]) [here setObject:item forKey:[item objectForKey:kept_number]];
    const uint32_t *numbers = [list bytes];
    for (NSUInteger i = 0; i < [list length] / 4; i++) {
        BOOL gone = NO;
        NSNumber *number = [NSNumber numberWithUnsignedInt:numbers[i]];
        NSMutableDictionary *d = read_record(numbers[i], &gone), *item = [here objectForKey:number];
        if (gone) continue;
        if (!d) loaded = NO;
        else if (item) [item setDictionary:d];
        else [items addObject:d];
        [here removeObjectForKey:number];
    }
    for (id number in here) [items removeObjectIdenticalTo:[here objectForKey:number]];
    return loaded;
}

static BOOL plain(id v) { return [v isKindOfClass:[NSString class]] || [v isKindOfClass:[NSData class]] || [v isKindOfClass:[NSNumber class]] || [v isKindOfClass:[NSDate class]]; }

BOOL kept_store(NSMutableDictionary *item) {
    id class = [item objectForKey:@"class"];
    if (!keeps || !([class isEqual:@"genp"] || [class isEqual:@"inet"])) return YES;
    NSMutableDictionary *d = [NSMutableDictionary dictionary];
    for (NSString *k in item) if (![k isEqual:kept_number] && plain([item objectForKey:k])) [d setObject:[item objectForKey:k] forKey:k];
    NSData *data = [NSPropertyListSerialization dataWithPropertyList:d format:NSPropertyListBinaryFormat_v1_0 options:0 error:NULL];
    uint32_t number = [[item objectForKey:kept_number] unsignedIntValue];
    if (!data || [data length] > LARGEST) return NO;
    // Nobody knows whether an error came before or after it was written.
    if (ask(STORE, &number, data, NULL) != DONE) return loaded = NO;
    [item setObject:[NSNumber numberWithUnsignedInt:number] forKey:kept_number];
    return YES;
}

BOOL kept_delete(NSDictionary *item) {
    uint32_t number = [[item objectForKey:kept_number] unsignedIntValue];
    return !number || ask(DELETE, &number, nil, NULL) == DONE || (loaded = NO);
}
