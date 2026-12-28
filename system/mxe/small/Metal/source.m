// Libraries of functions that a program brings as text in the Metal shading language.
#import "mtl.h"
@interface NSObject (CompileOptions)
- (NSDictionary *)preprocessorMacros; - (NSUInteger)languageVersion; - (BOOL)fastMathEnabled;
@end
// Names and words in turn, NULL ends the list.
static const char **listed(NSDictionary *d) { const char **all = calloc([d count] * 2 + 1, sizeof *all), **w = all; for (NSString *k in d) { *w++ = [k UTF8String]; *w++ = [[[d objectForKey:k] description] UTF8String]; } return all; }

// Compiles `s`, gives its functions and their constants by name. Nil with a reason if it did not work.
static NSMutableDictionary *compiled(NSString *s, id o, NSDictionary *values, id device, NSDictionary **constants, NSError **e) {
  const char **macros = listed([o preprocessorMacros]), **given = listed(values); MXESource in = {[s UTF8String], macros, (uint32_t)[o languageVersion], o && ![o fastMathEnabled], given}; MXECompiled out = {0}; if (in.text) CALL(COMPILE, &in, &out, 0, 0); free(macros); free(given);
  if (!out.code) { NSString *why = out.messages ? @(out.messages) : @"The Metal functions cannot be compiled."; CALL(COMPILED_FREE, &out, 0, 0, 0); NSLog(@"MXE: Metal functions: %@", why); if (e) *e = MXEMetalError(@"MTLLibraryErrorDomain", 3, why); return nil; }
  if (out.messages) NSLog(@"MXE: Metal functions: %s", out.messages);
  NSData *code = [NSData dataWithBytes:out.code length:out.bytes]; NSMutableDictionary *functions = [NSMutableDictionary dictionary], *found = [NSMutableDictionary dictionary]; NSArray *lines = [@(out.functions ? out.functions : "") componentsSeparatedByString:@"\n"]; CALL(COMPILED_FREE, &out, 0, 0, 0);
  for (NSString *l in lines) if ([l hasPrefix:@"constant "]) { id c = MXEFunctionConstant([l substringFromIndex:9]); if (c) [found setObject:c forKey:[c name]]; }
  MXEFunction *last = nil;
  for (NSString *l in lines) {
    if (last && [l hasPrefix:@"args,"]) {
      NSArray *fields = [l componentsSeparatedByString:@","];
      if ([fields count] >= 8) {
        if (!last->_arguments) last->_arguments = [NSMutableDictionary new];
        [last->_arguments setObject:fields forKey:@([[fields objectAtIndex:1] integerValue])];
      }
      continue;
    }
    if (last && [l hasPrefix:@"child,"]) {
      NSArray *fields = [l componentsSeparatedByString:@","];
      if ([fields count] >= 9) {
        NSNumber *index = @([[fields objectAtIndex:1] integerValue]);
        NSNumber *slot = @([[fields objectAtIndex:2] integerValue]);
        if (!last->_children) last->_children = [NSMutableDictionary new];
        NSMutableDictionary *children = [last->_children objectForKey:index];
        if (!children) {
          children = [NSMutableDictionary dictionary];
          [last->_children setObject:children forKey:index];
        }
        // Drop the prefix so both row formats have length at element 2.
        [children setObject:[fields subarrayWithRange:NSMakeRange(1, [fields count]-1)] forKey:slot];
      }
      continue;
    }
    NSRange space = [l rangeOfString:@" "]; if (!space.length || [l hasPrefix:@"constant "]) continue; NSString *stage = [l substringToIndex:space.location], *name = [l substringFromIndex:space.location + 1];
    MXEFunction *f = [MXEFunction new]; f->_device = [device retain]; f->_name = [name copy]; f->_type = [stage isEqual:@"vertex"] ? 1 : [stage isEqual:@"fragment"] ? 2 : 3; f->_code = [code retain]; f->_constants = [found retain]; last = f; [functions setObject:f forKey:name]; [f release];
  }
  if (constants) *constants = found; if (e) *e = nil; return functions;
}
@implementation MXELibrary (Source)
- (id)initWithSource:(NSString *)s options:(id)o device:(id)v error:(NSError **)e {
  if (!(self = [super init])) return nil; NSMutableDictionary *f = compiled(s, o, nil, v, &_constants, e); if (!f) { [self release]; return nil; }
  _device = [v retain]; _functions = [f retain]; [_constants retain]; _source = [s copy]; _options = [o copy]; return self;
}
- (id)_function:(NSString *)n values:(MTLFunctionConstantValues *)c error:(NSError **)e {
  if (![_constants count] || ![c->_values count]) return [[_functions objectForKey:n] retain]; NSMutableDictionary *f = compiled(_source, _options, c->_values, _device, NULL, e); return [[f objectForKey:n] retain];
}
@end
