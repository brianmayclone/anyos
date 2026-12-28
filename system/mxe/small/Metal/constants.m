// Function constants: values that a program gives a function while it is made. They are kept as
// expressions of the Metal language, because the function is compiled again for them.
#import "mtl.h"
@implementation MTLFunctionConstantValues
- (id)init { if ((self = [super init])) _values = [NSMutableDictionary new]; return self; } - (void)dealloc { [_values release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { MTLFunctionConstantValues *v = [MTLFunctionConstantValues new]; [v->_values setDictionary:_values]; return v; }

static const struct { NSUInteger first, bytes; const char *name; } kinds[] = {{53, 1, "bool"}, {49, 1, "uchar"}, {45, 1, "char"}, {41, 2, "ushort"}, {37, 2, "short"}, {33, 4, "uint"}, {29, 4, "int"}, {16, 2, "half"}, {3, 4, "float"}};
static int kind(NSUInteger t) { for (int i = 0; i < 9; i++) if (t >= kinds[i].first && t < kinds[i].first + 4) return i; return -1; }
NSUInteger MXEDataSize(NSUInteger t) { int k = kind(t); if (k < 0) return 0; NSUInteger n = t - kinds[k].first + 1; return kinds[k].bytes * (n == 3 ? 4 : n); }
static NSString *number(const void *p, int k) {
  switch (k) {
    case 0: return *(const uint8_t *)p ? @"true" : @"false"; case 1: return [NSString stringWithFormat:@"%u", *(const uint8_t *)p]; case 2: return [NSString stringWithFormat:@"%d", *(const int8_t *)p]; case 3: return [NSString stringWithFormat:@"%u", *(const uint16_t *)p];
    case 4: return [NSString stringWithFormat:@"%d", *(const int16_t *)p]; case 5: return [NSString stringWithFormat:@"%uu", *(const uint32_t *)p]; case 6: return [NSString stringWithFormat:@"int(%uu)", *(const uint32_t *)p];
    case 7: return [NSString stringWithFormat:@"__builtin_bit_cast(half, ushort(%u))", *(const uint16_t *)p]; default: return [NSString stringWithFormat:@"__builtin_bit_cast(float, %uu)", *(const uint32_t *)p];
  }
}
static NSString *expression(const void *p, NSUInteger t) {
  int k = kind(t); if (k < 0 || !p) return nil; NSUInteger n = t - kinds[k].first + 1; NSMutableArray *all = [NSMutableArray array]; for (NSUInteger i = 0; i < n; i++) [all addObject:number((const char *)p + i * kinds[k].bytes, k)];
  return n == 1 ? [NSString stringWithFormat:@"%s(%@)", kinds[k].name, [all objectAtIndex:0]] : [NSString stringWithFormat:@"%s%lu(%@)", kinds[k].name, (unsigned long)n, [all componentsJoinedByString:@", "]];
}
- (void)_set:(const void *)p type:(NSUInteger)t key:(NSString *)k { NSString *x = expression(p, t); if (x && k) [_values setObject:x forKey:k]; }
- (void)setConstantValue:(const void *)p type:(NSUInteger)t atIndex:(NSUInteger)i { [self _set:p type:t key:[NSString stringWithFormat:@"#%lu", (unsigned long)i]]; } - (void)setConstantValue:(const void *)p type:(NSUInteger)t withName:(NSString *)n { [self _set:p type:t key:n]; }
- (void)setConstantValues:(const void *)p type:(NSUInteger)t withRange:(NSRange)r { for (NSUInteger i = 0; i < r.length; i++) [self setConstantValue:(const char *)p + i * MXEDataSize(t) type:t atIndex:r.location + i]; } - (void)reset { [_values removeAllObjects]; }
@end

@interface MTLFunctionConstant : NSObject { @public NSString *_name; NSUInteger _type, _index; } @end
@implementation MTLFunctionConstant
- (void)dealloc { [_name release]; [super dealloc]; } - (NSString *)name { return _name; } - (NSUInteger)type { return _type; } - (NSUInteger)index { return _index; } - (BOOL)required { return NO; }
@end
// "INDEX TYPE NAME" as the compiler writes it.
id MXEFunctionConstant(NSString *line) {
  NSArray *w = [line componentsSeparatedByString:@" "]; if ([w count] != 3) return nil; MTLFunctionConstant *c = [[MTLFunctionConstant new] autorelease]; c->_name = [[w objectAtIndex:2] copy]; c->_index = (NSUInteger)[[w objectAtIndex:0] integerValue];
  NSString *t = [w objectAtIndex:1]; for (int i = 0; i < 9; i++) for (NSUInteger n = 1; n <= 4; n++) if ([t isEqual:n == 1 ? @(kinds[i].name) : [NSString stringWithFormat:@"%s%lu", kinds[i].name, (unsigned long)n]]) c->_type = kinds[i].first + n - 1;
  return c;
}
NSString *const MTLCommandBufferEncoderInfoErrorKey = @"MTLCommandBufferEncoderInfoErrorKey";
// Names of what a device could count. This one counts nothing.
NSString *const MTLCounterErrorDomain = @"MTLCounterErrorDomain";
#define COUNTER(n) NSString *const MTLCommonCounter##n = @#n;
COUNTER(Timestamp) COUNTER(TessellationInputPatches) COUNTER(VertexInvocations) COUNTER(PostTessellationVertexInvocations) COUNTER(ClipperInvocations) COUNTER(ClipperPrimitivesOut) COUNTER(FragmentInvocations) COUNTER(FragmentsPassed) COUNTER(ComputeKernelInvocations) COUNTER(TotalCycles) COUNTER(VertexCycles) COUNTER(TessellationCycles) COUNTER(PostTessellationVertexCycles) COUNTER(FragmentCycles) COUNTER(RenderTargetWriteCycles) COUNTER(SetTimestamp) COUNTER(SetStageUtilization) COUNTER(SetStatistic)
@interface MTLCommandBufferDescriptor : NSObject <NSCopying> @property BOOL retainedReferences; @property NSUInteger errorOptions; @property (retain) id logState; @end
@implementation MTLCommandBufferDescriptor
- (id)init { if ((self = [super init])) _retainedReferences = YES; return self; } - (void)dealloc { [_logState release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { MTLCommandBufferDescriptor *d = [[[self class] alloc] init]; d.retainedReferences = _retainedReferences; d.errorOptions = _errorOptions; d.logState = _logState; return d; }
@end
