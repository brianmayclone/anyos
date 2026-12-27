// Many threads build pipelines at the same time: pipelines [THREADS].
// Each thread of a program gets a way of its own to the graphics card, and the
// kernel gives out only some. The other threads must share one, not wait for ever.
#import <Foundation/Foundation.h>
#include <pthread.h>
#include <stdatomic.h>
#include <unistd.h>
#define MOST 200
extern id MTLCreateSystemDefaultDevice(void);
typedef struct { NSUInteger width, height, depth; } Groups;
@protocol Metal
- (id)newLibraryWithSource:(NSString *)s options:(id)o error:(NSError **)e; - (id)newFunctionWithName:(NSString *)n; - (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id)newCommandQueue; - (id)commandBuffer; - (id)computeCommandEncoder; - (void)setComputePipelineState:(id)p; - (void)setBuffer:(id)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)dispatchThreadgroups:(Groups)n threadsPerThreadgroup:(Groups)t; - (void)endEncoding; - (void)commit; - (void)waitUntilCompleted; - (NSError *)error;
- (id)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o; - (void *)contents;
@end
static id<Metal> card, library, queue;
static atomic_int ready, good, done;
static int count;

static void *work(void *number) { @autoreleasepool {
  int n = (int)(intptr_t)number; atomic_fetch_add(&ready, 1); while (ready < count) usleep(100);
  id p = [card newComputePipelineStateWithFunction:[library newFunctionWithName:[NSString stringWithFormat:@"add%d", n]] error:nil]; id<Metal> b = [card newBufferWithLength:256 options:0];
  if (p && b) {
    id<Metal> c = [queue commandBuffer], e = [c computeCommandEncoder]; [e setComputePipelineState:p]; [e setBuffer:b offset:0 atIndex:0]; [e dispatchThreadgroups:(Groups){1, 1, 1} threadsPerThreadgroup:(Groups){64, 1, 1}]; [e endEncoding]; [c commit]; [c waitUntilCompleted];
    const unsigned *v = [b contents]; bool right = ![c error]; for (unsigned i = 0; i < 64; i++) right &= v[i] == i * 3 + n; if (right) atomic_fetch_add(&good, 1);
  }
  // Nobody ends before all are done, so nobody gives its way back early.
  atomic_fetch_add(&done, 1); while (done < count) usleep(100);
  return NULL;
} }

int main(int argc, char **argv) { @autoreleasepool {
  setvbuf(stdout, NULL, _IONBF, 0); count = argc > 1 ? atoi(argv[1]) : 40; if (count < 1 || count > MOST) return 2;
  NSMutableString *text = [NSMutableString stringWithString:@"#include <metal_stdlib>\nusing namespace metal;\n"];
  for (int i = 0; i < count; i++) [text appendFormat:@"kernel void add%d(device uint *b [[buffer(0)]], uint i [[thread_position_in_grid]]) { b[i] = i * 3 + %d; }\n", i, i];
  card = MTLCreateSystemDefaultDevice(); if (!card) { printf("pipelines: no Metal\n"); return 3; }
  library = [card newLibraryWithSource:text options:nil error:nil]; queue = [card newCommandQueue]; pthread_t threads[MOST];
  for (int i = 0; i < count; i++) if (pthread_create(&threads[i], NULL, work, (void *)(intptr_t)i)) { printf("FAIL no thread %d\n", i); return 1; }
  for (int i = 0; i < 600 && done < count; i++) usleep(100000);
  if (done < count) { printf("FAIL %d of %d threads still wait after a minute\n", count - done, count); _exit(1); }
  for (int i = 0; i < count; i++) pthread_join(threads[i], NULL);
  printf("pipelines: %d of %d threads right, %d failures\n", good, count, count - good); return good != count;
} }
