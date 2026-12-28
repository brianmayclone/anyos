// SPDX-License-Identifier: MIT
// Check automatic heap accounting and order two blits across independent queues.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger size, align; } SizeAndAlign;
@interface MTLHeapDescriptor : NSObject
@property NSUInteger size, storageMode, type;
@end
typedef struct { NSUInteger x,y,z,width,height,depth; } Box;
@interface MTLTextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m;
@property NSUInteger usage;
@end
@interface MTLSharedEventListener : NSObject
@end
@protocol Metal
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o offset:(NSUInteger)b;
- (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)b;
- (SizeAndAlign)heapTextureSizeAndAlignWithDescriptor:(id)d;
- (void)replaceRegion:(Box)r mipmapLevel:(NSUInteger)l withBytes:(const void *)p bytesPerRow:(NSUInteger)n;
- (void)getBytes:(void *)p bytesPerRow:(NSUInteger)r fromRegion:(Box)g mipmapLevel:(NSUInteger)l;
- (NSUInteger)heapOffset;
- (void)makeAliasable;
- (BOOL)isAliasable;
- (uint64_t)gpuAddress;
- (SizeAndAlign)heapBufferSizeAndAlignWithLength:(NSUInteger)n options:(NSUInteger)options;
- (id)newHeapWithDescriptor:(MTLHeapDescriptor *)desc;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)options;
- (NSUInteger)usedSize;
- (NSUInteger)maxAvailableSizeWithAlignment:(NSUInteger)alignment;
- (id)heap;
- (void *)contents;
- (id)newEvent;
- (id)newSharedEvent;
- (id)newSharedEventHandle;
- (id)newSharedEventWithHandle:(id)handle;
- (void)notifyListener:(MTLSharedEventListener *)listener atValue:(uint64_t)value block:(void (^)(id, uint64_t))block;
- (uint64_t)signaledValue;
- (void)setSignaledValue:(uint64_t)value;
- (BOOL)waitUntilSignaledValue:(uint64_t)value timeoutMS:(uint64_t)timeout;
- (id)newCommandQueue;
- (id)commandBuffer;
- (void)encodeSignalEvent:(id)event value:(uint64_t)value;
- (void)encodeWaitForEvent:(id)event value:(uint64_t)value;
- (id)blitCommandEncoder;
- (void)copyFromBuffer:(id)from sourceOffset:(NSUInteger)src toBuffer:(id)to
     destinationOffset:(NSUInteger)dst size:(NSUInteger)length;
- (void)endEncoding;
- (void)addScheduledHandler:(void (^)(id))block;
- (void)addCompletedHandler:(void (^)(id))block;
- (void)commit;
- (void)waitUntilCompleted;
- (NSUInteger)status;
@end

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "Metal event test failed at line %d: %s\n", __LINE__, #test); return 1; } } while (0)
enum { Bytes = 4096 };

static void copy(id<Metal> commands, id src, id dst) {
    id<Metal> encoder = [commands blitCommandEncoder];
    [encoder copyFromBuffer:src sourceOffset:0 toBuffer:dst destinationOffset:0 size:Bytes];
    [encoder endEncoding];
}

// Neither queue can finish if waits move ahead of earlier signals.
// Two independent producers publish their buffers, then exchange them.
static int exchange(id<Metal> device, BOOL reverse) {
    id<Metal> queues[2], cmd[2], src[2], mid[2], dst[2], ready[2], done[2];
    const uint64_t value = (1ull << 34) + 17;
    __block unsigned scheduled = 0, completed = 0;
    for (unsigned i = 0; i < 2; i++) {
        queues[i] = [device newCommandQueue];
        cmd[i] = [queues[i] commandBuffer];
        src[i] = [device newBufferWithLength:Bytes options:0];
        mid[i] = [device newBufferWithLength:Bytes options:0];
        dst[i] = [device newBufferWithLength:Bytes options:0];
        ready[i] = [device newSharedEvent];
        done[i] = [device newSharedEvent];
        CHECK(cmd[i] && [src[i] contents] && [mid[i] contents] && [dst[i] contents] && ready[i] && done[i]);
        for (unsigned j = 0; j < Bytes/4; j++)
            ((uint32_t *)[src[i] contents])[j] = (i ? 0x56430000u : 0x21340000u) + j;
        memset([mid[i] contents], 0, Bytes);
        memset([dst[i] contents], 0xff, Bytes);
    }
    [cmd[0] addScheduledHandler:^(id obj) { scheduled++; }];
    [cmd[0] addCompletedHandler:^(id obj) { completed++; }];
    for (unsigned i = 0; i < 2; i++) {
        copy(cmd[i], src[i], mid[i]);
        [cmd[i] encodeSignalEvent:ready[i] value:value];
        [cmd[i] encodeWaitForEvent:ready[1-i] value:value];
        copy(cmd[i], mid[1-i], dst[i]);
        [cmd[i] encodeSignalEvent:done[i] value:value+1];
    }
    // A later buffer on the first queue must not overtake its paused wait.
    id<Metal> tail = [queues[reverse] commandBuffer];
    id<Metal> last = [device newBufferWithLength:Bytes options:0];
    CHECK(tail && [last contents]);
    copy(tail, dst[reverse], last);
    [cmd[reverse] commit];
    [tail commit];
    [cmd[1-reverse] commit];
    BOOL ok = [done[0] waitUntilSignaledValue:value+1 timeoutMS:10000] &&
              [done[1] waitUntilSignaledValue:value+1 timeoutMS:10000];
    if (!ok) {
        // Release both waits before reporting the failure on older hosts.
        [ready[0] setSignaledValue:value];
        [ready[1] setSignaledValue:value];
    }
    CHECK(ok);
    for (unsigned i = 0; i < 2; i++) {
        [cmd[i] waitUntilCompleted];
        CHECK([cmd[i] status] == 4 && [ready[i] signaledValue] == value);
        CHECK(!memcmp([dst[i] contents], [src[1-i] contents], Bytes));
    }
    [tail waitUntilCompleted];
    CHECK([tail status] == 4 && !memcmp([last contents], [src[1-reverse] contents], Bytes));
    CHECK(scheduled == 1 && completed == 1);
    return 0;
}

static int placement(id<Metal> device, SizeAndAlign block) {
    MTLHeapDescriptor *d = [MTLHeapDescriptor new];
    d.storageMode = 0;
    d.type = 1;
    d.size = 3 * block.size;
    id<Metal> heap = [device newHeapWithDescriptor:d];
    CHECK(heap);
    CHECK(![heap newBufferWithLength:Bytes options:0 offset:d.size]);
    CHECK(![heap newBufferWithLength:Bytes options:0 offset:1]);
    CHECK(![heap newBufferWithLength:NSUIntegerMax options:0 offset:0]);
    CHECK(![heap usedSize]);
    id<Metal> guard = [heap newBufferWithLength:Bytes options:0 offset:0];
    id<Metal> src = [heap newBufferWithLength:Bytes options:0 offset:block.size];
    id<Metal> alias = [heap newBufferWithLength:Bytes options:0 offset:block.size];
    id<Metal> dst = [heap newBufferWithLength:Bytes options:0 offset:2*block.size];
    CHECK(guard && src && alias && dst && [heap usedSize] == d.size);
    CHECK([src heapOffset] == block.size && [dst heapOffset] == 2*block.size);
    CHECK([src gpuAddress] && [src gpuAddress] == [alias gpuAddress]);
    memset([guard contents], 0x55, Bytes);
    memset([src contents], 0xaa, Bytes);
    memset([dst contents], 0x33, Bytes);
    uint32_t *words = [alias contents];
    CHECK(words[0] == 0xaaaaaaaa);
    for (unsigned i = 0; i < Bytes/4; i++) words[i] = 0x11220000 + i;
    CHECK(!memcmp([src contents], words, Bytes));
    id<Metal> queue = [device newCommandQueue], cmd = [queue commandBuffer];
    id<Metal> blit = [cmd blitCommandEncoder];
    [blit copyFromBuffer:src sourceOffset:4 toBuffer:dst destinationOffset:8 size:Bytes-8];
    [blit endEncoding];
    [cmd commit];
    [cmd waitUntilCompleted];
    CHECK([cmd status] == 4);
    uint32_t *copied = [dst contents];
    CHECK(copied[0] == 0x33333333 && copied[1] == 0x33333333);
    CHECK(!memcmp(words+1, copied+2, Bytes-8));
    for (unsigned i = 0; i < Bytes; i++) CHECK(((uint8_t *)[guard contents])[i] == 0x55);

    // Releasing one view must keep pages covered by a partially overlapping
    // view occupied, and free precisely the non-overlapping pages.
    id<Metal> other = [device newHeapWithDescriptor:d];
    id<Metal> overlap = [other newBufferWithLength:2*block.size options:0 offset:block.size];
    @autoreleasepool {
        id<Metal> first = [other newBufferWithLength:2*block.size options:0 offset:0];
        CHECK(first && [other usedSize] == d.size);
    }
    CHECK([other usedSize] == 2*block.size && [overlap heap] == other);

    MTLTextureDescriptor *td = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70 width:16 height:16 mipmapped:NO];
    td.usage = 3;
    SizeAndAlign texture = [device heapTextureSizeAndAlignWithDescriptor:td];
    d.size = texture.align + texture.size;
    id<Metal> images = [device newHeapWithDescriptor:d];
    id<Metal> image = [images newTextureWithDescriptor:td offset:texture.align];
    id<Metal> view = [images newBufferWithLength:texture.size options:0 offset:texture.align];
    CHECK(image && view && [image heapOffset] == texture.align);
    uint32_t pixels[16];
    for (unsigned i = 0; i < 16; ++i) pixels[i] = 0xffaac000 + i;
    Box row = {0,0,0,16,1,1};
    [image replaceRegion:row mipmapLevel:0 withBytes:pixels bytesPerRow:64];
    CHECK(!memcmp([view contents], pixels, 64));
    memset([view contents], 0x77, 64);
    [image getBytes:pixels bytesPerRow:64 fromRegion:row mipmapLevel:0];
    for (unsigned i = 0; i < 16; ++i) CHECK(pixels[i] == 0x77777777);
    puts("PASS heap placement offsets, overlap, GPU blit and linear texture alias");

    d.type = 0;
    d.size = block.size;
    id<Metal> automatic = [device newHeapWithDescriptor:d];
    id<Metal> first = [automatic newBufferWithLength:Bytes options:0];
    CHECK(first && ![first isAliasable]);
    uint64_t address = [first gpuAddress];
    [first makeAliasable];
    CHECK([first isAliasable] && ![automatic usedSize]);
    id<Metal> replacement = [automatic newBufferWithLength:Bytes options:0];
    CHECK(replacement && [replacement gpuAddress] == address && [automatic usedSize] == block.size);
    [first makeAliasable];
    CHECK([automatic usedSize] == block.size);
    puts("PASS automatic heap reuses marked allocation while first view is alive");
    return 0;
}

int main(void) {
    @autoreleasepool {
        id<Metal> device = MTLCreateSystemDefaultDevice();
        CHECK(device);
        SizeAndAlign block = [device heapBufferSizeAndAlignWithLength:Bytes options:0];
        CHECK(block.size >= Bytes && block.align && !(block.size % block.align));
        CHECK(!placement(device, block));
        MTLHeapDescriptor *desc = [MTLHeapDescriptor new];
        desc.storageMode = 0;
        desc.size = 3 * block.size;
        id<Metal> heap = [device newHeapWithDescriptor:desc];
        CHECK(heap && [heap usedSize] == 0);
        @autoreleasepool {
            id<Metal> temporary = [heap newBufferWithLength:Bytes options:0];
            CHECK(temporary && [temporary heap] == heap && [heap usedSize] == block.size);
        }
        CHECK([heap usedSize] == 0);
        id<Metal> src = [heap newBufferWithLength:Bytes options:0];
        id<Metal> mid = [heap newBufferWithLength:Bytes options:0];
        id<Metal> dst = [heap newBufferWithLength:Bytes options:0];
        CHECK(src && mid && dst && [heap usedSize] == desc.size);
        CHECK(![heap maxAvailableSizeWithAlignment:block.align] && ![heap newBufferWithLength:Bytes options:0]);
        CHECK([heap usedSize] == desc.size);
        puts("PASS MTLHeap release, reuse and exhaustion");

        uint32_t *words = [src contents];
        CHECK(words && [mid contents] && [dst contents]);
        for (unsigned i = 0; i < Bytes/4; i++) words[i] = 0x1234abcd ^ (i * 17);
        memset([mid contents], 0, Bytes);
        memset([dst contents], 0, Bytes);
        id<Metal> event = [device newEvent], shared = [device newSharedEvent];
        id<Metal> handle = [shared newSharedEventHandle];
        id<Metal> alias = [device newSharedEventWithHandle:handle];
        CHECK(event && shared && alias && ![alias signaledValue]);
        const uint64_t base = 1ull << 33;
        __block uint64_t heard = 0;
        dispatch_semaphore_t notified = dispatch_semaphore_create(0);
        [alias notifyListener:[MTLSharedEventListener new] atValue:base+2 block:^(id object, uint64_t value) {
            heard = value;
            dispatch_semaphore_signal(notified);
        }];

        // Commit the reader first. Only the CPU can release the writer, which
        // must finish copying before the reader sees the intermediate bytes.
        id<Metal> a = [device newCommandQueue], b = [device newCommandQueue];
        id<Metal> writer = [a commandBuffer], reader = [b commandBuffer];
        [reader encodeWaitForEvent:event value:base+1];
        copy(reader, mid, dst);
        [reader encodeSignalEvent:shared value:base+2];
        [reader commit];
        [writer encodeWaitForEvent:shared value:base];
        copy(writer, src, mid);
        [writer encodeSignalEvent:event value:base+1];
        [writer commit];
        CHECK(![alias waitUntilSignaledValue:base+2 timeoutMS:30] && ![shared signaledValue]);
        [alias setSignaledValue:base];
        CHECK([shared waitUntilSignaledValue:base+2 timeoutMS:10000]);
        [writer waitUntilCompleted];
        [reader waitUntilCompleted];
        CHECK([writer status] == 4 && [reader status] == 4);
        CHECK(!memcmp(words, [dst contents], Bytes));
        puts("PASS MTLEvent two queues, 4096 bytes");
        CHECK(!dispatch_semaphore_wait(notified, dispatch_time(0, 5000000000ll)));
        CHECK(heard == base+2 && [alias signaledValue] == base+2);
        puts("PASS MTLSharedEvent timeout, 64-bit value, handle and listener");
        CHECK(!exchange(device, NO));
        CHECK(!exchange(device, YES));
        puts("PASS reciprocal events between encoders, both commit orders, queue order and handlers");
    }
    return 0;
}
