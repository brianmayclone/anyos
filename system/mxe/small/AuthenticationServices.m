// Signing in with keys of the system or a security key. anyOS keeps none, so
// each request ends with an error and programs use their own way.
#import <Foundation/Foundation.h>
#define NAMED(k, v) NSString *const k = @v;
NAMED(ASAuthorizationPublicKeyCredentialAttestationKindNone, "none")
NAMED(ASAuthorizationPublicKeyCredentialAttestationKindDirect, "direct")
NAMED(ASAuthorizationPublicKeyCredentialAttestationKindIndirect, "indirect")
NAMED(ASAuthorizationPublicKeyCredentialAttestationKindEnterprise, "enterprise")
NAMED(ASAuthorizationPublicKeyCredentialResidentKeyPreferenceDiscouraged, "discouraged")
NAMED(ASAuthorizationPublicKeyCredentialResidentKeyPreferencePreferred, "preferred")
NAMED(ASAuthorizationPublicKeyCredentialResidentKeyPreferenceRequired, "required")
NAMED(ASAuthorizationPublicKeyCredentialUserVerificationPreferenceDiscouraged, "discouraged")
NAMED(ASAuthorizationPublicKeyCredentialUserVerificationPreferencePreferred, "preferred")
NAMED(ASAuthorizationPublicKeyCredentialUserVerificationPreferenceRequired, "required")
NAMED(ASAuthorizationSecurityKeyPublicKeyCredentialDescriptorTransportUSB, "usb")
NAMED(ASAuthorizationSecurityKeyPublicKeyCredentialDescriptorTransportNFC, "nfc")
NAMED(ASAuthorizationSecurityKeyPublicKeyCredentialDescriptorTransportBluetooth, "ble")
NAMED(ASAuthorizationErrorDomain, "com.apple.AuthenticationServices.AuthorizationError")
NAMED(ASWebAuthenticationSessionErrorDomain, "com.apple.AuthenticationServices.WebAuthenticationSession")
enum { NOT_HANDLED = 1003, DENIED = 1 };

@interface NSObject (MXEAuthorizationDelegate)
- (void)authorizationController:(id)c didCompleteWithError:(NSError *)e;
@end
@interface ASAuthorizationController : NSObject { NSArray *_requests; id _delegate; }
@property (assign) id presentationContextProvider;
@end
@implementation ASAuthorizationController
@synthesize presentationContextProvider = _presentationContextProvider;
- (id)initWithAuthorizationRequests:(NSArray *)r { if ((self = [super init])) _requests = [r copy]; return self; }
- (NSArray *)authorizationRequests { return _requests; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (void)refuse { if ([_delegate respondsToSelector:@selector(authorizationController:didCompleteWithError:)]) [_delegate authorizationController:self didCompleteWithError:[NSError errorWithDomain:ASAuthorizationErrorDomain code:NOT_HANDLED userInfo:nil]]; }
- (void)performRequests { [self performSelector:@selector(refuse) withObject:nil afterDelay:0]; }
- (void)performRequestsWithOptions:(NSUInteger)o { [self performRequests]; }
- (void)performAutoFillAssistedRequests { [self performRequests]; }
- (void)cancel {}
- (void)dealloc { [_requests release]; [super dealloc]; }
@end

// The user has not allowed any use of the system's keys.
@interface ASAuthorizationWebBrowserPublicKeyCredentialManager : NSObject
@end
@implementation ASAuthorizationWebBrowserPublicKeyCredentialManager
- (NSInteger)authorizationStateForPlatformCredentials { return DENIED; }
+ (BOOL)isDeviceConfiguredForPasskeys { return NO; }
- (void)requestAuthorizationForPublicKeyCredentials:(void (^)(NSInteger))done { if (done) done(DENIED); }
- (void)platformCredentialsForRelyingParty:(NSString *)p completionHandler:(void (^)(NSArray *))done { if (done) done(@[]); }
@end

// Providers make requests that hold what the program sets.
@interface MXEKeyRequest : NSObject { NSMutableDictionary *_values; }
@end
@implementation MXEKeyRequest
- (id)init { if ((self = [super init])) _values = [[NSMutableDictionary alloc] init]; return self; }
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { if (v) [_values setObject:v forKey:k]; else [_values removeObjectForKey:k]; }
- (id)valueForUndefinedKey:(NSString *)k { return [_values objectForKey:k]; }
static NSString *key_of(SEL s) { NSString *n = NSStringFromSelector(s); if (![n hasPrefix:@"set"] || ![n hasSuffix:@":"] || [n length] < 5) return nil; return [[[n substringWithRange:NSMakeRange(3, 1)] lowercaseString] stringByAppendingString:[n substringWithRange:NSMakeRange(4, [n length] - 5)]]; }
static bool is_plain(SEL s) { return !strchr(sel_getName(s), ':'); }
- (NSMethodSignature *)methodSignatureForSelector:(SEL)s { NSMethodSignature *m = [super methodSignatureForSelector:s]; if (m) return m; return key_of(s) ? [NSMethodSignature signatureWithObjCTypes:"v@:@"] : is_plain(s) ? [NSMethodSignature signatureWithObjCTypes:"@@:"] : nil; }
- (void)forwardInvocation:(NSInvocation *)i {
  NSString *k = key_of([i selector]); id v = nil;
  if (k) { [i getArgument:&v atIndex:2]; [self setValue:v forUndefinedKey:k]; return; }
  v = [_values objectForKey:NSStringFromSelector([i selector])]; [i setReturnValue:&v];
}
- (void)dealloc { [_values release]; [super dealloc]; }
@end
@interface MXEKeyProvider : NSObject { NSString *_party; }
@end
@implementation MXEKeyProvider
- (id)initWithRelyingPartyIdentifier:(NSString *)p { if ((self = [super init])) _party = [p copy]; return self; }
- (NSString *)relyingPartyIdentifier { return _party; }
- (id)createCredentialRegistrationRequestWithChallenge:(NSData *)c name:(NSString *)n userID:(NSData *)u { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (id)createCredentialRegistrationRequestWithChallenge:(NSData *)c displayName:(NSString *)d name:(NSString *)n userID:(NSData *)u { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (id)createCredentialRegistrationRequestWithClientData:(id)c name:(NSString *)n userID:(NSData *)u { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (id)createCredentialRegistrationRequestWithClientData:(id)c displayName:(NSString *)d name:(NSString *)n userID:(NSData *)u { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (id)createCredentialAssertionRequestWithChallenge:(NSData *)c { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (id)createCredentialAssertionRequestWithClientData:(id)c { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (void)dealloc { [_party release]; [super dealloc]; }
@end
#define KIND(name, parent) @interface name : parent @end @implementation name @end
KIND(ASAuthorizationPlatformPublicKeyCredentialProvider, MXEKeyProvider)
KIND(ASAuthorizationSecurityKeyPublicKeyCredentialProvider, MXEKeyProvider)

// Values that a request consists of.
@interface MXEKeyDescriptor : NSObject { NSData *_credential; NSArray *_transports; }
@end
@implementation MXEKeyDescriptor
- (id)initWithCredentialID:(NSData *)c { if ((self = [super init])) _credential = [c copy]; return self; }
- (id)initWithCredentialID:(NSData *)c transports:(NSArray *)t { if ((self = [self initWithCredentialID:c])) _transports = [t copy]; return self; }
- (NSData *)credentialID { return _credential; }
- (NSArray *)transports { return _transports; }
- (void)dealloc { [_credential release]; [_transports release]; [super dealloc]; }
@end
KIND(ASAuthorizationPlatformPublicKeyCredentialDescriptor, MXEKeyDescriptor)
KIND(ASAuthorizationSecurityKeyPublicKeyCredentialDescriptor, MXEKeyDescriptor)
@interface ASAuthorizationPublicKeyCredentialParameters : NSObject { NSInteger _algorithm; }
@end
@implementation ASAuthorizationPublicKeyCredentialParameters
- (id)initWithAlgorithm:(NSInteger)a { if ((self = [super init])) _algorithm = a; return self; }
- (NSInteger)algorithm { return _algorithm; }
@end
@interface MXEKeyInput : NSObject
@end
@implementation MXEKeyInput
+ (id)checkForSupport { return [[[self alloc] init] autorelease]; }
- (id)initWithSupportRequirement:(NSInteger)r { return [self init]; }
- (id)initWithOperation:(NSInteger)o { return [self init]; }
- (id)initWithSaltInput1:(NSData *)a saltInput2:(NSData *)b { return [self init]; }
- (id)initWithInputValues:(id)v { return [self init]; }
- (id)initWithInputValues:(id)v perCredentialInputValues:(NSDictionary *)d { return [self init]; }
- (id)initWithPerCredentialInputValues:(NSDictionary *)d { return [self init]; }
- (void)setDataToWrite:(NSData *)d {}
@end
KIND(ASAuthorizationPublicKeyCredentialLargeBlobRegistrationInput, MXEKeyInput)
KIND(ASAuthorizationPublicKeyCredentialLargeBlobAssertionInput, MXEKeyInput)
KIND(ASAuthorizationPublicKeyCredentialPRFRegistrationInput, MXEKeyInput)
KIND(ASAuthorizationPublicKeyCredentialPRFAssertionInput, MXEKeyInput)
KIND(ASAuthorizationPublicKeyCredentialPRFAssertionInputValues, MXEKeyInput)

// Results. Nobody makes one, programs only ask whether an object is of the kind.
KIND(ASAuthorizationPlatformPublicKeyCredentialAssertion, NSObject)
KIND(ASAuthorizationPlatformPublicKeyCredentialRegistration, NSObject)
KIND(ASAuthorizationSecurityKeyPublicKeyCredentialAssertion, NSObject)
KIND(ASAuthorizationSecurityKeyPublicKeyCredentialRegistration, NSObject)
KIND(ASAuthorizationSingleSignOnCredential, NSObject)

@interface ASAuthorizationSingleSignOnProvider : NSObject { NSURL *_url; }
@end
@implementation ASAuthorizationSingleSignOnProvider
+ (id)authorizationProviderWithIdentityProviderURL:(NSURL *)u { ASAuthorizationSingleSignOnProvider *p = [[[self alloc] init] autorelease]; p->_url = [u copy]; return p; }
- (NSURL *)url { return _url; }
- (BOOL)canPerformAuthorization { return NO; }
- (id)createRequest { return [[[MXEKeyRequest alloc] init] autorelease]; }
- (void)dealloc { [_url release]; [super dealloc]; }
@end

// A browser would serve other programs that sign in through the web.
@interface ASWebAuthenticationSessionRequest : NSObject
@end
@implementation ASWebAuthenticationSessionRequest
- (void)cancelWithError:(NSError *)e {}
- (void)completeWithCallbackURL:(NSURL *)u {}
@end
@interface ASWebAuthenticationSessionWebBrowserSessionManager : NSObject
@property (assign) id sessionHandler;
@end
@implementation ASWebAuthenticationSessionWebBrowserSessionManager
@synthesize sessionHandler = _sessionHandler;
+ (id)sharedManager { static id m; static dispatch_once_t once; dispatch_once(&once, ^{ m = [[self alloc] init]; }); return m; }
- (BOOL)wasLaunchedByAuthenticationServices { return NO; }
@end
