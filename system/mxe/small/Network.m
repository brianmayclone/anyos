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

// ---- Connections over TCP, as far as opening, reading, writing and closing go. No TLS, no UDP.
#include <netdb.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
@interface MXEEnd : NSObject { @public NSString *_host, *_port; } @end @implementation MXEEnd - (void)dealloc { [_host release]; [_port release]; [super dealloc]; } @end
@interface MXEParameters : NSObject { @public BOOL _secure; } @end @implementation MXEParameters @end
@interface MXEConnection : NSObject { @public MXEEnd *_end; MXEParameters *_how; dispatch_queue_t _queue; void (^_state)(int, id); void (^_path)(id); int _file, _at; dispatch_queue_t _work; } @end
enum { WAITING = 1, PREPARING, READY, FAILED, CANCELLED };
@interface MXEFailure : NSObject { @public int _code; } @end @implementation MXEFailure @end
int nw_error_get_error_domain(id e) { return e ? 1 : 0; } int nw_error_get_error_code(id e) { return e ? ((MXEFailure *)e)->_code : 0; }
@implementation MXEConnection
- (void)dealloc { if (_file >= 0) close(_file); [_end release]; [_how release]; [_state release]; [_path release]; if (_queue) dispatch_release(_queue); dispatch_release(_work); [super dealloc]; }
- (void)_now:(int)s code:(int)c { if (_at == CANCELLED || !_queue) return; _at = s; MXEFailure *e = nil; if (c) { e = [[[MXEFailure alloc] init] autorelease]; e->_code = c; } dispatch_async(_queue, ^{ if (_state) _state(s, e); }); }
@end
#define C(c) ((MXEConnection *)(c))
void (^const _nw_parameters_configure_protocol_default_configuration)(id) = ^(id o) {}; void (^const _nw_parameters_configure_protocol_disable)(id) = ^(id o) {};
id nw_endpoint_create_host(const char *h, const char *p) { MXEEnd *e = [[MXEEnd alloc] init]; e->_host = [[NSString alloc] initWithUTF8String:h]; e->_port = [[NSString alloc] initWithUTF8String:p]; return e; }
const char *nw_endpoint_get_hostname(id e) { return [((MXEEnd *)e)->_host UTF8String]; } id nw_parameters_create(void) { return [[MXEParameters alloc] init]; }
id nw_parameters_create_secure_tcp(void (^tls)(id), void (^tcp)(id)) { MXEParameters *p = [[MXEParameters alloc] init]; p->_secure = tls != _nw_parameters_configure_protocol_disable; return p; }
void nw_parameters_set_prefer_no_proxy(id p, bool y) {} void nw_parameters_set_include_peer_to_peer(id p, bool y) {} void nw_parameters_prohibit_expensive(id p, bool y) {} int nw_path_get_unsatisfied_reason(id p) { return 0; }
id nw_connection_create(id e, id p) { MXEConnection *c = [[MXEConnection alloc] init]; c->_file = -1; c->_end = [e retain]; c->_how = [p retain]; c->_work = dispatch_queue_create("connection", NULL); return c; }
void nw_connection_set_queue(id c, dispatch_queue_t q) { dispatch_retain(q); if (C(c)->_queue) dispatch_release(C(c)->_queue); C(c)->_queue = q; } id nw_connection_copy_current_path(id c) { return [[MXEPath alloc] init]; }
void nw_connection_set_state_changed_handler(id c, void (^b)(int, id)) { b = [b copy]; [C(c)->_state release]; C(c)->_state = b; } void nw_connection_set_path_changed_handler(id c, void (^b)(id)) { b = [b copy]; [C(c)->_path release]; C(c)->_path = b; }
void nw_connection_start(id x) {
  MXEConnection *c = x; [c _now:PREPARING code:0]; dispatch_async(c->_work, ^{
    if (c->_at == CANCELLED) return; if (c->_how && c->_how->_secure) { [c _now:FAILED code:45]; return; }
    struct addrinfo want = {.ai_socktype = SOCK_STREAM}, *list = NULL; if (getaddrinfo([c->_end->_host UTF8String], [c->_end->_port UTF8String], &want, &list)) { [c _now:WAITING code:51]; return; }
    int error = 61; for (struct addrinfo *a = list; a && c->_file < 0; a = a->ai_next) { int f = socket(a->ai_family, a->ai_socktype, a->ai_protocol); if (f < 0) continue; if (connect(f, a->ai_addr, a->ai_addrlen)) { error = errno; close(f); } else c->_file = f; } freeaddrinfo(list);
    [c _now:c->_file < 0 ? WAITING : READY code:c->_file < 0 ? error : 0]; });
}
void nw_connection_cancel(id x) { MXEConnection *c = x; if (c->_at == CANCELLED) return; [c _now:CANCELLED code:0]; if (c->_file >= 0) shutdown(c->_file, SHUT_RDWR); } void nw_connection_force_cancel(id c) { nw_connection_cancel(c); }
