// Memory by zone. All zones are the one of malloc, as on every 64-bit Mac.
#import <Foundation/Foundation.h>
#include <stdlib.h>
void *NSZoneMalloc(NSZone *z, NSUInteger n) { return malloc(n); }
void *NSZoneCalloc(NSZone *z, NSUInteger n, NSUInteger each) { return calloc(n, each); }
void *NSZoneRealloc(NSZone *z, void *p, NSUInteger n) { return realloc(p, n); }
void NSZoneFree(NSZone *z, void *p) { free(p); }
NSZone *NSZoneFromPointer(void *p) { return p ? NSDefaultMallocZone() : NULL; }
