// Views for web pages. They do not show pages yet: each page that a program
// loads is reported as failed, which programs answer with their own message.
#import <AppKit/AppKit.h>
#define NAME(k, v) NSString *const k = @v;
NAME(WKWebsiteDataTypeCookies, "WKWebsiteDataTypeCookies") NAME(WKWebsiteDataTypeDiskCache, "WKWebsiteDataTypeDiskCache") NAME(WKWebsiteDataTypeMemoryCache, "WKWebsiteDataTypeMemoryCache") NAME(WKWebsiteDataTypeLocalStorage, "WKWebsiteDataTypeLocalStorage") NAME(WKErrorDomain, "WKErrorDomain")

// Older interface files connect WebView outlets before awakeFromNib.
// A view must not keep its owning controller alive through the delegate.
@interface WebView : NSView
@property (nonatomic, weak) id frameLoadDelegate;
@end
@implementation WebView
@end

@interface WKUserScript : NSObject @property (nonatomic, readonly, copy) NSString *source; @property (nonatomic, readonly) NSInteger injectionTime; @property (nonatomic, readonly, getter=isForMainFrameOnly) BOOL forMainFrameOnly; @end
// Programs count on descriptions that live as long as the program, as those of WebKit do.
static NSError *web_error(NSInteger code, NSString *what) { return [NSError errorWithDomain:WKErrorDomain code:code userInfo:[NSDictionary dictionaryWithObject:what forKey:NSLocalizedDescriptionKey]]; }

@implementation WKUserScript
- (id)initWithSource:(NSString *)s injectionTime:(NSInteger)t forMainFrameOnly:(BOOL)y { if ((self = [super init])) { _source = [s copy]; _injectionTime = t; _forMainFrameOnly = y; } return self; }
- (void)dealloc { [_source release]; [super dealloc]; }
@end
@interface WKUserContentController : NSObject { NSMutableArray *_scripts; NSMutableDictionary *_handlers; } @end
@implementation WKUserContentController
- (id)init { if ((self = [super init])) { _scripts = [[NSMutableArray alloc] init]; _handlers = [[NSMutableDictionary alloc] init]; } return self; }
- (void)dealloc { [_scripts release]; [_handlers release]; [super dealloc]; }
- (NSArray *)userScripts { return [[_scripts copy] autorelease]; } - (void)addUserScript:(WKUserScript *)s { if (s) [_scripts addObject:s]; } - (void)removeAllUserScripts { [_scripts removeAllObjects]; }
- (void)addScriptMessageHandler:(id)h name:(NSString *)n { if (h && n) [_handlers setObject:h forKey:n]; } - (void)removeScriptMessageHandlerForName:(NSString *)n { if (n) [_handlers removeObjectForKey:n]; }
- (void)addContentRuleList:(id)l { } - (void)removeAllContentRuleLists { }
@end
@interface WKContentRuleListStore : NSObject @end
@implementation WKContentRuleListStore
+ (id)defaultStore { static id s; static dispatch_once_t once; dispatch_once(&once, ^{ s = [[self alloc] init]; }); return s; }
- (void)compileContentRuleListForIdentifier:(NSString *)i encodedContentRuleList:(NSString *)l completionHandler:(void (^)(id, NSError *))f { f(nil, web_error(6, @"The content rules could not be used")); }
- (void)lookUpContentRuleListForIdentifier:(NSString *)i completionHandler:(void (^)(id, NSError *))f { f(nil, web_error(7, @"The content rules could not be used")); }
@end
@interface WKPreferences : NSObject @property (nonatomic) BOOL javaScriptEnabled, javaScriptCanOpenWindowsAutomatically, tabFocusesLinks; @property (nonatomic) CGFloat minimumFontSize; @end
@implementation WKPreferences
- (id)init { if ((self = [super init])) _javaScriptEnabled = YES; return self; }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { } - (id)valueForUndefinedKey:(NSString *)k { return nil; }
@end
@interface WKWebsiteDataStore : NSObject @end
@implementation WKWebsiteDataStore
+ (id)defaultDataStore { static id s; static dispatch_once_t once; dispatch_once(&once, ^{ s = [[self alloc] init]; }); return s; } + (id)nonPersistentDataStore { return [[[self alloc] init] autorelease]; }
+ (NSSet *)allWebsiteDataTypes { return [NSSet setWithObjects:WKWebsiteDataTypeCookies, WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache, WKWebsiteDataTypeLocalStorage, nil]; }
- (BOOL)isPersistent { return self == [WKWebsiteDataStore defaultDataStore]; } - (id)httpCookieStore { return nil; }
- (void)fetchDataRecordsOfTypes:(NSSet *)t completionHandler:(void (^)(NSArray *))f { f(@[]); }
- (void)removeDataOfTypes:(NSSet *)t forDataRecords:(NSArray *)r completionHandler:(void (^)(void))f { f(); } - (void)removeDataOfTypes:(NSSet *)t modifiedSince:(NSDate *)d completionHandler:(void (^)(void))f { f(); }
@end
@interface WKWebViewConfiguration : NSObject <NSCopying> @property (nonatomic, retain) WKUserContentController *userContentController; @property (nonatomic, retain) WKPreferences *preferences; @property (nonatomic, retain) WKWebsiteDataStore *websiteDataStore; @property (nonatomic, retain) id processPool; @property (nonatomic, copy) NSString *applicationNameForUserAgent; @property (nonatomic) BOOL suppressesIncrementalRendering; @property (nonatomic) NSUInteger mediaTypesRequiringUserActionForPlayback; @end
@implementation WKWebViewConfiguration { NSMutableDictionary *_schemes; }
- (id)init { if ((self = [super init])) { _userContentController = [[WKUserContentController alloc] init]; _preferences = [[WKPreferences alloc] init]; _websiteDataStore = [[WKWebsiteDataStore defaultDataStore] retain]; _schemes = [[NSMutableDictionary alloc] init]; } return self; }
- (void)dealloc { [_userContentController release]; [_preferences release]; [_websiteDataStore release]; [_processPool release]; [_applicationNameForUserAgent release]; [_schemes release]; [super dealloc]; }
- (id)copyWithZone:(NSZone *)z { WKWebViewConfiguration *c = [[WKWebViewConfiguration alloc] init]; [c setUserContentController:_userContentController]; [c setPreferences:_preferences]; [c setWebsiteDataStore:_websiteDataStore]; [c setProcessPool:_processPool]; [c setApplicationNameForUserAgent:_applicationNameForUserAgent]; [c->_schemes addEntriesFromDictionary:_schemes]; return c; }
- (void)setURLSchemeHandler:(id)h forURLScheme:(NSString *)s { if (h && s) [_schemes setObject:h forKey:s]; } - (id)urlSchemeHandlerForURLScheme:(NSString *)s { return s ? [_schemes objectForKey:s] : nil; }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { } - (id)valueForUndefinedKey:(NSString *)k { return nil; }
@end
@interface WKNavigation : NSObject @end
@implementation WKNavigation @end
@interface NSObject (MXEWebDelegate) - (void)webView:(id)v didStartProvisionalNavigation:(id)n; - (void)webView:(id)v didFailProvisionalNavigation:(id)n withError:(NSError *)e; @end

@interface WKWebView : NSView @property (nonatomic, assign) id navigationDelegate, UIDelegate; @property (nonatomic, readonly, copy) WKWebViewConfiguration *configuration; @property (nonatomic, copy) NSString *customUserAgent; @property (nonatomic) CGFloat magnification, pageZoom; @property (nonatomic) BOOL allowsMagnification, allowsBackForwardNavigationGestures, allowsLinkPreview, inspectable; @end
@implementation WKWebView { NSURL *_url; }
- (id)initWithFrame:(NSRect)r configuration:(WKWebViewConfiguration *)c { if ((self = [super initWithFrame:r])) { _configuration = c ? [c copy] : [[WKWebViewConfiguration alloc] init]; _magnification = _pageZoom = 1; } return self; }
- (id)initWithFrame:(NSRect)r { return [self initWithFrame:r configuration:nil]; }
- (void)dealloc { [_configuration release]; [_customUserAgent release]; [_url release]; [super dealloc]; }
- (WKNavigation *)_fail:(NSURL *)u {
  [_url autorelease]; _url = [u copy];
  WKNavigation *n = [[[WKNavigation alloc] init] autorelease];
  dispatch_async(dispatch_get_main_queue(), ^{
    id d = [self navigationDelegate];
    if ([d respondsToSelector:@selector(webView:didStartProvisionalNavigation:)]) [d webView:self didStartProvisionalNavigation:n];
    NSDictionary *why = [NSDictionary dictionaryWithObjectsAndKeys:@"Web pages in macOS apps are not available in anyOS yet.", NSLocalizedDescriptionKey, u, @"NSErrorFailingURLKey", nil];
    if ([d respondsToSelector:@selector(webView:didFailProvisionalNavigation:withError:)]) [d webView:self didFailProvisionalNavigation:n withError:[NSError errorWithDomain:NSURLErrorDomain code:-1 userInfo:why]];
  });
  return n;
}
- (WKNavigation *)loadRequest:(NSURLRequest *)r { return [self _fail:[r URL]]; } - (WKNavigation *)loadHTMLString:(NSString *)s baseURL:(NSURL *)u { return [self _fail:u]; } - (WKNavigation *)loadFileURL:(NSURL *)u allowingReadAccessToURL:(NSURL *)r { return [self _fail:u]; }
- (WKNavigation *)loadData:(NSData *)d MIMEType:(NSString *)t characterEncodingName:(NSString *)e baseURL:(NSURL *)u { return [self _fail:u]; }
- (WKNavigation *)reload { return _url ? [self _fail:_url] : nil; } - (WKNavigation *)reloadFromOrigin { return [self reload]; } - (void)stopLoading { } - (WKNavigation *)goBack { return nil; } - (WKNavigation *)goForward { return nil; }
- (NSURL *)URL { return _url; } - (NSString *)title { return @""; } - (BOOL)isLoading { return NO; } - (double)estimatedProgress { return 0; } - (BOOL)canGoBack { return NO; } - (BOOL)canGoForward { return NO; } - (BOOL)hasOnlySecureContent { return NO; }
- (void)setMagnification:(CGFloat)m centeredAtPoint:(NSPoint)p { [self setMagnification:m]; }
- (void)evaluateJavaScript:(NSString *)s completionHandler:(void (^)(id, NSError *))f { if (f) { NSError *e = web_error(4, @"A JavaScript exception occurred"); dispatch_async(dispatch_get_main_queue(), ^{ f(nil, e); }); } }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { } - (id)valueForUndefinedKey:(NSString *)k { return nil; }
@end
