/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <Foundation/NSStream.h>
#import <Foundation/NSValues.h>

@class NSXMLParser;
FOUNDATION_EXPORT NSErrorDomain const NSXMLParserErrorDomain;
/// All other codes are those of libxml2.
typedef NS_ENUM(NSInteger, NSXMLParserError) {
  NSXMLParserInternalError = 1, NSXMLParserOutOfMemoryError = 2, NSXMLParserDocumentStartError = 3, NSXMLParserEmptyDocumentError = 4,
  NSXMLParserPrematureDocumentEndError = 5, NSXMLParserTagNameMismatchError = 76, NSXMLParserDelegateAbortedParseError = 512,
};
typedef NS_ENUM(NSUInteger, NSXMLParserExternalEntityResolvingPolicy) {
  NSXMLParserResolveExternalEntitiesNever, NSXMLParserResolveExternalEntitiesNoNetwork,
  NSXMLParserResolveExternalEntitiesSameOriginOnly, NSXMLParserResolveExternalEntitiesAlways,
};

@protocol NSXMLParserDelegate <NSObject>
@optional
- (void)parserDidStartDocument:(NSXMLParser *)p;
- (void)parserDidEndDocument:(NSXMLParser *)p;
- (void)parser:(NSXMLParser *)p didStartElement:(NSString *)n namespaceURI:(NSString *)uri qualifiedName:(NSString *)q attributes:(NSDictionary<NSString *, NSString *> *)a;
- (void)parser:(NSXMLParser *)p didEndElement:(NSString *)n namespaceURI:(NSString *)uri qualifiedName:(NSString *)q;
- (void)parser:(NSXMLParser *)p didStartMappingPrefix:(NSString *)prefix toURI:(NSString *)uri;
- (void)parser:(NSXMLParser *)p didEndMappingPrefix:(NSString *)prefix;
- (void)parser:(NSXMLParser *)p foundCharacters:(NSString *)s;
- (void)parser:(NSXMLParser *)p foundIgnorableWhitespace:(NSString *)s;
- (void)parser:(NSXMLParser *)p foundProcessingInstructionWithTarget:(NSString *)t data:(NSString *)d;
- (void)parser:(NSXMLParser *)p foundComment:(NSString *)s;
- (void)parser:(NSXMLParser *)p foundCDATA:(NSData *)d;
- (void)parser:(NSXMLParser *)p parseErrorOccurred:(NSError *)e;
@end

/// Entities outside of the document are never loaded, whatever the policy says.
@interface NSXMLParser : NSObject {
  NSData *_data;
  NSInputStream *_stream;
  id<NSXMLParserDelegate> _delegate; // not retained
  NSError *_error;
  void *_context;
  NSMutableArray *_mapped; // prefixes that began with each open element
  NSURL *_place;
  NSInteger _line, _column;
  NSXMLParserExternalEntityResolvingPolicy _policy;
  BOOL _namespaces, _prefixes, _external, _stopped;
}
- (instancetype)initWithContentsOfURL:(NSURL *)u;
- (instancetype)initWithData:(NSData *)d;
- (instancetype)initWithStream:(NSInputStream *)s;
@property (assign) id<NSXMLParserDelegate> delegate;
@property BOOL shouldProcessNamespaces, shouldReportNamespacePrefixes, shouldResolveExternalEntities;
@property NSXMLParserExternalEntityResolvingPolicy externalEntityResolvingPolicy;
- (BOOL)parse;
- (void)abortParsing;
@property (readonly, copy) NSError *parserError;
@property (readonly) NSInteger lineNumber, columnNumber;
@property (readonly, copy) NSString *publicID, *systemID;
@end
