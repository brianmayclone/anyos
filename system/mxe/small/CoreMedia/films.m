// Notes on samples, queues of samples, and the names for the formats of films.
#import <Foundation/Foundation.h>
#include <objc/runtime.h>
#include <pthread.h>

#define NAMED(name, text) const CFStringRef name = CFSTR(text);
NAMED(kCMFormatDescriptionColorPrimaries_DCI_P3, "DCI_P3")
NAMED(kCMFormatDescriptionColorPrimaries_ITU_R_2020, "ITU_R_2020")
NAMED(kCMFormatDescriptionColorPrimaries_P22, "P22")
NAMED(kCMFormatDescriptionColorPrimaries_P3_D65, "P3_D65")
NAMED(kCMFormatDescriptionYCbCrMatrix_ITU_R_2020, "ITU_R_2020")
NAMED(kCMSampleAttachmentKey_DisplayImmediately, "DisplayImmediately")
NAMED(kCMSampleAttachmentKey_IsDependedOnByOthers, "IsDependedOnByOthers")
NAMED(kCMSampleAttachmentKey_NotSync, "NotSync")
NAMED(kCMSampleAttachmentKey_DependsOnOthers, "DependsOnOthers")
NAMED(kCMSampleAttachmentKey_PartialSync, "PartialSync")

typedef struct { int64_t value; int32_t scale; uint32_t flags; int64_t epoch; } Time;
typedef struct { Time start, length; } Range;
const Range kCMTimeRangeInvalid = {{0, 0, 0, 0}, {0, 0, 0, 0}};

enum { WRONG = -12710, FULL = -12773 };

// Notes on any object, as long as it lives.
static char notes_key;
void CMSetAttachment(CFTypeRef to, CFStringRef key, CFTypeRef value, uint32_t mode) {
  if (!to || !key || !value) return;
  @synchronized ((id)to) {
    NSMutableDictionary *all = objc_getAssociatedObject((id)to, &notes_key);
    if (!all) {
      all = [NSMutableDictionary dictionary];
      objc_setAssociatedObject((id)to, &notes_key, all, OBJC_ASSOCIATION_RETAIN);
    }
    [all setObject:@[(id)value, @(mode)] forKey:(id)key];
  }
}
CFTypeRef CMGetAttachment(CFTypeRef of, CFStringRef key, uint32_t *mode) {
  if (mode) *mode = 0;
  if (!of || !key) return NULL;
  @synchronized ((id)of) {
    NSArray *note = [objc_getAssociatedObject((id)of, &notes_key) objectForKey:(id)key];
    if (note && mode) *mode = [note[1] unsignedIntValue];
    return note[0];
  }
}

void CMSetAttachments(CFTypeRef to, CFDictionaryRef all, uint32_t mode) { for (id k in (NSDictionary *)all) CMSetAttachment(to, (CFStringRef)k, (CFTypeRef)[(NSDictionary *)all objectForKey:k], mode); }
CFDictionaryRef CMCopyDictionaryOfAttachments(CFAllocatorRef a, CFTypeRef of, uint32_t mode) {
  if (!of) return NULL;
  @synchronized ((id)of) {
    NSDictionary *all = objc_getAssociatedObject((id)of, &notes_key);
    NSMutableDictionary *out = [[NSMutableDictionary alloc] init];
    for (id k in all) if ([all[k][1] unsignedIntValue] == mode) [out setObject:all[k][0] forKey:k];
    if (![out count]) { [out release]; return NULL; }
    return (CFDictionaryRef)out;
  }
}
void CMRemoveAttachment(CFTypeRef of, CFStringRef key) { if (of && key) @synchronized ((id)of) { [objc_getAssociatedObject((id)of, &notes_key) removeObjectForKey:(id)key]; } }
void CMRemoveAllAttachments(CFTypeRef of) { if (of) objc_setAssociatedObject((id)of, &notes_key, nil, OBJC_ASSOCIATION_RETAIN); }
void CMPropagateAttachments(CFTypeRef from, CFTypeRef to) { CFDictionaryRef d = CMCopyDictionaryOfAttachments(NULL, from, 1); if (d) { CMSetAttachments(to, d, 1); CFRelease(d); } }

// A ring of pointers that a thread fills and another one empties.
@interface MXEQueue : NSObject { @public pthread_mutex_t lock; const void **ring; int32_t room, count, first; } @end
@implementation MXEQueue
- (void)dealloc { pthread_mutex_destroy(&lock); free(ring); [super dealloc]; }
@end

OSStatus CMSimpleQueueCreate(CFAllocatorRef a, int32_t room, CFTypeRef *out) {
  if (!out || room <= 0) return WRONG;
  MXEQueue *q = [[MXEQueue alloc] init];
  q->ring = calloc(room, sizeof *q->ring);
  if (!q->ring) { [q release]; return -12770; }
  pthread_mutex_init(&q->lock, NULL);
  q->room = room;
  *out = q;
  return 0;
}
OSStatus CMSimpleQueueEnqueue(CFTypeRef queue, const void *item) {
  MXEQueue *q = (MXEQueue *)queue;
  if (!q || !item) return -12771;
  pthread_mutex_lock(&q->lock);
  BOOL full = q->count == q->room;
  if (!full) q->ring[(q->first + (int64_t)q->count++) % q->room] = item;
  pthread_mutex_unlock(&q->lock);
  return full ? FULL : 0;
}
const void *CMSimpleQueueDequeue(CFTypeRef queue) {
  MXEQueue *q = (MXEQueue *)queue;
  if (!q) return NULL;
  pthread_mutex_lock(&q->lock);
  const void *item = NULL;
  if (q->count) {
    item = q->ring[q->first];
    q->first = (q->first + 1) % q->room;
    q->count--;
  }
  pthread_mutex_unlock(&q->lock);
  return item;
}
