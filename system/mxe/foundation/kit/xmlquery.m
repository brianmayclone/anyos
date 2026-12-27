// XPath: libxml2 gets a copy of the tree whose nodes lead back to ours.
#import "xml.h"

static const xmlChar *chars(NSString *s) { return (const xmlChar *)[s ?: @"" UTF8String]; }

static xmlNs *space_of(const struct xml_functions *f, xmlDoc *doc, xmlNode *at, NSXMLNode *n) {
  NSString *uri = [n _space], *prefix = [n prefix];
  if (![uri length]) return NULL;
  const xmlChar *p = [prefix length] ? chars(prefix) : NULL;
  xmlNs *s = f->xmlSearchNs(doc, at, p);
  if (s && s->href && !strcmp((const char *)s->href, [uri UTF8String])) return s;
  return f->xmlNewNs(at, chars(uri), p) ?: s;
}

// The caller gets the error. Nothing is written to the terminal.
static void quiet(void *data, const xmlError *e) { }

/// Copies `n` below `parent`. `wanted` becomes the copy of `self_node`.
static void give(const struct xml_functions *f, xmlDoc *doc, xmlNode *parent, NSXMLNode *n, NSXMLNode *self_node, xmlNode **wanted) {
  xmlNode *made = NULL;
  switch ([n kind]) {
    case NSXMLElementKind: made = f->xmlNewDocNode(doc, NULL, chars([n localName]), NULL); break;
    case NSXMLTextKind: made = f->xmlNewDocText(doc, chars([n stringValue])); break;
    case NSXMLCommentKind: made = f->xmlNewDocComment(doc, chars([n stringValue])); break;
    case NSXMLProcessingInstructionKind: made = f->xmlNewDocPI(doc, chars([n name]), chars([n stringValue])); break;
    default: break;
  }
  if (!made) return;
  made->_private = n;
  // Texts next to each other become one, which then is the first of them.
  xmlNode *placed = f->xmlAddChild(parent, made);
  if (n == self_node) *wanted = placed;
  if ([n kind] != NSXMLElementKind) return;
  NSXMLElement *e = (NSXMLElement *)n;
  for (NSXMLNode *s in [e namespaces]) f->xmlNewNs(made, chars([s stringValue]), [[s name] length] ? chars([s name]) : NULL);
  f->xmlSetNs(made, space_of(f, doc, made, e));
  for (NSXMLNode *a in [e attributes]) {
    xmlAttr *p = f->xmlNewNsProp(made, space_of(f, doc, made, a), chars([a localName]), chars([a stringValue]));
    if (p) p->_private = a;
    if (a == self_node) *wanted = (xmlNode *)p;
  }
  for (NSXMLNode *c in [e children]) give(f, doc, made, c, self_node, wanted);
}

@implementation NSXMLNode (Query)
- (NSArray *)_evaluate:(NSString *)path error:(NSError **)error {
  if (error) *error = nil;
  const struct xml_functions *f = xml_functions();
  xmlDoc *doc = f && path ? f->xmlNewDoc((const xmlChar *)"1.0") : NULL;
  if (!doc) {
    if (error) *error = xml_problem(NSXMLParserInternalError, @"The path could not be read.");
    return nil;
  }
  NSMutableArray *found = nil;
  @autoreleasepool {
    NSXMLNode *top = self;
    while ([top parent]) top = [top parent];
    xmlNode *here = [top kind] == NSXMLDocumentKind && top == self ? (xmlNode *)doc : NULL;
    if ([top kind] == NSXMLDocumentKind) {
      doc->_private = top;
      for (NSXMLNode *c in [top children]) give(f, doc, (xmlNode *)doc, c, self, &here);
    } else give(f, doc, (xmlNode *)doc, top, self, &here);
    xmlXPathContextPtr c = here ? f->xmlXPathNewContext(doc) : NULL;
    if (c) {
      c->node = here;
      c->error = quiet;
      // The prefixes that count where the search begins, inner ones first. A document takes those of its root.
      NSXMLNode *e = [self kind] == NSXMLDocumentKind ? [(NSXMLDocument *)self rootElement] : [self kind] == NSXMLElementKind ? self : [self parent];
      NSMutableSet *known = [NSMutableSet set];
      for (; [e kind] == NSXMLElementKind; e = [e parent])
        for (NSXMLNode *s in [(NSXMLElement *)e namespaces]) {
          if (![[s name] length] || [known containsObject:[s name]]) continue;
          [known addObject:[s name]];
          f->xmlXPathRegisterNs(c, chars([s name]), chars([s stringValue]));
        }
      xmlXPathObjectPtr r = f->xmlXPathEval(chars(path), c);
      if (r) found = [[NSMutableArray alloc] init];
      if (r && r->type == XPATH_NODESET) {
        for (int i = 0; r->nodesetval && i < r->nodesetval->nodeNr; i++) {
          xmlNode *n = r->nodesetval->nodeTab[i];
          if (n->type == XML_NAMESPACE_DECL)
            [found addObject:[NSXMLNode namespaceWithName:xml_string(((xmlNs *)n)->prefix) ?: @"" stringValue:xml_string(((xmlNs *)n)->href)]];
          else if (n->_private) [found addObject:(id)n->_private];
        }
      } else if (r && r->type == XPATH_BOOLEAN) [found addObject:@(r->boolval != 0)];
      else if (r && r->type == XPATH_NUMBER) [found addObject:@(r->floatval)];
      else if (r && r->type == XPATH_STRING) [found addObject:xml_string(r->stringval) ?: @""];
      if (r) f->xmlXPathFreeObject(r);
      f->xmlXPathFreeContext(c);
    }
  }
  f->xmlFreeDoc(doc);
  if (!found && error) *error = xml_problem(NSXMLParserInternalError, [NSString stringWithFormat:@"'%@' is not a path that can be followed.", path]);
  return [found autorelease];
}
- (NSArray *)nodesForXPath:(NSString *)path error:(NSError **)error {
  NSArray *all = [self _evaluate:path error:error];
  if (![all count] || [[all objectAtIndex:0] isKindOfClass:[NSXMLNode class]]) return all;
  // A number or a text is no node.
  return @[];
}
// Of XQuery only what is XPath as well.
- (NSArray *)objectsForXQuery:(NSString *)q error:(NSError **)error { return [self _evaluate:q error:error]; }
- (NSArray *)objectsForXQuery:(NSString *)q constants:(NSDictionary *)c error:(NSError **)error {
  if (![c count]) return [self _evaluate:q error:error];
  if (error) *error = xml_problem(NSXMLParserInternalError, @"Queries with constants are not supported.");
  return nil;
}
@end
