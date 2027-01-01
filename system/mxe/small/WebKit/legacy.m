// The older view for web pages, with one frame. It shows no pages either: each
// load is reported to the delegate as failed.
#import <AppKit/AppKit.h>

@class WebFrame;
@interface NSObject (MXELegacyWebDelegate)
- (void)webView:(id)v didStartProvisionalLoadForFrame:(WebFrame *)f;
- (void)webView:(id)v didFailProvisionalLoadWithError:(NSError *)e forFrame:(WebFrame *)f;
@end

// Interface files connect the outlets before awakeFromNib. A view must not keep
// its owning controller alive through a delegate.
@interface WebView : NSView
@property (nonatomic, weak) IBOutlet id frameLoadDelegate, UIDelegate, policyDelegate, resourceLoadDelegate, downloadDelegate;
@property (nonatomic, retain) id preferences;
@property (nonatomic, copy) NSString *preferencesIdentifier, *customUserAgent, *applicationNameForUserAgent, *groupName, *mainFrameURL;
@property (nonatomic, assign) NSWindow *hostWindow;
@property (nonatomic) float textSizeMultiplier;
@property (nonatomic) BOOL drawsBackground, shouldCloseWithWindow, maintainsBackForwardList;
@property (nonatomic, readonly) WebFrame *mainFrame;
@end

@interface WebFrame : NSObject { @public __weak WebView *_view; NSURL *_url; }
@end
@implementation WebFrame
- (void)dealloc { [_url release]; [super dealloc]; }
- (WebView *)webView { return _view; }
- (NSString *)name { return @""; }
- (id)frameView { return nil; }
- (id)dataSource { return nil; }
- (id)provisionalDataSource { return nil; }
- (id)DOMDocument { return nil; }
- (id)windowObject { return nil; }
- (WebFrame *)parentFrame { return nil; }
- (NSArray *)childFrames { return [NSArray array]; }
- (WebFrame *)findFrameNamed:(NSString *)n { return [n isEqual:@"_self"] || [n isEqual:@"_top"] || [n isEqual:@"_parent"] ? self : nil; }
- (void)_fail:(NSURL *)u {
  [_url autorelease];
  _url = [u copy];
  WebView *v = _view;
  if (!v) return;
  dispatch_async(dispatch_get_main_queue(), ^{
    id d = [v frameLoadDelegate];
    if ([d respondsToSelector:@selector(webView:didStartProvisionalLoadForFrame:)]) [d webView:v didStartProvisionalLoadForFrame:self];
    NSDictionary *why = [NSDictionary dictionaryWithObjectsAndKeys:@"Web pages in macOS apps are not available in anyOS yet.", NSLocalizedDescriptionKey, u, @"NSErrorFailingURLKey", nil];
    d = [v frameLoadDelegate];
    if ([d respondsToSelector:@selector(webView:didFailProvisionalLoadWithError:forFrame:)]) [d webView:v didFailProvisionalLoadWithError:[NSError errorWithDomain:NSURLErrorDomain code:-1 userInfo:why] forFrame:self];
  });
}
- (void)loadRequest:(NSURLRequest *)r { [self _fail:[r URL]]; }
- (void)loadHTMLString:(NSString *)s baseURL:(NSURL *)u { [self _fail:u]; }
- (void)loadAlternateHTMLString:(NSString *)s baseURL:(NSURL *)u forUnreachableURL:(NSURL *)f { [self _fail:f]; }
- (void)loadData:(NSData *)d MIMEType:(NSString *)t textEncodingName:(NSString *)e baseURL:(NSURL *)u { [self _fail:u]; }
- (void)reload { if (_url) [self _fail:_url]; }
- (void)stopLoading { }
@end

@implementation WebView { WebFrame *_main; }
+ (void)registerURLSchemeAsLocal:(NSString *)s { }
+ (void)registerViewClass:(Class)v representationClass:(Class)r forMIMEType:(NSString *)t { }
+ (BOOL)canShowMIMEType:(NSString *)t { return NO; }
+ (BOOL)canShowMIMETypeAsHTML:(NSString *)t { return NO; }
+ (NSArray *)MIMETypesShownAsHTML { return [NSArray array]; }
- (void)_begin { _main = [[WebFrame alloc] init]; _main->_view = self; _textSizeMultiplier = 1; _drawsBackground = _maintainsBackForwardList = YES; }
- (id)initWithFrame:(NSRect)r { if ((self = [super initWithFrame:r])) [self _begin]; return self; }
- (id)initWithFrame:(NSRect)r frameName:(NSString *)f groupName:(NSString *)g { if ((self = [self initWithFrame:r])) [self setGroupName:g]; return self; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c]) && !_main) [self _begin]; return self; }
- (void)dealloc {
  [_main release]; [_preferences release]; [_preferencesIdentifier release]; [_customUserAgent release];
  [_applicationNameForUserAgent release]; [_groupName release];
  [super dealloc];
}
- (WebFrame *)mainFrame { return _main; }
- (WebFrame *)selectedFrame { return nil; }
- (NSString *)mainFrameTitle { return @""; }
- (NSString *)mainFrameURL { return _main->_url ? [_main->_url absoluteString] : @""; }
- (void)setMainFrameURL:(NSString *)u { if (u) [_main _fail:[NSURL URLWithString:u]]; }
- (id)mainFrameDocument { return nil; }
- (id)windowScriptObject { return nil; }
- (id)backForwardList { return nil; }
- (NSString *)stringByEvaluatingJavaScriptFromString:(NSString *)s { return @""; }
- (NSString *)userAgentForURL:(NSURL *)u { return _customUserAgent ? _customUserAgent : @""; }
- (double)estimatedProgress { return 0; }
- (BOOL)isLoading { return NO; }
- (BOOL)canGoBack { return NO; }
- (BOOL)canGoForward { return NO; }
- (BOOL)goBack { return NO; }
- (BOOL)goForward { return NO; }
- (void)goBack:(id)s { }
- (void)goForward:(id)s { }
- (void)reload:(id)s { [_main reload]; }
- (void)reloadFromOrigin:(id)s { [_main reload]; }
- (void)stopLoading:(id)s { }
- (BOOL)canMakeTextLarger { return NO; }
- (BOOL)canMakeTextSmaller { return NO; }
- (BOOL)canMakeTextStandardSize { return NO; }
- (void)makeTextLarger:(id)s { }
- (void)makeTextSmaller:(id)s { }
- (void)makeTextStandardSize:(id)s { }
- (BOOL)searchFor:(NSString *)t direction:(BOOL)f caseSensitive:(BOOL)c wrap:(BOOL)w { return NO; }
- (void)close { [self setFrameLoadDelegate:nil]; [self setUIDelegate:nil]; [self setPolicyDelegate:nil]; [self setResourceLoadDelegate:nil]; [self setDownloadDelegate:nil]; }
@end
