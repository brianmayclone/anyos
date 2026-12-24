/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSString.h>
@class NSAppleEventDescriptor;
@interface NSScriptCommand : NSObject { id _direct; NSDictionary *_arguments; int _error; NSString *_errorText; }
@property (retain) id directParameter;
@property (copy) NSDictionary *arguments;
@property (readonly, copy) NSDictionary *evaluatedArguments;
@property int scriptErrorNumber;
@property (copy) NSString *scriptErrorString;
+ (NSScriptCommand *)currentCommand;
- (id)performDefaultImplementation;
- (id)executeCommand;
@end
