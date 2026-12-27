// Documents as a tree (NSXMLDocument), piece by piece (NSXMLParser), and XPath.
#import <Foundation/Foundation.h>
#include <stdio.h>
static int checks, failures;
#define CHECK(c) do { checks++; if (!(c)) { failures++; printf("xmltree: line %d: %s\n", __LINE__, #c); } } while (0)
#define SAME(a, b) do { checks++; id a_ = (a), b_ = (b); if (!(a_ == b_ || [a_ isEqual:b_])) { failures++; printf("xmltree: line %d: %s is '%s'\n", __LINE__, #a, [[a_ description] UTF8String]); } } while (0)

// The kind of list in which programs look for a newer version of themselves.
static NSString *const FEED = @"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<rss version=\"2.0\" xmlns:s=\"http://example.org/updates\">\n  <channel>\n    <title>Größe &amp; Maß</title>\n"
    "    <item><title>2.0</title><s:notes xml:lang=\"en\">new</s:notes><s:notes xml:lang=\"de\">neu</s:notes><enclosure url=\"https://example.org/a.zip?x=1&amp;y=2\" s:version=\"200\" length=\"12\"/></item>\n"
    "    <item><title>1.0</title><description><![CDATA[<b>old</b>]]></description><enclosure url=\"https://example.org/b.zip\" s:version=\"100\"/></item>\n  </channel>\n</rss>";

static void feed(void) {
  NSError *e = nil;
  NSXMLDocument *d = [[NSXMLDocument alloc] initWithData:[FEED dataUsingEncoding:NSUTF8StringEncoding] options:0 error:&e];
  CHECK(d && !e); SAME(d.version, @"1.0"); SAME(d.characterEncoding, @"utf-8"); SAME(d.rootElement.name, @"rss");
  NSArray *items = [d nodesForXPath:@"/rss/channel/item" error:&e];
  CHECK(items.count == 2 && !e); if (items.count != 2) return;
  NSXMLElement *first = items[0], *box = [first elementsForName:@"enclosure"].firstObject;
  CHECK(first.childCount == 4 && first.parent.childCount == 3 && first.level == 3 && first.index == 1 && first.nextSibling == items[1] && first.rootDocument == d);
  SAME([box attributeForName:@"url"].stringValue, @"https://example.org/a.zip?x=1&y=2"); SAME([box attributeForName:@"s:version"].stringValue, @"200");
  SAME([box attributeForName:@"s:version"].URI, @"http://example.org/updates"); SAME([box attributeForName:@"s:version"].localName, @"version"); SAME([box attributeForName:@"url"].URI, nil);
  CHECK([box attributeForLocalName:@"version" URI:@"http://example.org/updates"] == [box attributeForName:@"s:version"]);
  SAME([[d nodesForXPath:@"rss/channel/title" error:nil].firstObject stringValue], @"Größe & Maß");
  SAME([[first nodesForXPath:@"s:notes[@xml:lang='de']" error:nil].firstObject stringValue], @"neu");
  SAME([[items[1] nodesForXPath:@"description" error:nil].firstObject stringValue], @"<b>old</b>");
  CHECK([first nodesForXPath:@"enclosure/@url" error:nil].firstObject == [box attributeForName:@"url"]);
  CHECK([first nodesForXPath:@".." error:nil].firstObject == first.parent && [first nodesForXPath:@"nothing" error:&e].count == 0 && !e);
  SAME([d objectsForXQuery:@"count(//item)" error:nil].firstObject, @2); CHECK([d nodesForXPath:@"count(//item)" error:nil].count == 0);
  CHECK(![d nodesForXPath:@"//[" error:&e] && e);
  SAME(box.XPath, @"/rss[1]/channel[1]/item[1]/enclosure[1]"); CHECK([d nodesForXPath:box.XPath error:nil].firstObject == box); SAME([box attributeForName:@"url"].XPath, @"/rss[1]/channel[1]/item[1]/enclosure[1]/@url");
}

static void changes(void) {
  NSXMLElement *root = [NSXMLNode elementWithName:@"list"]; NSXMLDocument *d = [NSXMLNode documentWithRootElement:root];
  SAME(d.XMLString, @"<list></list>"); d.version = @"1.0"; d.characterEncoding = @"UTF-8"; SAME(d.XMLString, @"<?xml version=\"1.0\" encoding=\"UTF-8\"?><list></list>");
  SAME([root XMLStringWithOptions:NSXMLNodeCompactEmptyElement], @"<list/>");
  NSXMLElement *a = [NSXMLElement elementWithName:@"a" stringValue:@"1 < 2 & \"3\""]; [a addAttribute:[NSXMLNode attributeWithName:@"n" stringValue:@"\"x\"\n<"]]; [root addChild:a];
  SAME(root.XMLString, @"<list><a n=\"&quot;x&quot;&#10;&lt;\">1 &lt; 2 &amp; \"3\"</a></list>");
  NSXMLElement *again = [[NSXMLElement alloc] initWithXMLString:root.XMLString error:nil]; SAME([again elementsForName:@"a"].firstObject.stringValue, @"1 < 2 & \"3\""); SAME([[again elementsForName:@"a"].firstObject attributeForName:@"n"].stringValue, @"\"x\"\n<");
  CHECK(!again.parent && !again.rootDocument);
  BOOL thrown = NO; @try { [d.rootElement addChild:a]; } @catch (NSException *x) { thrown = YES; } CHECK(thrown);
  thrown = NO; @try { [a addChild:root]; } @catch (NSException *x) { thrown = YES; } CHECK(thrown);
  [root insertChild:[NSXMLNode commentWithStringValue:@" c "] atIndex:0]; [root addChild:[NSXMLNode elementWithName:@"b"]];
  SAME([root XMLStringWithOptions:NSXMLNodePrettyPrint], @"<list>\n    <!-- c -->\n    <a n=\"&quot;x&quot;&#10;&lt;\">1 &lt; 2 &amp; \"3\"</a>\n    <b></b>\n</list>");
  NSXMLElement *copy = [root copy]; CHECK(copy != root && !copy.parent && [copy.XMLString isEqual:root.XMLString]); [a detach]; CHECK(!a.parent && root.childCount == 2 && copy.childCount == 3);
  CHECK(root.nextNode == [root childAtIndex:0] && [root childAtIndex:1].previousNode == [root childAtIndex:0] && ![root childAtIndex:1].nextNode);
  [a setAttributesWithDictionary:@{@"n": @"1"}]; [a addAttribute:[NSXMLNode attributeWithName:@"n" stringValue:@"2"]]; CHECK(a.attributes.count == 1); SAME([a attributeForName:@"n"].stringValue, @"2"); [a removeAttributeForName:@"n"]; CHECK(!a.attributes);
  a.stringValue = @"new"; SAME(a.XMLString, @"<a>new</a>"); a.children = @[[NSXMLNode textWithStringValue:@"x"], [NSXMLNode textWithStringValue:@"y"]]; [a normalizeAdjacentTextNodesPreservingCDATA:NO]; CHECK(a.childCount == 1); SAME(a.stringValue, @"xy");
  NSXMLNode *section = [[NSXMLNode alloc] initWithKind:NSXMLTextKind options:NSXMLNodeIsCDATA]; section.stringValue = @"a]]>b"; SAME(section.XMLString, @"<![CDATA[a]]]]><![CDATA[>b]]>");
  NSXMLElement *space = [NSXMLNode elementWithName:@"q:e"]; SAME(space.URI, nil); [space addNamespace:[NSXMLNode namespaceWithName:@"q" stringValue:@"urn:q"]]; SAME(space.URI, @"urn:q"); SAME(space.prefix, @"q"); SAME(space.XMLString, @"<q:e xmlns:q=\"urn:q\"></q:e>");
  CHECK([space nodesForXPath:@"self::q:e" error:nil].firstObject == space);
  d = [[NSXMLDocument alloc] initWithXMLString:@"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>ä€</a>" options:0 error:nil]; const char want[] = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xe4&#8364;</a>"; SAME(d.XMLData, [NSData dataWithBytes:want length:sizeof want - 1]);
  SAME([[NSXMLDocument alloc] initWithData:d.XMLData options:0 error:nil].rootElement.stringValue, @"ä€");
  d = [[NSXMLDocument alloc] initWithXMLString:@"<a> <b/> <![CDATA[<]]></a>" options:NSXMLNodePreserveWhitespace | NSXMLNodePreserveCDATA error:nil]; SAME(d.rootElement.XMLString, @"<a> <b></b> <![CDATA[<]]></a>");
  d = [[NSXMLDocument alloc] initWithXMLString:@"<p>one<br>two" options:NSXMLDocumentTidyHTML error:nil]; SAME([[d nodesForXPath:@"//p" error:nil].firstObject stringValue], @"onetwo");
  NSXMLNode *kept; @autoreleasepool { NSXMLDocument *gone = [[NSXMLDocument alloc] initWithXMLString:@"<a><b/></a>" options:0 error:nil]; kept = [gone.rootElement childAtIndex:0]; } CHECK(!kept.parent && [kept.name isEqual:@"b"]);
}

@interface Listener : NSObject <NSXMLParserDelegate> @property (strong) NSMutableString *seen; @property int stopAt; @property BOOL sections; @end
@implementation Listener
- (id)init { self = [super init]; _seen = [NSMutableString string]; return self; }
- (BOOL)respondsToSelector:(SEL)s { return s == @selector(parser:foundCDATA:) ? _sections : [super respondsToSelector:s]; }
- (void)parserDidStartDocument:(NSXMLParser *)p { [_seen appendString:@"["]; }
- (void)parserDidEndDocument:(NSXMLParser *)p { [_seen appendString:@"]"]; }
- (void)parser:(NSXMLParser *)p didStartElement:(NSString *)n namespaceURI:(NSString *)u qualifiedName:(NSString *)q attributes:(NSDictionary *)a {
  [_seen appendFormat:@"<%@|%@|%@", n, u, q]; for (NSString *k in [a.allKeys sortedArrayUsingSelector:@selector(compare:)]) [_seen appendFormat:@" %@=%@", k, a[k]]; [_seen appendString:@">"];
  if (_stopAt && !--_stopAt) [p abortParsing];
}
- (void)parser:(NSXMLParser *)p didEndElement:(NSString *)n namespaceURI:(NSString *)u qualifiedName:(NSString *)q { [_seen appendFormat:@"</%@>", n]; }
- (void)parser:(NSXMLParser *)p didStartMappingPrefix:(NSString *)x toURI:(NSString *)u { [_seen appendFormat:@"+%@", x]; }
- (void)parser:(NSXMLParser *)p didEndMappingPrefix:(NSString *)x { [_seen appendFormat:@"-%@", x]; }
- (void)parser:(NSXMLParser *)p foundCharacters:(NSString *)s { [_seen appendString:s]; }
- (void)parser:(NSXMLParser *)p foundComment:(NSString *)s { [_seen appendFormat:@"!%@", s]; }
- (void)parser:(NSXMLParser *)p foundCDATA:(NSData *)d { [_seen appendFormat:@"{%lu}", (unsigned long)d.length]; }
- (void)parser:(NSXMLParser *)p foundProcessingInstructionWithTarget:(NSString *)t data:(NSString *)d { [_seen appendFormat:@"?%@ %@", t, d]; }
- (void)parser:(NSXMLParser *)p parseErrorOccurred:(NSError *)e { [_seen appendFormat:@"E%ld", (long)e.code]; }
@end

static NSString *listen(NSString *s, void (^set)(NSXMLParser *, Listener *), BOOL good) {
  NSXMLParser *p = [[NSXMLParser alloc] initWithData:[s dataUsingEncoding:NSUTF8StringEncoding]]; Listener *l = [Listener new]; p.delegate = l; if (set) set(p, l);
  CHECK([p parse] == good); CHECK(good == !p.parserError); return l.seen;
}
static void pieces(void) {
  NSString *s = @"<a x='1' xmlns:q='urn:q'><q:b q:y='&lt;2'>ä&amp;</q:b><!--c--><?t d?><![CDATA[<>]]></a>";
  SAME(listen(s, nil, YES), @"[<a|(null)|(null) x=1 xmlns:q=urn:q><q:b|(null)|(null) q:y=<2>ä&</q:b>!c?t d<></a>]");
  SAME(listen(s, ^(NSXMLParser *p, Listener *l) { p.shouldProcessNamespaces = p.shouldReportNamespacePrefixes = YES; l.sections = YES; }, YES), @"[+q<a||a x=1><b|urn:q|q:b q:y=<2>ä&</b>!c?t d{2}</a>-q]");
  SAME(listen(@"<a><b></a>", nil, NO), @"[<a|(null)|(null)><b|(null)|(null)>E76"); SAME(listen(s, ^(NSXMLParser *p, Listener *l) { l.stopAt = 1; }, NO), @"[<a|(null)|(null) x=1 xmlns:q=urn:q>E512");
  SAME(listen(@"<!DOCTYPE a [<!ENTITY e 'own'>]><a>&e;</a>", nil, YES), @"[<a|(null)|(null)>own</a>]");
  // A long document in a stream arrives whole.
  NSMutableString *many = [NSMutableString stringWithString:@"<l>"]; for (int i = 0; i < 20000; i++) [many appendFormat:@"<i>%d</i>", i]; [many appendString:@"</l>"];
  NSXMLParser *p = [[NSXMLParser alloc] initWithStream:[NSInputStream inputStreamWithData:[many dataUsingEncoding:NSUTF8StringEncoding]]]; Listener *l = [Listener new]; p.delegate = l; CHECK([p parse] && [l.seen componentsSeparatedByString:@"</i>"].count == 20001);
}

// Neither a file nor an endless entity gets in.
static void safety(void) {
  NSString *secret = [NSTemporaryDirectory() stringByAppendingPathComponent:@"xmltree-secret.txt"]; [@"SECRET" writeToFile:secret atomically:NO encoding:NSUTF8StringEncoding error:nil];
  NSString *s = [NSString stringWithFormat:@"<!DOCTYPE a [<!ENTITY e SYSTEM \"file://%@\">]><a>x&e;</a>", secret];
  NSXMLDocument *d = [[NSXMLDocument alloc] initWithXMLString:s options:NSXMLNodeLoadExternalEntitiesAlways error:nil]; CHECK([d.XMLString rangeOfString:@"SECRET"].length == 0);
  NSXMLParser *p = [[NSXMLParser alloc] initWithData:[s dataUsingEncoding:NSUTF8StringEncoding]]; Listener *l = [Listener new]; p.delegate = l; p.shouldResolveExternalEntities = YES; [p parse]; CHECK([l.seen rangeOfString:@"SECRET"].length == 0);
  [[NSFileManager defaultManager] removeItemAtPath:secret error:nil];
  NSMutableString *bomb = [NSMutableString stringWithString:@"<!DOCTYPE a [<!ENTITY e0 'aaaaaaaaaaaaaaaaaaaa'>"]; for (int i = 1; i < 12; i++) { [bomb appendFormat:@"<!ENTITY e%d '", i]; for (int k = 0; k < 10; k++) [bomb appendFormat:@"&e%d;", i - 1]; [bomb appendString:@"'>"]; } [bomb appendString:@"]><a>&e11;</a>"];
  NSError *e = nil; CHECK(![[NSXMLDocument alloc] initWithXMLString:bomb options:0 error:&e] && e);
  e = nil; CHECK(![[NSXMLDocument alloc] initWithXMLString:@"<a>" options:0 error:&e] && [e.domain isEqual:NSXMLParserErrorDomain] && e.localizedDescription.length); CHECK(![[NSXMLDocument alloc] initWithData:[NSData data] options:0 error:&e] && e.code == NSXMLParserEmptyDocumentError);
  CHECK(![[NSXMLDocument alloc] initWithContentsOfURL:[NSURL fileURLWithPath:@"/nothing.xml"] options:0 error:&e] && e); CHECK(![[NSXMLParser alloc] initWithContentsOfURL:[NSURL fileURLWithPath:@"/nothing.xml"]]);
}

int main(void) {
  @autoreleasepool { feed(); changes(); pieces(); safety(); }
  printf("xmltree: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
