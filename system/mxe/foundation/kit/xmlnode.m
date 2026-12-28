// NSXMLNode and NSXMLElement: the tree and its text.
#import "xml.h"

#define NODE(k) [[[NSXMLNode alloc] initWithKind:k] autorelease]

void xml_escape(NSMutableString *out, NSString *s, unichar quote) {
  NSUInteger from = 0, n = [s length];
  for (NSUInteger i = 0; i < n; i++) {
    NSString *r = nil;
    const unichar c = [s characterAtIndex:i];
    if (c == '&') r = @"&amp;";
    else if (c == '<') r = @"&lt;";
    else if (c == '>') r = @"&gt;";
    else if (c == '\r') r = @"&#13;";
    else if (quote && c == quote) r = quote == '"' ? @"&quot;" : @"&apos;";
    // An attribute would come back with spaces in their place.
    else if (quote && c == '\n') r = @"&#10;";
    else if (quote && c == '\t') r = @"&#9;";
    if (!r) continue;
    [out appendString:[s substringWithRange:NSMakeRange(from, i - from)]];
    [out appendString:r];
    from = i + 1;
  }
  [out appendString:from ? [s substringFromIndex:from] : s ?: @""];
}

static void line(NSMutableString *out, NSUInteger level) {
  [out appendString:@"\n"];
  for (NSUInteger i = 0; i < level; i++) [out appendString:@"    "];
}

@implementation NSXMLNode
- (id)init { return [self initWithKind:NSXMLInvalidKind]; }
- (id)initWithKind:(NSXMLNodeKind)k { return [self initWithKind:k options:0]; }
- (id)initWithKind:(NSXMLNodeKind)k options:(NSXMLNodeOptions)o {
  Class c = k == NSXMLElementKind ? [NSXMLElement class] : k == NSXMLDocumentKind ? [NSXMLDocument class] : Nil;
  if (c && ![self isKindOfClass:c]) {
    [self release];
    return [[c alloc] initWithKind:k options:o];
  }
  if (!(self = [super init])) return nil;
  _kind = k;
  _options = o;
  if (k == NSXMLElementKind || k == NSXMLDocumentKind) _children = [[NSMutableArray alloc] init];
  return self;
}
- (void)dealloc {
  for (NSXMLNode *c in _children) [c _adopt:nil];
  [_children release];
  [_name release];
  [_uri release];
  [_value release];
  [super dealloc];
}

+ (id)document { return [[[NSXMLDocument alloc] init] autorelease]; }
+ (id)documentWithRootElement:(NSXMLElement *)e { return [[[NSXMLDocument alloc] initWithRootElement:e] autorelease]; }
+ (id)elementWithName:(NSString *)n { return [[[NSXMLElement alloc] initWithName:n] autorelease]; }
+ (id)elementWithName:(NSString *)n URI:(NSString *)uri { return [[[NSXMLElement alloc] initWithName:n URI:uri] autorelease]; }
+ (id)elementWithName:(NSString *)n stringValue:(NSString *)s { return [[[NSXMLElement alloc] initWithName:n stringValue:s] autorelease]; }
+ (id)elementWithName:(NSString *)n children:(NSArray *)c attributes:(NSArray *)a {
  NSXMLElement *e = [self elementWithName:n];
  [e setChildren:c];
  [e setAttributes:a];
  return e;
}
static id named(NSXMLNodeKind k, NSString *n, NSString *s) {
  NSXMLNode *a = NODE(k);
  [a setName:n];
  [a setStringValue:s];
  return a;
}
+ (id)attributeWithName:(NSString *)n stringValue:(NSString *)s { return named(NSXMLAttributeKind, n, s); }
+ (id)attributeWithName:(NSString *)n URI:(NSString *)uri stringValue:(NSString *)s {
  NSXMLNode *a = named(NSXMLAttributeKind, n, s);
  [a setURI:uri];
  return a;
}
+ (id)namespaceWithName:(NSString *)n stringValue:(NSString *)s { return named(NSXMLNamespaceKind, n, s); }
+ (id)processingInstructionWithName:(NSString *)n stringValue:(NSString *)s { return named(NSXMLProcessingInstructionKind, n, s); }
+ (id)commentWithStringValue:(NSString *)s { return named(NSXMLCommentKind, nil, s); }
+ (id)textWithStringValue:(NSString *)s { return named(NSXMLTextKind, nil, s); }

+ (NSString *)localNameForName:(NSString *)n {
  const NSRange r = [n rangeOfString:@":"];
  return r.length ? [n substringFromIndex:NSMaxRange(r)] : n;
}
+ (NSString *)prefixForName:(NSString *)n {
  const NSRange r = [n rangeOfString:@":"];
  return r.length ? [n substringToIndex:r.location] : @"";
}

- (NSXMLNodeKind)kind { return _kind; }
- (NSString *)name { return _name; }
- (void)setName:(NSString *)n {
  n = [n copy];
  [_name release];
  _name = n;
}
- (NSString *)localName { return _name ? [NSXMLNode localNameForName:_name] : nil; }
- (NSString *)prefix { return _name ? [NSXMLNode prefixForName:_name] : nil; }
- (void)setURI:(NSString *)u {
  u = [u copy];
  [_uri release];
  _uri = u;
}
- (NSString *)_space {
  if (_uri || (_kind != NSXMLElementKind && _kind != NSXMLAttributeKind)) return _uri;
  NSString *p = [self prefix];
  // The default is only for elements.
  if (_kind == NSXMLAttributeKind && ![p length]) return nil;
  if ([p isEqual:@"xml"]) return @"http://www.w3.org/XML/1998/namespace";
  for (NSXMLNode *e = _kind == NSXMLElementKind ? self : _parent; [e kind] == NSXMLElementKind; e = [e parent]) {
    NSString *u = [[(NSXMLElement *)e namespaceForPrefix:p] stringValue];
    if (u) return [u length] ? u : nil;
  }
  return nil;
}
- (NSString *)URI { return [self _space]; }

- (id)objectValue { return _children ? [self stringValue] : _value; }
- (void)setObjectValue:(id)v {
  if (_children) { [self setStringValue:[v description]]; return; }
  [v retain];
  [_value release];
  _value = v;
}
- (void)_gather:(NSMutableString *)out {
  for (NSXMLNode *c in _children) {
    if ([c kind] == NSXMLElementKind) [c _gather:out];
    else if ([c kind] == NSXMLTextKind) [out appendString:[c stringValue]];
  }
}
- (NSString *)stringValue {
  if (_children) {
    NSMutableString *all = [NSMutableString string];
    [self _gather:all];
    return all;
  }
  return !_value ? @"" : [_value isKindOfClass:[NSString class]] ? _value : [_value description];
}
- (void)setStringValue:(NSString *)s {
  if (_children) [self setChildren:[s length] ? @[[NSXMLNode textWithStringValue:s]] : nil];
  else [self setObjectValue:[[s copy] autorelease]];
}

// The tree.
- (void)_adopt:(NSXMLNode *)p { _parent = p; }
- (NSXMLNode *)parent { return _parent; }
- (NSXMLDocument *)rootDocument {
  NSXMLNode *n = self;
  while ([n parent]) n = [n parent];
  return [n kind] == NSXMLDocumentKind ? (NSXMLDocument *)n : nil;
}
- (NSUInteger)level {
  NSUInteger l = 0;
  for (NSXMLNode *n = _parent; n; n = [n parent]) l++;
  return l;
}
- (NSArray *)_brothers {
  if (_kind == NSXMLAttributeKind) return [(NSXMLElement *)_parent attributes];
  return _kind == NSXMLNamespaceKind ? [(NSXMLElement *)_parent namespaces] : [_parent children];
}
- (NSUInteger)index {
  const NSUInteger i = [[self _brothers] indexOfObjectIdenticalTo:self];
  return i == NSNotFound ? 0 : i;
}
- (NSUInteger)childCount { return [_children count]; }
- (NSArray *)children { return [_children count] ? [[_children copy] autorelease] : nil; }
- (NSXMLNode *)childAtIndex:(NSUInteger)i {
  if (i >= [_children count]) OUT_OF_RANGE(i, [_children count]);
  return [_children objectAtIndex:i];
}
- (NSXMLNode *)_neighbor:(NSInteger)step {
  if (!_parent || _kind == NSXMLAttributeKind || _kind == NSXMLNamespaceKind) return nil;
  NSArray *all = [self _brothers];
  const NSInteger i = (NSInteger)[self index] + step;
  return i >= 0 && i < (NSInteger)[all count] ? [all objectAtIndex:i] : nil;
}
- (NSXMLNode *)previousSibling { return [self _neighbor:-1]; }
- (NSXMLNode *)nextSibling { return [self _neighbor:1]; }
- (NSXMLNode *)nextNode {
  if ([_children count]) return [_children objectAtIndex:0];
  for (NSXMLNode *n = self; n; n = [n parent]) {
    NSXMLNode *next = [n nextSibling];
    if (next) return next;
  }
  return nil;
}
- (NSXMLNode *)previousNode {
  NSXMLNode *n = [self previousSibling];
  if (!n) return [_parent kind] == NSXMLDocumentKind ? nil : _parent;
  while ([n childCount]) n = [n childAtIndex:[n childCount] - 1];
  return n;
}
- (void)_drop:(NSXMLNode *)c {
  const NSUInteger i = [_children indexOfObjectIdenticalTo:c];
  if (i != NSNotFound) [self removeChildAtIndex:i];
}
- (void)detach { [[self retain] autorelease]; [_parent _drop:self]; }

- (void)insertChild:(NSXMLNode *)c atIndex:(NSUInteger)i {
  CHECK_NIL(c);
  if (!_children) _MXERaise(NSInternalInconsistencyException, @"This kind of node has no children");
  if (i > [_children count]) OUT_OF_RANGE(i, [_children count]);
  if ([c parent]) _MXERaise(NSInternalInconsistencyException, @"Cannot add a child that has a parent; detach or copy first");
  for (NSXMLNode *n = self; n; n = [n parent])
    if (n == c) _MXERaise(NSInternalInconsistencyException, @"A node cannot be its own child");
  [_children insertObject:c atIndex:i];
  [c _adopt:self];
}
- (void)insertChildren:(NSArray *)all atIndex:(NSUInteger)i { for (NSXMLNode *c in all) [self insertChild:c atIndex:i++]; }
- (void)addChild:(NSXMLNode *)c { [self insertChild:c atIndex:[_children count]]; }
- (void)removeChildAtIndex:(NSUInteger)i {
  if (i >= [_children count]) OUT_OF_RANGE(i, [_children count]);
  [[_children objectAtIndex:i] _adopt:nil];
  [_children removeObjectAtIndex:i];
}
- (void)setChildren:(NSArray *)all {
  all = [[all copy] autorelease];
  while ([_children count]) [self removeChildAtIndex:[_children count] - 1];
  [self insertChildren:all atIndex:0];
}
- (void)replaceChildAtIndex:(NSUInteger)i withNode:(NSXMLNode *)n {
  [self removeChildAtIndex:i];
  [self insertChild:n atIndex:i];
}

- (id)copyWithZone:(NSZone *)z {
  NSXMLNode *n = [[[self class] alloc] initWithKind:_kind options:_options];
  [n setName:_name];
  [n setURI:_uri];
  if (_children) for (NSXMLNode *c in _children) [n addChild:[[c copy] autorelease]];
  else [n setObjectValue:_value];
  return n;
}

/// Where it is, such as /list[1]/entry[2]/@name.
- (NSString *)XPath {
  if (_kind == NSXMLDocumentKind) return @"/";
  NSString *step = _kind == NSXMLElementKind ? _name : _kind == NSXMLTextKind ? @"text()" : _kind == NSXMLCommentKind ? @"comment()" : @"processing-instruction()";
  NSString *above = !_parent || [_parent kind] == NSXMLDocumentKind ? @"" : [_parent XPath];
  if (_kind == NSXMLAttributeKind) return [NSString stringWithFormat:@"%@/@%@", above, _name];
  if (_kind == NSXMLNamespaceKind) return [NSString stringWithFormat:@"%@/namespace::%@", above, _name];
  if (!_parent) return step;
  NSUInteger place = 0;
  for (NSXMLNode *b in [_parent children]) {
    if ([b kind] == _kind && (_kind != NSXMLElementKind || [[b name] isEqual:_name])) place++;
    if (b == self) break;
  }
  return [NSString stringWithFormat:@"%@/%@[%lu]", above, step, (unsigned long)place];
}

// The text.
- (void)_write:(NSMutableString *)out options:(NSUInteger)o level:(NSUInteger)level {
  NSString *s = [self stringValue];
  o |= _options;
  const unichar quote = o & NSXMLNodeUseSingleQuotes ? '\'' : '"';
  switch (_kind) {
    case NSXMLTextKind:
      if (!(o & NSXMLNodeIsCDATA)) { xml_escape(out, s, 0); break; }
      // The end of a section cannot be in it: two sections share it.
      [out appendFormat:@"<![CDATA[%@]]>", [s stringByReplacingOccurrencesOfString:@"]]>" withString:@"]]]]><![CDATA[>"]];
      break;
    case NSXMLCommentKind: [out appendFormat:@"<!--%@-->", s]; break;
    case NSXMLProcessingInstructionKind: [out appendFormat:[s length] ? @"<?%@ %@?>" : @"<?%@?>", _name, s]; break;
    case NSXMLAttributeKind:
    case NSXMLNamespaceKind:
      if (_kind == NSXMLAttributeKind) [out appendString:_name ?: @""];
      else [out appendString:[_name length] ? [@"xmlns:" stringByAppendingString:_name] : @"xmlns"];
      [out appendFormat:@"=%C", quote];
      xml_escape(out, s, quote);
      [out appendFormat:@"%C", quote];
      break;
    default: break;
  }
}
- (NSString *)XMLStringWithOptions:(NSXMLNodeOptions)o {
  NSMutableString *out = [NSMutableString string];
  [self _write:out options:o level:0];
  return out;
}
- (NSString *)XMLString { return [self XMLStringWithOptions:0]; }
- (NSString *)description { return [self XMLString]; }
@end

@implementation NSXMLElement
- (id)initWithKind:(NSXMLNodeKind)k options:(NSXMLNodeOptions)o { return [super initWithKind:NSXMLElementKind options:o]; }
- (id)init { return [self initWithKind:NSXMLElementKind options:0]; }
- (id)initWithName:(NSString *)n { return [self initWithName:n URI:nil]; }
- (id)initWithName:(NSString *)n URI:(NSString *)uri {
  if (!(self = [self init])) return nil;
  [self setName:n];
  [self setURI:uri];
  return self;
}
- (id)initWithName:(NSString *)n stringValue:(NSString *)s {
  if ((self = [self initWithName:n]) && s) [self setStringValue:s];
  return self;
}
- (id)initWithXMLString:(NSString *)s error:(NSError **)error {
  NSXMLDocument *d = [[[NSXMLDocument alloc] initWithXMLString:s options:NSXMLNodePreserveWhitespace error:error] autorelease];
  NSXMLElement *e = [[d rootElement] retain];
  [e detach];
  [self release];
  return (id)e;
}
- (void)dealloc {
  for (NSXMLNode *a in _attributes) [a _adopt:nil];
  for (NSXMLNode *n in _namespaces) [n _adopt:nil];
  [_attributes release];
  [_namespaces release];
  [super dealloc];
}
- (id)copyWithZone:(NSZone *)z {
  NSXMLElement *e = [super copyWithZone:z];
  for (NSXMLNode *n in _namespaces) [e addNamespace:[[n copy] autorelease]];
  for (NSXMLNode *a in _attributes) [e addAttribute:[[a copy] autorelease]];
  return e;
}

- (NSArray *)elementsForName:(NSString *)n {
  NSMutableArray *found = [NSMutableArray array];
  for (NSXMLNode *c in _children) if ([c kind] == NSXMLElementKind && [[c name] isEqual:n]) [found addObject:c];
  return found;
}
static BOOL is_named(NSXMLNode *n, NSString *local, NSString *uri) {
  NSString *own = [n _space];
  return [[n localName] isEqual:[NSXMLNode localNameForName:local]] && (own == uri || [own isEqual:uri]);
}
- (NSArray *)elementsForLocalName:(NSString *)n URI:(NSString *)uri {
  NSMutableArray *found = [NSMutableArray array];
  for (NSXMLNode *c in _children) if ([c kind] == NSXMLElementKind && is_named(c, n, uri)) [found addObject:c];
  return found;
}

- (NSArray *)attributes { return [_attributes count] ? [[_attributes copy] autorelease] : nil; }
- (NSArray *)namespaces { return [_namespaces count] ? [[_namespaces copy] autorelease] : nil; }
static NSXMLNode *of_name(NSArray *all, NSString *n) {
  for (NSXMLNode *a in all) if ([[a name] ?: @"" isEqual:n ?: @""]) return a;
  return nil;
}
/// Adds to one of the two lists. A node with the same name goes.
- (void)_add:(NSXMLNode *)a to:(NSMutableArray **)list {
  CHECK_NIL(a);
  if ([a parent]) _MXERaise(NSInternalInconsistencyException, @"Cannot add a node that has a parent; detach or copy first");
  if (!*list) *list = [[NSMutableArray alloc] init];
  NSXMLNode *old = of_name(*list, [a name]);
  [old _adopt:nil];
  if (old) [*list replaceObjectAtIndex:[*list indexOfObjectIdenticalTo:old] withObject:a];
  else [*list addObject:a];
  [a _adopt:self];
}
- (void)_remove:(NSXMLNode *)a from:(NSMutableArray *)list {
  if (!a) return;
  [a _adopt:nil];
  [list removeObjectIdenticalTo:a];
}
- (void)_drop:(NSXMLNode *)c {
  if ([c kind] == NSXMLAttributeKind) [self _remove:c from:_attributes];
  else if ([c kind] == NSXMLNamespaceKind) [self _remove:c from:_namespaces];
  else [super _drop:c];
}
- (void)addAttribute:(NSXMLNode *)a { [self _add:a to:&_attributes]; }
- (void)removeAttributeForName:(NSString *)n { [self _remove:of_name(_attributes, n) from:_attributes]; }
- (void)setAttributes:(NSArray *)all {
  all = [[all copy] autorelease];
  while ([_attributes count]) [self _remove:[_attributes lastObject] from:_attributes];
  for (NSXMLNode *a in all) [self addAttribute:a];
}
- (void)setAttributesWithDictionary:(NSDictionary *)d {
  [self setAttributes:nil];
  for (NSString *n in d) [self addAttribute:[NSXMLNode attributeWithName:n stringValue:[d objectForKey:n]]];
}
- (NSXMLNode *)attributeForName:(NSString *)n { return of_name(_attributes, n); }
- (NSXMLNode *)attributeForLocalName:(NSString *)n URI:(NSString *)uri {
  for (NSXMLNode *a in _attributes) if (is_named(a, n, uri)) return a;
  return nil;
}
- (void)addNamespace:(NSXMLNode *)n { [self _add:n to:&_namespaces]; }
- (void)removeNamespaceForPrefix:(NSString *)p { [self _remove:of_name(_namespaces, p) from:_namespaces]; }
- (void)setNamespaces:(NSArray *)all {
  all = [[all copy] autorelease];
  while ([_namespaces count]) [self _remove:[_namespaces lastObject] from:_namespaces];
  for (NSXMLNode *n in all) [self addNamespace:n];
}
- (NSXMLNode *)namespaceForPrefix:(NSString *)p { return of_name(_namespaces, p); }
- (NSXMLNode *)resolveNamespaceForName:(NSString *)n {
  NSString *p = [NSXMLNode prefixForName:n];
  for (NSXMLNode *e = self; [e kind] == NSXMLElementKind; e = [e parent]) {
    NSXMLNode *found = [(NSXMLElement *)e namespaceForPrefix:p];
    if (found) return found;
  }
  return nil;
}
- (NSString *)resolvePrefixForNamespaceURI:(NSString *)uri {
  for (NSXMLNode *e = self; [e kind] == NSXMLElementKind; e = [e parent])
    for (NSXMLNode *n in [(NSXMLElement *)e namespaces])
      if ([[n stringValue] isEqual:uri]) return [n name] ?: @"";
  return nil;
}
- (void)normalizeAdjacentTextNodesPreservingCDATA:(BOOL)keep {
  for (NSUInteger i = 0; i < [_children count]; i++) {
    NSXMLNode *c = [_children objectAtIndex:i], *before = i ? [_children objectAtIndex:i - 1] : nil;
    if ([c kind] == NSXMLElementKind) [(NSXMLElement *)c normalizeAdjacentTextNodesPreservingCDATA:keep];
    if ([c kind] != NSXMLTextKind || (keep && c->_options & NSXMLNodeIsCDATA)) continue;
    const BOOL joins = [before kind] == NSXMLTextKind && !(keep && before->_options & NSXMLNodeIsCDATA);
    if (joins) [before setStringValue:[[before stringValue] stringByAppendingString:[c stringValue]]];
    if (joins || ![[c stringValue] length]) [self removeChildAtIndex:i--];
  }
}

- (void)_write:(NSMutableString *)out options:(NSUInteger)o level:(NSUInteger)level {
  [out appendFormat:@"<%@", _name ?: @""];
  for (NSArray *list in @[_namespaces ?: @[], _attributes ?: @[]])
    for (NSXMLNode *a in list) {
      [out appendString:@" "];
      [a _write:out options:o level:0];
    }
  if (![_children count]) {
    const BOOL compact = (_options | o) & NSXMLNodeCompactEmptyElement && !(_options & NSXMLNodeExpandEmptyElement);
    if (compact) [out appendString:@"/>"];
    else [out appendFormat:@"></%@>", _name ?: @""];
    return;
  }
  [out appendString:@">"];
  // Lines between the children would change a text.
  BOOL lines = (o & NSXMLNodePrettyPrint) != 0;
  for (NSXMLNode *c in _children) if ([c kind] == NSXMLTextKind) lines = NO;
  for (NSXMLNode *c in _children) {
    if (lines) line(out, level + 1);
    [c _write:out options:lines ? o : o & ~NSXMLNodePrettyPrint level:level + 1];
  }
  if (lines) line(out, level);
  [out appendFormat:@"</%@>", _name ?: @""];
}
@end
