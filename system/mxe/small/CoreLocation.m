// anyOS does not know where it is. Programs hear that they may not ask.
#import <Foundation/Foundation.h>
const double kCLLocationAccuracyBest = -1, kCLLocationAccuracyBestForNavigation = -2, kCLLocationAccuracyNearestTenMeters = 10, kCLLocationAccuracyHundredMeters = 100,
             kCLLocationAccuracyKilometer = 1000, kCLLocationAccuracyThreeKilometers = 3000, kCLDistanceFilterNone = -1;
NSString *const kCLErrorDomain = @"kCLErrorDomain";
enum { DENIED = 2, ERROR_DENIED = 1 };

@interface NSObject (MXELocationDelegate)
- (void)locationManager:(id)m didFailWithError:(NSError *)e;
- (void)locationManagerDidChangeAuthorization:(id)m;
@end
@interface CLLocationManager : NSObject { id _delegate; }
@property double desiredAccuracy, distanceFilter;
@end
@implementation CLLocationManager
@synthesize desiredAccuracy = _desiredAccuracy, distanceFilter = _distanceFilter;
+ (BOOL)locationServicesEnabled { return NO; }
+ (int)authorizationStatus { return DENIED; }
- (int)authorizationStatus { return DENIED; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d {
  _delegate = d;
  if ([d respondsToSelector:@selector(locationManagerDidChangeAuthorization:)]) [d performSelector:@selector(locationManagerDidChangeAuthorization:) withObject:self afterDelay:0];
}
- (id)location { return nil; }
- (void)refuse {
  if ([_delegate respondsToSelector:@selector(locationManager:didFailWithError:)]) [_delegate locationManager:self didFailWithError:[NSError errorWithDomain:kCLErrorDomain code:ERROR_DENIED userInfo:nil]];
}
- (void)startUpdatingLocation { [self performSelector:@selector(refuse) withObject:nil afterDelay:0]; }
- (void)requestLocation { [self startUpdatingLocation]; }
- (void)stopUpdatingLocation { [NSObject cancelPreviousPerformRequestsWithTarget:self]; }
- (void)requestWhenInUseAuthorization {}
- (void)requestAlwaysAuthorization {}
- (void)dealloc { [NSObject cancelPreviousPerformRequestsWithTarget:self]; [super dealloc]; }
@end
