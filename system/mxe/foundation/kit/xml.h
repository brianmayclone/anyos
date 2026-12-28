// What the classes for XML share.
#pragma once
#import "../private.h"
#include <libxml/HTMLparser.h>
#include <libxml/parser.h>
#include <libxml/xpath.h>
#include <libxml/xpathInternals.h>

// libxml2 is loaded when a program first needs it.
#define XML_FUNCTIONS(F) \
  F(xmlInitParser) F(xmlSAXVersion) F(xmlCreatePushParserCtxt) F(xmlCtxtUseOptions) F(xmlParseChunk) F(xmlStopParser) \
  F(xmlCtxtGetLastError) F(xmlSAX2GetLineNumber) F(xmlSAX2GetColumnNumber) F(xmlFreeParserCtxt) F(xmlNewParserCtxt) \
  F(xmlCtxtReadMemory) F(htmlNewParserCtxt) F(htmlFreeParserCtxt) F(htmlCtxtReadMemory) F(xmlFreeDoc) F(xmlNewDoc) \
  F(xmlNewDocNode) F(xmlNewDocText) F(xmlNewDocComment) F(xmlNewDocPI) F(xmlAddChild) F(xmlNewNs) F(xmlSearchNs) F(xmlSetNs) \
  F(xmlNewNsProp) F(xmlNodeGetContent) F(xmlXPathNewContext) F(xmlXPathFreeContext) F(xmlXPathRegisterNs) F(xmlXPathEval) \
  F(xmlXPathFreeObject)
#define F(n) __typeof__(&n) n;
struct xml_functions { XML_FUNCTIONS(F) void (*free)(void *); };
#undef F
/// The functions, or NULL without the library.
PRIVATE const struct xml_functions *xml_functions(void);

static inline NSString *xml_string(const xmlChar *s) { return s ? [NSString stringWithUTF8String:(const char *)s] : nil; }
PRIVATE NSError *xml_error(const xmlError *e);
PRIVATE NSError *xml_problem(NSInteger code, NSString *text);

// Entities of the document are replaced, those of other places never loaded.
enum { XML_SAFE = XML_PARSE_NOENT | XML_PARSE_NO_XXE | XML_PARSE_NONET | XML_PARSE_NOERROR | XML_PARSE_NOWARNING };

@interface NSXMLNode (Inside)
- (void)_adopt:(NSXMLNode *)parent;
- (void)_write:(NSMutableString *)out options:(NSUInteger)o level:(NSUInteger)level;
- (NSString *)_space; // the address of its namespace, also when only an ancestor names it
@end
PRIVATE void xml_escape(NSMutableString *out, NSString *s, unichar quote);
