/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSPlaces.h>
@interface NSURLQueryItem : NSObject <NSCopying> { NSString *_name, *_value; }
+ (instancetype)queryItemWithName:(NSString *)n value:(NSString *)v;
- (instancetype)initWithName:(NSString *)n value:(NSString *)v;
@property (readonly) NSString *name, *value;
@end
@interface NSURLComponents : NSObject <NSCopying> { NSString *_part[7]; NSNumber *_port; }
+ (instancetype)componentsWithString:(NSString *)s;
+ (instancetype)componentsWithURL:(NSURL *)u resolvingAgainstBaseURL:(BOOL)r;
- (instancetype)initWithString:(NSString *)s;
- (instancetype)initWithURL:(NSURL *)u resolvingAgainstBaseURL:(BOOL)r;
@property (readonly, copy) NSURL *URL;
@property (readonly, copy) NSString *string;
- (NSURL *)URLRelativeToURL:(NSURL *)base;
@property (copy) NSString *scheme, *user, *password, *host, *path, *query, *fragment;
@property (copy) NSString *percentEncodedUser, *percentEncodedPassword, *percentEncodedHost, *percentEncodedPath, *percentEncodedQuery, *percentEncodedFragment;
@property (copy) NSNumber *port;
@property (copy) NSArray<NSURLQueryItem *> *queryItems, *percentEncodedQueryItems;
@end
