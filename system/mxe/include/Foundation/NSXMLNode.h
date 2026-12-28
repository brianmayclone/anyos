/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <Foundation/NSCollections.h>
#import <Foundation/NSString.h>
#import <Foundation/NSValues.h>

@class NSXMLDocument, NSXMLElement;

typedef NS_ENUM(NSUInteger, NSXMLNodeKind) {
  NSXMLInvalidKind, NSXMLDocumentKind, NSXMLElementKind, NSXMLAttributeKind, NSXMLNamespaceKind,
  NSXMLProcessingInstructionKind, NSXMLCommentKind, NSXMLTextKind, NSXMLDTDKind,
};
typedef NS_OPTIONS(NSUInteger, NSXMLNodeOptions) {
  NSXMLNodeOptionsNone = 0,
  NSXMLNodeIsCDATA = 1UL << 0,
  NSXMLNodeExpandEmptyElement = 1UL << 1,
  NSXMLNodeCompactEmptyElement = 1UL << 2,
  NSXMLNodeUseSingleQuotes = 1UL << 3,
  NSXMLNodeUseDoubleQuotes = 1UL << 4,
  NSXMLDocumentTidyHTML = 1UL << 9,
  NSXMLDocumentTidyXML = 1UL << 10,
  NSXMLDocumentValidate = 1UL << 13,
  NSXMLNodeLoadExternalEntitiesAlways = 1UL << 14,
  NSXMLNodeLoadExternalEntitiesSameOriginOnly = 1UL << 15,
  NSXMLDocumentXInclude = 1UL << 16,
  NSXMLNodePrettyPrint = 1UL << 17,
  NSXMLDocumentIncludeContentTypeDeclaration = 1UL << 18,
  NSXMLNodeLoadExternalEntitiesNever = 1UL << 19,
  NSXMLNodePreserveNamespaceOrder = 1UL << 20,
  NSXMLNodePreserveAttributeOrder = 1UL << 21,
  NSXMLNodePreserveEntities = 1UL << 22,
  NSXMLNodePreservePrefixes = 1UL << 23,
  NSXMLNodePreserveCDATA = 1UL << 24,
  NSXMLNodePreserveWhitespace = 1UL << 25,
  NSXMLNodePreserveDTD = 1UL << 26,
  NSXMLNodePreserveCharacterReferences = 1UL << 27,
};

/// A node of a tree. The tree belongs to these classes; libxml2 only reads
/// documents and answers XPath.
@interface NSXMLNode : NSObject <NSCopying> {
  NSXMLNodeKind _kind;
  NSUInteger _options;
  NSString *_name, *_uri;
  id _value;
  NSXMLNode *_parent; // not retained
  NSMutableArray *_children;
}
- (instancetype)initWithKind:(NSXMLNodeKind)kind;
- (instancetype)initWithKind:(NSXMLNodeKind)kind options:(NSXMLNodeOptions)options;
+ (id)document;
+ (id)documentWithRootElement:(NSXMLElement *)e;
+ (id)elementWithName:(NSString *)n;
+ (id)elementWithName:(NSString *)n URI:(NSString *)uri;
+ (id)elementWithName:(NSString *)n stringValue:(NSString *)s;
+ (id)elementWithName:(NSString *)n children:(NSArray<NSXMLNode *> *)c attributes:(NSArray<NSXMLNode *> *)a;
+ (id)attributeWithName:(NSString *)n stringValue:(NSString *)s;
+ (id)attributeWithName:(NSString *)n URI:(NSString *)uri stringValue:(NSString *)s;
+ (id)namespaceWithName:(NSString *)n stringValue:(NSString *)s;
+ (id)processingInstructionWithName:(NSString *)n stringValue:(NSString *)s;
+ (id)commentWithStringValue:(NSString *)s;
+ (id)textWithStringValue:(NSString *)s;
+ (NSString *)localNameForName:(NSString *)n;
+ (NSString *)prefixForName:(NSString *)n;
@property (readonly) NSXMLNodeKind kind;
@property (copy) NSString *name, *stringValue, *URI;
@property (retain) id objectValue;
@property (readonly, copy) NSString *localName, *prefix, *XPath, *XMLString;
@property (readonly) NSUInteger index, level, childCount;
@property (readonly, copy) NSArray<NSXMLNode *> *children;
@property (readonly, retain) NSXMLNode *parent, *previousSibling, *nextSibling, *previousNode, *nextNode;
@property (readonly, retain) NSXMLDocument *rootDocument;
- (NSXMLNode *)childAtIndex:(NSUInteger)i;
- (void)detach;
- (NSString *)XMLStringWithOptions:(NSXMLNodeOptions)options;
- (NSArray<NSXMLNode *> *)nodesForXPath:(NSString *)path error:(NSError **)error;
- (NSArray *)objectsForXQuery:(NSString *)query error:(NSError **)error;
- (NSArray *)objectsForXQuery:(NSString *)query constants:(NSDictionary<NSString *, id> *)c error:(NSError **)error;
@end

@interface NSXMLNode (NSXMLChildren)
- (void)insertChild:(NSXMLNode *)c atIndex:(NSUInteger)i;
- (void)insertChildren:(NSArray<NSXMLNode *> *)c atIndex:(NSUInteger)i;
- (void)removeChildAtIndex:(NSUInteger)i;
- (void)setChildren:(NSArray<NSXMLNode *> *)c;
- (void)addChild:(NSXMLNode *)c;
- (void)replaceChildAtIndex:(NSUInteger)i withNode:(NSXMLNode *)n;
@end

@interface NSXMLElement : NSXMLNode { NSMutableArray *_attributes, *_namespaces; }
- (instancetype)initWithName:(NSString *)n;
- (instancetype)initWithName:(NSString *)n URI:(NSString *)uri;
- (instancetype)initWithName:(NSString *)n stringValue:(NSString *)s;
- (instancetype)initWithXMLString:(NSString *)s error:(NSError **)error;
- (NSArray<NSXMLElement *> *)elementsForName:(NSString *)n;
- (NSArray<NSXMLElement *> *)elementsForLocalName:(NSString *)n URI:(NSString *)uri;
@property (copy) NSArray<NSXMLNode *> *attributes, *namespaces;
- (void)addAttribute:(NSXMLNode *)a;
- (void)removeAttributeForName:(NSString *)n;
- (void)setAttributesWithDictionary:(NSDictionary<NSString *, NSString *> *)d;
- (NSXMLNode *)attributeForName:(NSString *)n;
- (NSXMLNode *)attributeForLocalName:(NSString *)n URI:(NSString *)uri;
- (void)addNamespace:(NSXMLNode *)n;
- (void)removeNamespaceForPrefix:(NSString *)p;
- (NSXMLNode *)namespaceForPrefix:(NSString *)p;
- (NSXMLNode *)resolveNamespaceForName:(NSString *)n;
- (NSString *)resolvePrefixForNamespaceURI:(NSString *)uri;
- (void)normalizeAdjacentTextNodesPreservingCDATA:(BOOL)keep;
@end

typedef NS_ENUM(NSUInteger, NSXMLDocumentContentKind) { NSXMLDocumentXMLKind, NSXMLDocumentXHTMLKind, NSXMLDocumentHTMLKind, NSXMLDocumentTextKind };

@interface NSXMLDocument : NSXMLNode { NSString *_version, *_encoding, *_mime; BOOL _standalone; NSXMLDocumentContentKind _content; }
- (instancetype)initWithXMLString:(NSString *)s options:(NSXMLNodeOptions)options error:(NSError **)error;
- (instancetype)initWithContentsOfURL:(NSURL *)u options:(NSXMLNodeOptions)options error:(NSError **)error;
- (instancetype)initWithData:(NSData *)d options:(NSXMLNodeOptions)options error:(NSError **)error;
- (instancetype)initWithRootElement:(NSXMLElement *)e;
@property (copy) NSString *version, *characterEncoding, *MIMEType;
@property (getter=isStandalone) BOOL standalone;
@property NSXMLDocumentContentKind documentContentKind;
- (NSXMLElement *)rootElement;
- (void)setRootElement:(NSXMLElement *)e;
@property (readonly, copy) NSData *XMLData;
- (NSData *)XMLDataWithOptions:(NSXMLNodeOptions)options;
/// Documents cannot be checked against a DTD: the answer is always an error.
- (BOOL)validateAndReturnError:(NSError **)error;
@end
