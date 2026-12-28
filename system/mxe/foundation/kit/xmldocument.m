// NSXMLDocument: reads documents with libxml2 and writes them.
#import "xml.h"

static NSString *full_name(const xmlNode *n) {
  return n->ns && n->ns->prefix ? [NSString stringWithFormat:@"%s:%s", (const char *)n->ns->prefix, (const char *)n->name] : xml_string(n->name);
}
static BOOL is_blank(NSString *s) {
  return ![[s stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]] length];
}

/// Appends copies of the nodes from `n` on.
static void take(NSXMLNode *parent, xmlNode *n, NSUInteger o, const struct xml_functions *f) {
  BOOL elements = NO;
  for (xmlNode *c = n; c; c = c->next) elements |= c->type == XML_ELEMENT_NODE;
  for (; n; n = n->next) {
    NSXMLNode *made = nil;
    switch (n->type) {
      case XML_ELEMENT_NODE: {
        NSXMLElement *e = [NSXMLNode elementWithName:full_name(n) URI:n->ns ? xml_string(n->ns->href) : nil];
        for (xmlNs *s = n->nsDef; s; s = s->next)
          [e addNamespace:[NSXMLNode namespaceWithName:xml_string(s->prefix) ?: @"" stringValue:xml_string(s->href) ?: @""]];
        for (xmlAttr *a = n->properties; a; a = a->next) {
          xmlChar *v = f->xmlNodeGetContent((xmlNode *)a);
          [e addAttribute:[NSXMLNode attributeWithName:full_name((xmlNode *)a) URI:a->ns ? xml_string(a->ns->href) : nil stringValue:xml_string(v) ?: @""]];
          if (v) f->free(v);
        }
        take(e, n->children, o, f);
        made = e;
        break;
      }
      case XML_TEXT_NODE:
      case XML_CDATA_SECTION_NODE: {
        NSString *s = xml_string(n->content) ?: @"";
        const BOOL section = n->type == XML_CDATA_SECTION_NODE;
        // Lines between elements are no text, unless the program wants them.
        if (!section && elements && !(o & NSXMLNodePreserveWhitespace) && is_blank(s)) break;
        made = [[[NSXMLNode alloc] initWithKind:NSXMLTextKind options:section && o & NSXMLNodePreserveCDATA ? NSXMLNodeIsCDATA : 0] autorelease];
        [made setStringValue:s];
        break;
      }
      case XML_COMMENT_NODE: made = [NSXMLNode commentWithStringValue:xml_string(n->content) ?: @""]; break;
      case XML_PI_NODE: made = [NSXMLNode processingInstructionWithName:xml_string(n->name) stringValue:xml_string(n->content) ?: @""]; break;
      default: break;
    }
    if (made) [parent addChild:made];
  }
}

@implementation NSXMLDocument
@synthesize version = _version, characterEncoding = _encoding, MIMEType = _mime, standalone = _standalone, documentContentKind = _content;

- (id)initWithKind:(NSXMLNodeKind)k options:(NSXMLNodeOptions)o { return [super initWithKind:NSXMLDocumentKind options:o]; }
- (id)init { return [self initWithKind:NSXMLDocumentKind options:0]; }
- (id)initWithRootElement:(NSXMLElement *)e {
  if ((self = [self init]) && e) [self addChild:e];
  return self;
}
- (id)initWithXMLString:(NSString *)s options:(NSXMLNodeOptions)o error:(NSError **)error {
  self = [self _initWithData:[s dataUsingEncoding:NSUTF8StringEncoding] encoding:"UTF-8" options:o error:error];
  // A string is read as it is. The encoding that it names is for writing.
  const NSRange end = [s rangeOfString:@"?>"], named = !end.length || ![s hasPrefix:@"<?xml"] ? NSMakeRange(NSNotFound, 0)
      : [s rangeOfString:@"encoding\\s*=\\s*[\"'][A-Za-z0-9._-]+" options:NSRegularExpressionSearch range:NSMakeRange(0, end.location)];
  NSString *e = named.length ? [s substringWithRange:named] : nil;
  if (e) e = [e substringFromIndex:[e rangeOfCharacterFromSet:[NSCharacterSet characterSetWithCharactersInString:@"\"'"]].location + 1];
  [self setCharacterEncoding:e];
  return self;
}
- (id)initWithData:(NSData *)d options:(NSXMLNodeOptions)o error:(NSError **)error {
  return [self _initWithData:d encoding:NULL options:o error:error];
}
- (id)initWithContentsOfURL:(NSURL *)u options:(NSXMLNodeOptions)o error:(NSError **)error {
  NSData *d = [NSData dataWithContentsOfURL:u options:0 error:error];
  if (!d) { [self release]; return nil; }
  if ((self = [self initWithData:d options:o error:error])) [self setURI:[u absoluteString]];
  return self;
}
- (id)_initWithData:(NSData *)d encoding:(const char *)encoding options:(NSXMLNodeOptions)o error:(NSError **)error {
  if (error) *error = nil;
  if (!(self = [self init])) return nil;
  const struct xml_functions *f = xml_functions();
  NSError *problem = nil;
  if (!f) problem = xml_problem(NSXMLParserInternalError, @"libxml2 is missing.");
  else if (![d length]) problem = xml_problem(NSXMLParserEmptyDocumentError, @"The document is empty.");
  else if ([d length] > INT_MAX) problem = xml_problem(NSXMLParserOutOfMemoryError, @"The document is too large.");
  else {
    const BOOL html = (o & NSXMLDocumentTidyHTML) != 0;
    xmlParserCtxtPtr c = html ? f->htmlNewParserCtxt() : f->xmlNewParserCtxt();
    xmlDoc *doc = NULL;
    if (c && html) doc = f->htmlCtxtReadMemory(c, [d bytes], (int)[d length], NULL, encoding, HTML_PARSE_RECOVER | HTML_PARSE_NOERROR | HTML_PARSE_NOWARNING | HTML_PARSE_NONET);
    else if (c) doc = f->xmlCtxtReadMemory(c, [d bytes], (int)[d length], NULL, encoding, XML_SAFE | (o & NSXMLDocumentTidyXML ? XML_PARSE_RECOVER : 0));
    if (doc) {
      if (!html) [self setVersion:xml_string(doc->version)];
      [self setCharacterEncoding:xml_string(doc->encoding)];
      _standalone = doc->standalone == 1;
      if (html) _content = NSXMLDocumentHTMLKind;
      @autoreleasepool { take(self, doc->children, o, f); }
      f->xmlFreeDoc(doc);
    } else problem = xml_error(c ? f->xmlCtxtGetLastError(c) : NULL);
    if (c && html) f->htmlFreeParserCtxt(c);
    else if (c) f->xmlFreeParserCtxt(c);
  }
  if (!problem) return self;
  if (error) *error = problem;
  [self release];
  return nil;
}
- (void)dealloc {
  [_version release];
  [_encoding release];
  [_mime release];
  [super dealloc];
}
- (id)copyWithZone:(NSZone *)z {
  NSXMLDocument *d = [super copyWithZone:z];
  [d setVersion:_version];
  [d setCharacterEncoding:_encoding];
  [d setMIMEType:_mime];
  [d setStandalone:_standalone];
  [d setDocumentContentKind:_content];
  return d;
}

- (NSXMLElement *)rootElement {
  for (NSXMLNode *c in _children) if ([c kind] == NSXMLElementKind) return (NSXMLElement *)c;
  return nil;
}
- (void)setRootElement:(NSXMLElement *)e { [self setChildren:e ? @[e] : nil]; }

- (void)_write:(NSMutableString *)out options:(NSUInteger)o level:(NSUInteger)level {
  const BOOL lines = (o & NSXMLNodePrettyPrint) != 0;
  if (_content != NSXMLDocumentHTMLKind && (_version || _encoding || _standalone)) {
    [out appendFormat:@"<?xml version=\"%@\"", _version ?: @"1.0"];
    if (_encoding) [out appendFormat:@" encoding=\"%@\"", _encoding];
    if (_standalone) [out appendString:@" standalone=\"yes\""];
    [out appendString:@"?>"];
  }
  for (NSXMLNode *c in _children) {
    if (lines && [out length]) [out appendString:@"\n"];
    [c _write:out options:o level:0];
  }
}
- (NSData *)XMLDataWithOptions:(NSXMLNodeOptions)o {
  NSStringEncoding e = NSUTF8StringEncoding;
  if (_encoding) {
    const CFStringEncoding named = CFStringConvertIANACharSetNameToEncoding((CFStringRef)_encoding);
    if (named != kCFStringEncodingInvalidId) e = CFStringConvertEncodingToNSStringEncoding(named);
  }
  NSString *s = [self XMLStringWithOptions:o];
  NSData *d = [s dataUsingEncoding:e];
  if (d) return d;
  // Characters that the encoding does not have become numbers, which every encoding can write.
  NSMutableString *all = [NSMutableString string];
  [s enumerateSubstringsInRange:NSMakeRange(0, [s length]) options:NSStringEnumerationByComposedCharacterSequences usingBlock:^(NSString *part, NSRange r, NSRange around, BOOL *stop) {
    if ([part canBeConvertedToEncoding:e]) { [all appendString:part]; return; }
    NSData *wide = [part dataUsingEncoding:NSUTF32LittleEndianStringEncoding];
    const uint32_t *c = [wide bytes];
    for (NSUInteger i = 0; i < [wide length] / 4; i++) [all appendFormat:@"&#%u;", c[i]];
  }];
  return [all dataUsingEncoding:e] ?: [s dataUsingEncoding:NSUTF8StringEncoding];
}
- (NSData *)XMLData { return [self XMLDataWithOptions:0]; }
- (BOOL)validateAndReturnError:(NSError **)error {
  if (error) *error = xml_problem(NSXMLParserInternalError, @"Documents cannot be checked against a DTD.");
  return NO;
}
@end
