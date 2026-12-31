/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#import <Foundation/NSString.h>
#import <Foundation/NSCollections.h>
@class NSURL;
typedef FourCharCode AEKeyword, AEEventClass, AEEventID, DescType;
struct AEDesc;
// A value that programs send each other: a text, a number, a list or a record.
@interface NSAppleEventDescriptor : NSObject <NSCopying> { id _value; NSMutableArray *_list; NSMutableDictionary *_parts; DescType _type;
    AEEventClass _eventClass; AEEventID _eventID; struct AEDesc *_native;
}
+ (NSAppleEventDescriptor *)nullDescriptor;
+ (NSAppleEventDescriptor *)listDescriptor;
+ (NSAppleEventDescriptor *)recordDescriptor;
+ (NSAppleEventDescriptor *)descriptorWithString:(NSString *)s;
+ (NSAppleEventDescriptor *)descriptorWithInt32:(SInt32)n;
+ (NSAppleEventDescriptor *)descriptorWithBoolean:(Boolean)y;
+ (NSAppleEventDescriptor *)descriptorWithFileURL:(NSURL *)u;
- (nullable NSURL *)fileURLValue; - (NSData *)data; - (nullable NSAppleEventDescriptor *)coerceToDescriptorType:(DescType)t;
- (instancetype)initListDescriptor;
- (instancetype)initRecordDescriptor;
- (instancetype)initWithAEDescNoCopy:(const struct AEDesc *)d;
@property (readonly) const struct AEDesc *aeDesc;
@property (readonly) AEEventClass eventClass;
@property (readonly) AEEventID eventID;
@property (readonly) DescType descriptorType;
@property (readonly, copy) NSString *stringValue;
@property (readonly) SInt32 int32Value;
@property (readonly) Boolean booleanValue;
@property (readonly) NSInteger numberOfItems;
- (NSAppleEventDescriptor *)descriptorAtIndex:(NSInteger)i;
- (void)insertDescriptor:(NSAppleEventDescriptor *)d atIndex:(NSInteger)i;
- (void)removeDescriptorAtIndex:(NSInteger)i;
- (NSAppleEventDescriptor *)descriptorForKeyword:(AEKeyword)k;
- (void)setDescriptor:(NSAppleEventDescriptor *)d forKeyword:(AEKeyword)k;
- (NSAppleEventDescriptor *)paramDescriptorForKeyword:(AEKeyword)k;
- (void)setParamDescriptor:(NSAppleEventDescriptor *)d forKeyword:(AEKeyword)k;
@end
@interface NSAppleEventManager : NSObject { NSMutableDictionary *_handlers; NSAppleEventDescriptor *_event, *_reply; }
+ (NSAppleEventManager *)sharedAppleEventManager;
- (void)setEventHandler:(id)o andSelector:(SEL)s forEventClass:(AEEventClass)c andEventID:(AEEventID)i;
- (void)removeEventHandlerForEventClass:(AEEventClass)c andEventID:(AEEventID)i;
@property (readonly, retain) NSAppleEventDescriptor *currentAppleEvent, *currentReplyAppleEvent;
@end

FOUNDATION_EXPORT NSString *const NSAppleScriptErrorMessage, *const NSAppleScriptErrorNumber, *const NSAppleScriptErrorAppName, *const NSAppleScriptErrorBriefMessage, *const NSAppleScriptErrorRange;
@interface NSAppleScript : NSObject { NSString *_source; }
- (instancetype)initWithSource:(NSString *)s;
- (instancetype)initWithContentsOfURL:(NSURL *)u error:(NSDictionary **)e;
@property (readonly, copy) NSString *source;
@property (readonly, getter=isCompiled) BOOL compiled;
- (BOOL)compileAndReturnError:(NSDictionary **)e;
- (NSAppleEventDescriptor *)executeAndReturnError:(NSDictionary **)e;
@end
