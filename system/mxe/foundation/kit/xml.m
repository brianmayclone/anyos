// Loads libxml2 and turns its errors into those of Foundation.
#import "xml.h"
#include <dlfcn.h>

NSErrorDomain const NSXMLParserErrorDomain = @"NSXMLParserErrorDomain";

const struct xml_functions *xml_functions(void) {
  static struct xml_functions f;
  static bool good;
  static dispatch_once_t once;
  dispatch_once(&once, ^{
    void *l = dlopen("/usr/lib/libxml2.2.dylib", RTLD_NOW);
    if (!l) return;
    good = true;
#define F(n) if (!(f.n = dlsym(l, #n))) good = false;
    XML_FUNCTIONS(F)
#undef F
    void (**release)(void *) = dlsym(l, "xmlFree");
    f.free = release ? *release : free;
    if (good) f.xmlInitParser();
  });
  return good ? &f : NULL;
}

NSError *xml_problem(NSInteger code, NSString *text) {
  return [NSError errorWithDomain:NSXMLParserErrorDomain code:code userInfo:@{NSLocalizedDescriptionKey: text}];
}

NSError *xml_error(const xmlError *e) {
  if (!e || !e->code) return xml_problem(NSXMLParserInternalError, @"The document could not be read.");
  NSString *text = e->message ? [NSString stringWithUTF8String:e->message] : nil;
  text = [text stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]] ?: @"The document has an error.";
  return [NSError errorWithDomain:NSXMLParserErrorDomain code:e->code
                         userInfo:@{NSLocalizedDescriptionKey: [NSString stringWithFormat:@"Line %d: %@", e->line, text],
                                    @"NSXMLParserErrorLineNumber": @(e->line), @"NSXMLParserErrorColumn": @(e->int2), @"NSXMLParserErrorMessage": text}];
}
