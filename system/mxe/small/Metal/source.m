// Libraries of functions that a program brings as text in the Metal shading language.
#import "mtl.h"
@interface NSObject (CompileOptions)
- (NSDictionary *)preprocessorMacros; - (NSUInteger)languageVersion; - (BOOL)fastMathEnabled;
@end
@implementation MXELibrary (Source)
- (id)initWithSource:(NSString *)s options:(id)o device:(id)v error:(NSError **)e {
  if (!(self = [super init])) return nil; _device = [v retain]; _functions = [NSMutableDictionary new]; NSDictionary *macros = [o preprocessorMacros]; const char **words = calloc([macros count] * 2 + 1, sizeof *words), **w = words;
  for (NSString *k in macros) { *w++ = [k UTF8String]; *w++ = [[[macros objectForKey:k] description] UTF8String]; }
  MXESource in = {[s UTF8String], words, (uint32_t)[o languageVersion], o && ![o fastMathEnabled]}; MXECompiled out = {0}; if (in.text) CALL(COMPILE, &in, &out, 0, 0); free(words);
  if (!out.code) { NSString *why = out.messages ? @(out.messages) : @"The Metal functions cannot be compiled."; CALL(COMPILED_FREE, &out, 0, 0, 0); NSLog(@"MXE: Metal functions: %@", why); if (e) *e = MXEMetalError(@"MTLLibraryErrorDomain", 3, why); [self release]; return nil; }
  NSData *code = [NSData dataWithBytes:out.code length:out.bytes];
  for (NSString *l in [@(out.functions ? out.functions : "") componentsSeparatedByString:@"\n"]) {
    NSRange space = [l rangeOfString:@" "]; if (!space.length) continue; NSString *stage = [l substringToIndex:space.location], *name = [l substringFromIndex:space.location + 1];
    MXEFunction *f = [MXEFunction new]; f->_device = [v retain]; f->_name = [name copy]; f->_type = [stage isEqual:@"vertex"] ? 1 : [stage isEqual:@"fragment"] ? 2 : 3; f->_code = [code retain]; [_functions setObject:f forKey:name]; [f release];
  }
  CALL(COMPILED_FREE, &out, 0, 0, 0); if (e) *e = nil; return self;
}
@end
