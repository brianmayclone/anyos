// Whether there is a network: programs are told yes, and learn the rest when they connect.
#import <Foundation/Foundation.h>
@interface MXEPath : NSObject @end @implementation MXEPath @end
@interface MXEMonitor : NSObject { @public dispatch_queue_t _queue; void (^_update)(id); dispatch_block_t _cancel; BOOL _ended; } @end
@implementation MXEMonitor - (void)dealloc { [_update release]; [_cancel release]; if (_queue) dispatch_release(_queue); [super dealloc]; } @end
#define M(m) ((MXEMonitor *)(m))
id nw_path_monitor_create(void) { return [[MXEMonitor alloc] init]; } id nw_path_monitor_create_with_type(int t) { return nw_path_monitor_create(); }
void nw_path_monitor_set_queue(id m, dispatch_queue_t q) { dispatch_retain(q); if (M(m)->_queue) dispatch_release(M(m)->_queue); M(m)->_queue = q; } void nw_path_monitor_set_update_handler(id m, void (^b)(id)) { b = [b copy]; [M(m)->_update release]; M(m)->_update = b; } void nw_path_monitor_set_cancel_handler(id m, dispatch_block_t b) { b = [b copy]; [M(m)->_cancel release]; M(m)->_cancel = b; }
void nw_path_monitor_start(id m) { if (!M(m)->_queue) return; dispatch_async(M(m)->_queue, ^{ if (M(m)->_ended || !M(m)->_update) return; MXEPath *p = [[MXEPath alloc] init]; M(m)->_update(p); [p release]; }); }
void nw_path_monitor_cancel(id m) { if (M(m)->_ended) return; M(m)->_ended = YES; if (M(m)->_queue) dispatch_async(M(m)->_queue, ^{ if (M(m)->_cancel) M(m)->_cancel(); }); }
int nw_path_get_status(id p) { return 1; } bool nw_path_uses_interface_type(id p, int t) { return t == 3; } void nw_path_enumerate_interfaces(id p, bool (^b)(id)) { } int nw_interface_get_type(id i) { return 3; } bool nw_path_is_expensive(id p) { return false; } bool nw_path_is_constrained(id p) { return false; }
void nw_release(id x) { [x release]; } id nw_retain(id x) { return [x retain]; }
