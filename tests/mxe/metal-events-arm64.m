// SPDX-License-Identifier: MIT
// Check automatic heap accounting and order two blits across independent queues.
#import <Foundation/Foundation.h>
#include <stdio.h>
#include <string.h>

extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger size, align; } SizeAndAlign;
@interface MTLHeapDescriptor : NSObject
@property NSUInteger size, storageMode;
@end
@interface MTLSharedEventListener : NSObject
@end
@protocol Metal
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

int main(void) {
    @autoreleasepool {
        id<Metal> device = MTLCreateSystemDefaultDevice();
        CHECK(device);
        SizeAndAlign block = [device heapBufferSizeAndAlignWithLength:Bytes options:0];
        CHECK(block.size >= Bytes && block.align && !(block.size % block.align));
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
    }
    return 0;
}
