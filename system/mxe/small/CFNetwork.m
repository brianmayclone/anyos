// Proxies: anyOS has none in its settings, so every address is reached directly.
#import <Foundation/Foundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCFNetworkProxiesExceptionsList, "ExceptionsList") NAME(kCFNetworkProxiesExcludeSimpleHostnames, "ExcludeSimpleHostnames") NAME(kCFNetworkProxiesFTPEnable, "FTPEnable") NAME(kCFNetworkProxiesFTPPort, "FTPPort") NAME(kCFNetworkProxiesFTPProxy, "FTPProxy") NAME(kCFNetworkProxiesHTTPEnable, "HTTPEnable") NAME(kCFNetworkProxiesHTTPPort, "HTTPPort") NAME(kCFNetworkProxiesHTTPProxy, "HTTPProxy")
NAME(kCFNetworkProxiesHTTPSEnable, "HTTPSEnable") NAME(kCFNetworkProxiesHTTPSPort, "HTTPSPort") NAME(kCFNetworkProxiesHTTPSProxy, "HTTPSProxy") NAME(kCFNetworkProxiesProxyAutoConfigEnable, "ProxyAutoConfigEnable") NAME(kCFNetworkProxiesProxyAutoConfigURLString, "ProxyAutoConfigURLString") NAME(kCFNetworkProxiesSOCKSEnable, "SOCKSEnable") NAME(kCFNetworkProxiesSOCKSPort, "SOCKSPort") NAME(kCFNetworkProxiesSOCKSProxy, "SOCKSProxy")
NAME(kCFProxyHostNameKey, "kCFProxyHostNameKey") NAME(kCFProxyPasswordKey, "kCFProxyPasswordKey") NAME(kCFProxyPortNumberKey, "kCFProxyPortNumberKey") NAME(kCFProxyUsernameKey, "kCFProxyUsernameKey") NAME(kCFProxyAutoConfigurationURLKey, "kCFProxyAutoConfigurationURLKey") NAME(kCFProxyTypeKey, "kCFProxyTypeKey") NAME(kCFProxyTypeNone, "kCFProxyTypeNone") NAME(kCFProxyTypeHTTP, "kCFProxyTypeHTTP") NAME(kCFProxyTypeHTTPS, "kCFProxyTypeHTTPS") NAME(kCFProxyTypeFTP, "kCFProxyTypeFTP") NAME(kCFProxyTypeSOCKS, "kCFProxyTypeSOCKS") NAME(kCFProxyTypeAutoConfigurationURL, "kCFProxyTypeAutoConfigurationURL")
CFDictionaryRef CFNetworkCopySystemProxySettings(void) { return CFDictionaryCreate(NULL, NULL, NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks); }
CFArrayRef CFNetworkCopyProxiesForURL(CFURLRef u, CFDictionaryRef s) { return (CFArrayRef)[[NSArray alloc] initWithObjects:[NSDictionary dictionaryWithObject:(id)kCFProxyTypeNone forKey:(id)kCFProxyTypeKey], nil]; }
CFRunLoopSourceRef CFNetworkExecuteProxyAutoConfigurationURL(CFURLRef a, CFURLRef u, void *f, void *c) { return NULL; }
NAME(kCFProxyAutoConfigurationJavaScriptKey, "kCFProxyAutoConfigurationJavaScriptKey") NAME(kCFProxyTypeAutoConfigurationJavaScript, "kCFProxyTypeAutoConfigurationJavaScript")
CFRunLoopSourceRef CFNetworkExecuteProxyAutoConfigurationScript(CFStringRef s, CFURLRef u, void *f, void *c) { return NULL; }
// The assistant that looks for problems of the network does not exist.
CFTypeRef CFNetDiagnosticCreateWithURL(CFAllocatorRef a, CFURLRef u) { return u ? CFRetain(u) : NULL; }
SInt32 CFNetDiagnosticDiagnoseProblemInteractively(CFTypeRef d) { return -66560; }
