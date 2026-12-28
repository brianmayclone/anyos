// NSXMLParser: tells its delegate what libxml2 finds, piece by piece.
#import "xml.h"

@interface NSXMLParser (Events)
- (void)_start:(const xmlChar *)local prefix:(const xmlChar *)prefix uri:(const xmlChar *)uri spaces:(int)ns list:(const xmlChar **)spaces attributes:(int)na list:(const xmlChar **)attributes;
- (void)_end:(const xmlChar *)local prefix:(const xmlChar *)prefix uri:(const xmlChar *)uri;
@end

static NSXMLParser *parser_of(void *c) { return ((xmlParserCtxtPtr)c)->_private; }
static NSString *text(const xmlChar *s, NSInteger n) { return [[[NSString alloc] initWithBytes:s length:n encoding:NSUTF8StringEncoding] autorelease]; }
static NSString *qualified(const xmlChar *prefix, const xmlChar *local) {
  return prefix ? [NSString stringWithFormat:@"%s:%s", (const char *)prefix, (const char *)local] : xml_string(local);
}

// Each message has a pool of its own: large files have many of them.
#define TELL(message, ...) @autoreleasepool { \
    NSXMLParser *p = parser_of(c); id d = [p delegate]; \
    if ([d respondsToSelector:@selector(message)]) { __VA_ARGS__; } }
static void characters(void *c, const xmlChar *s, int n) { TELL(parser:foundCharacters:, [d parser:p foundCharacters:text(s, n)]) }
static void whitespace(void *c, const xmlChar *s, int n) { TELL(parser:foundIgnorableWhitespace:, [d parser:p foundIgnorableWhitespace:text(s, n)]) }
static void comment(void *c, const xmlChar *s) { TELL(parser:foundComment:, [d parser:p foundComment:xml_string(s)]) }
static void instruction(void *c, const xmlChar *t, const xmlChar *s) {
  TELL(parser:foundProcessingInstructionWithTarget:data:, [d parser:p foundProcessingInstructionWithTarget:xml_string(t) data:xml_string(s)])
}
static void cdata(void *c, const xmlChar *s, int n) {
  if (![[parser_of(c) delegate] respondsToSelector:@selector(parser:foundCDATA:)]) { characters(c, s, n); return; }
  TELL(parser:foundCDATA:, [d parser:p foundCDATA:[NSData dataWithBytes:s length:n]])
}
static void start(void *c, const xmlChar *l, const xmlChar *p, const xmlChar *u, int ns, const xmlChar **s, int na, int defaults, const xmlChar **a) {
  @autoreleasepool { [parser_of(c) _start:l prefix:p uri:u spaces:ns list:s attributes:na list:a]; }
}
static void end(void *c, const xmlChar *l, const xmlChar *p, const xmlChar *u) {
  @autoreleasepool { [parser_of(c) _end:l prefix:p uri:u]; }
}

@implementation NSXMLParser
@synthesize delegate = _delegate, shouldProcessNamespaces = _namespaces, shouldReportNamespacePrefixes = _prefixes;
@synthesize shouldResolveExternalEntities = _external, externalEntityResolvingPolicy = _policy, parserError = _error;

- (id)initWithData:(NSData *)d {
  if ((self = [super init])) _data = [d copy];
  return self;
}
- (id)initWithContentsOfURL:(NSURL *)u {
  NSData *d = u ? [NSData dataWithContentsOfURL:u] : nil;
  if (!d) { [self release]; return nil; }
  if ((self = [self initWithData:d])) _place = [u copy];
  return self;
}
- (id)initWithStream:(NSInputStream *)s {
  if ((self = [super init])) _stream = [s retain];
  return self;
}
- (void)dealloc {
  [_data release];
  [_stream release];
  [_error release];
  [_mapped release];
  [_place release];
  [super dealloc];
}

- (void)_start:(const xmlChar *)local prefix:(const xmlChar *)prefix uri:(const xmlChar *)uri spaces:(int)ns list:(const xmlChar **)spaces attributes:(int)na list:(const xmlChar **)attributes {
  NSMutableDictionary *all = [NSMutableDictionary dictionary];
  NSMutableArray *mapped = [NSMutableArray array];
  for (int i = 0; i < ns; i++) {
    NSString *p = xml_string(spaces[2 * i]), *u = xml_string(spaces[2 * i + 1]) ?: @"";
    if (!_namespaces) [all setObject:u forKey:p ? [@"xmlns:" stringByAppendingString:p] : @"xmlns"];
    if (!_prefixes) continue;
    [mapped addObject:p ?: @""];
    if ([_delegate respondsToSelector:@selector(parser:didStartMappingPrefix:toURI:)]) [_delegate parser:self didStartMappingPrefix:p ?: @"" toURI:u];
  }
  [_mapped addObject:mapped];
  // Name, prefix, address, begin and end of the value.
  for (int i = 0; i < na; i++) {
    const xmlChar **a = attributes + 5 * i;
    [all setObject:text(a[3], a[4] - a[3]) ?: @"" forKey:qualified(a[1], a[0])];
  }
  if (![_delegate respondsToSelector:@selector(parser:didStartElement:namespaceURI:qualifiedName:attributes:)]) return;
  NSString *full = qualified(prefix, local);
  [_delegate parser:self didStartElement:_namespaces ? xml_string(local) : full namespaceURI:_namespaces ? xml_string(uri) ?: @"" : nil
      qualifiedName:_namespaces ? full : nil attributes:all];
}

- (void)_end:(const xmlChar *)local prefix:(const xmlChar *)prefix uri:(const xmlChar *)uri {
  NSString *full = qualified(prefix, local);
  if ([_delegate respondsToSelector:@selector(parser:didEndElement:namespaceURI:qualifiedName:)])
    [_delegate parser:self didEndElement:_namespaces ? xml_string(local) : full namespaceURI:_namespaces ? xml_string(uri) ?: @"" : nil qualifiedName:_namespaces ? full : nil];
  NSArray *mapped = [[[_mapped lastObject] retain] autorelease];
  if (mapped) [_mapped removeLastObject];
  if ([_delegate respondsToSelector:@selector(parser:didEndMappingPrefix:)])
    for (NSString *p in [mapped reverseObjectEnumerator]) [_delegate parser:self didEndMappingPrefix:p];
}

- (BOOL)_feed:(const struct xml_functions *)f {
  if (_data) {
    // In pieces, for the length of one is an int.
    const char *b = [_data bytes];
    const NSUInteger n = [_data length], most = 1 << 20;
    for (NSUInteger at = 0; at < n && !_stopped; at += most)
      if (f->xmlParseChunk(_context, b + at, (int)MIN(most, n - at), 0)) return NO;
  } else if (_stream) {
    if ([_stream streamStatus] == NSStreamStatusNotOpen) [_stream open];
    uint8_t b[16384];
    NSInteger n;
    while (!_stopped && (n = [_stream read:b maxLength:sizeof b]) != 0) {
      if (n < 0) {
        _error = [[_stream streamError] ?: xml_problem(NSXMLParserInternalError, @"The stream could not be read.") retain];
        return NO;
      }
      if (f->xmlParseChunk(_context, (char *)b, (int)n, 0)) return NO;
    }
  }
  return !_stopped && !f->xmlParseChunk(_context, NULL, 0, 1);
}

- (BOOL)parse {
  const struct xml_functions *f = xml_functions();
  if (_context) return NO; // asked by its own delegate
  [_error release];
  _error = nil;
  _stopped = NO;
  if (!f) { _error = [xml_problem(NSXMLParserInternalError, @"libxml2 is missing.") retain]; return NO; }
  // Declarations of entities and the document itself stay with libxml2.
  xmlSAXHandler h;
  memset(&h, 0, sizeof h);
  f->xmlSAXVersion(&h, 2);
  h.startElementNs = start;
  h.endElementNs = end;
  h.characters = characters;
  h.ignorableWhitespace = whitespace;
  h.comment = comment;
  h.processingInstruction = instruction;
  h.cdataBlock = cdata;
  xmlParserCtxtPtr c = f->xmlCreatePushParserCtxt(&h, NULL, NULL, 0, NULL);
  if (!c) { _error = [xml_problem(NSXMLParserOutOfMemoryError, @"Not enough memory.") retain]; return NO; }
  f->xmlCtxtUseOptions(c, XML_SAFE);
  c->_private = self;
  _context = c;
  [_mapped release];
  _mapped = [[NSMutableArray alloc] init];
  [[self retain] autorelease];
  BOOL good = NO;
  @try {
    if ([_delegate respondsToSelector:@selector(parserDidStartDocument:)]) [_delegate parserDidStartDocument:self];
    good = [self _feed:f];
    if (!good && !_error) _error = [_stopped ? xml_problem(NSXMLParserDelegateAbortedParseError, @"The program ended the reading.") : xml_error(f->xmlCtxtGetLastError(c)) retain];
    if (good && [_delegate respondsToSelector:@selector(parserDidEndDocument:)]) [_delegate parserDidEndDocument:self];
    if (!good && [_delegate respondsToSelector:@selector(parser:parseErrorOccurred:)]) [_delegate parser:self parseErrorOccurred:_error];
  } @finally {
    _line = [self lineNumber];
    _column = [self columnNumber];
    _context = NULL;
    if (c->myDoc) f->xmlFreeDoc(c->myDoc);
    c->myDoc = NULL;
    f->xmlFreeParserCtxt(c);
  }
  return good;
}
- (void)abortParsing {
  if (!_context || _stopped) return;
  _stopped = YES;
  xml_functions()->xmlStopParser(_context);
}
- (NSInteger)lineNumber { return _context ? xml_functions()->xmlSAX2GetLineNumber(_context) : _line; }
- (NSInteger)columnNumber { return _context ? xml_functions()->xmlSAX2GetColumnNumber(_context) : _column; }
- (NSString *)publicID { return nil; }
- (NSString *)systemID { return [_place absoluteString]; }
@end
