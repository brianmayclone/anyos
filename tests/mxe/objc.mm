// Uses what Objective-C programs need from the runtime.
#include "objc.h"
#include <atomic>
#include <cstdio>
#include <cstring>
#include <objc/message.h>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>
static int unbuffered = std::setvbuf(stdout, nullptr, _IONBF, 0);
static int checks, failures;
#define CHECK(...) do { checks++; if (!(__VA_ARGS__)) { failures++; std::printf("FAIL %d: %s\n", __LINE__, #__VA_ARGS__); } } while (0)

static std::string order;
@interface Derived : Base { std::string text; }
@property(nonatomic) int last;
@end
@implementation Derived
+ (void)load { order += "L"; }
+ (void)initialize { order += self == [Derived class] ? "I" : "i"; }
- (instancetype)init { if ((self = [super init])) text = "constructed"; return self; }
- (struct Rect)rect { struct Rect r = [super rect]; r.x = 10; return r; }
- (long)number { return super.number + 100; }
- (size_t)length { return text.size(); }
@end
@interface Derived (Loaded)
@end
@implementation Derived (Loaded)
+ (void)load { order += "C"; }
@end
// The barrier keeps the compiler from running this ahead of time.
__attribute__((constructor)) static void constructor() { asm volatile("" ::: "memory"); order += "K"; }
@interface Late : Derived
@end
@implementation Late
@end

@interface Forwarder : NSObject
@property id target;
@end
@implementation Forwarder
- (id)forwardingTargetForSelector:(SEL)s { return s == @selector(undefinedOne) ? nil : self.target; }
+ (BOOL)resolveInstanceMethod:(SEL)s {
  if (s != sel_registerName("resolved")) return NO;
  return class_addMethod(self, s, imp_implementationWithBlock(^long(id me) { return 77; }), "q@:");
}
@end
@interface NSObject (Dynamic)
- (long)resolved;
- (void)undefinedOne;
@end

@interface Slow : NSObject
+ (int)value;
@end
static int slow_value;
@implementation Slow
+ (void)initialize { std::this_thread::sleep_for(std::chrono::milliseconds(30)); slow_value = 9; }
+ (int)value { return slow_value; }
@end

@interface Failure : NSObject
@property int code;
@end
@implementation Failure
- (void)dealloc { counts[1]--; }
- (instancetype)init { counts[1]++; return [super init]; }
@end
@interface Other : NSObject
@end
@implementation Other
@end

static void messages() {
  CHECK(order == "LCK" || (std::printf("order %s\n", order.c_str()), false));
  Derived *d = [Derived withNumber:5];
  CHECK(order == "LCKI" && d.number == 105 && d->first == 7 && [d length] == 11);
  CHECK([Late new] != nil && order == "LCKIi");
  struct Rect r = [d rect]; CHECK(r.x == 10 && r.y == 2 && r.w == 3 && r.h == 5);
  struct Small s = [d small]; CHECK(s.a == 5 && s.b == 5);
  CHECK([d wide] == 5.5L && [d sum:3, 1.0, 2.0, 3.5] == 6.5 && [d add:1 to:2 many:3 :4 :5 :6 :7 :8] == 36);
  Base *nothing = nil; r = [nothing rect]; s = [nothing small];
  CHECK([nothing number] == 0 && [nothing wide] == 0 && r.h == 0 && s.a == 0 && [nothing add:1 to:2 many:3 :4 :5 :6 :7 :8] == 0);
  CHECK([d twice] == 210 && [d replaced] == 2);
  CHECK([d isKindOfClass:[Base class]] && ![d isMemberOfClass:[Base class]] && [Derived isSubclassOfClass:[NSObject class]]);
  CHECK([d conformsToProtocol:@protocol(Named)] && ![d conformsToProtocol:@protocol(NSCopying)] && [d respondsToSelector:@selector(twice)] && ![d respondsToSelector:@selector(maybe)]);
  CHECK([(id)d performSelector:@selector(self)] == d && [Derived class] == objc_getClass("Derived") && !std::strcmp(object_getClassName(d), "Derived"));
  Forwarder *f = [Forwarder new]; f.target = d;
  CHECK([(id)f number] == 105 && [(id)f rect].x == 10 && [f resolved] == 77 && [f respondsToSelector:sel_registerName("resolved")]);
  std::vector<std::thread> all; std::atomic<int> good{0};
  for (int i = 0; i < 8; i++) all.emplace_back([&] { @autoreleasepool { if ([Slow value] == 9) good++; } });
  for (auto &t : all) t.join();
  CHECK(good == 8);
}

static void memory() {
  int before = counts[0];
  __weak Base *weak; __weak Base *copy;
  @autoreleasepool {
    Base *b = [Base withNumber:1];
    weak = b; copy = weak;
    CHECK(weak == b && copy == b && counts[0] == before + 1);
    b.strong = [Base withNumber:2]; b.weak = b.strong;
    CHECK(b.weak == b.strong && counts[0] == before + 2);
    b.strong = nil;
  }
  CHECK(weak == nil && copy == nil && counts[0] == before);
  @autoreleasepool {
    // More references than fit into the object.
    Base *b = [Base withNumber:3];
    std::vector<id> many(100000, b);
    CHECK(((unsigned long (*)(id, SEL))objc_msgSend)(b, sel_registerName("retainCount")) > 100000);
    many.clear(); CHECK(counts[0] == before + 1);
  }
  CHECK(counts[0] == before);
  static char key;
  @autoreleasepool {
    Base *b = [Base withNumber:3];
    objc_setAssociatedObject(b, &key, [Base withNumber:4], OBJC_ASSOCIATION_RETAIN);
    CHECK([objc_getAssociatedObject(b, &key) number] == 4 && counts[0] == before + 2);
  }
  CHECK(counts[0] == before);
  @autoreleasepool {
    Base *b = [Base withNumber:10]; __block long calls = 0; __weak Base *w = b;
    b.block = ^long(long n) { calls++; return w.number + n; };
    CHECK(b.block(5) == 15 && b.block(6) == 16 && calls == 2);
    long (^strong)(long) = ^long(long n) { return b.number * n; };
    id object = strong; strong = nil;
    CHECK(((long (^)(long))object)(3) == 30 && [object isKindOfClass:[NSObject class]]);
  }
  CHECK(counts[0] == before);
  // Threads that keep, drop and look at the same object.
  @autoreleasepool {
    Base *shared = [Base withNumber:1]; std::atomic<long> seen{0}; std::vector<std::thread> all;
    Base *holder = [Base new]; holder.strong = shared;
    for (int i = 0; i < 8; i++) all.emplace_back([&, i] {
      for (int k = 0; k < 20000; k++) @autoreleasepool {
        if (i < 2) holder.strong = k & 1 ? shared : [Base withNumber:k];
        else if (i < 4) { __weak NSObject *w = holder.strong; if (NSObject *s = w) seen += [s isProxy] == NO; }
        else if (i < 6) { @synchronized(shared) { shared->first++; } }
        else { __strong NSObject *s = holder.strong; holder.weak = s; if (holder.weak) seen++; }
      }
    });
    for (auto &t : all) t.join();
    CHECK(shared->first == 7 + 40000 && seen > 0);
  }
  CHECK(counts[0] == before);
}

static int finals;
static void throws(int code) {
  @try { Failure *f = [Failure new]; f.code = code; @throw f; } @finally { finals++; }
}
static void exceptions() {
  int got = 0;
  @autoreleasepool {
    @try { throws(5); } @catch (Other *o) { got = -1; } @catch (Failure *f) { got = f.code; }
    CHECK(got == 5 && finals == 1);
    @try { throws(6); } @catch (id any) { got = [any code]; }
    CHECK(got == 6);
    @try { @try { throws(7); } @catch (Failure *f) { f.code++; @throw; } } @catch (NSObject *f) { got = [(id)f code]; }
    CHECK(got == 8);
    // Both languages, in both directions.
    try { throws(9); } catch (Failure *f) { got = f.code; }
    CHECK(got == 9);
    try { throws(10); } catch (const std::exception &) { got = -1; } catch (...) { got = 10; }
    CHECK(got == 10);
    try { @try { throw std::runtime_error("c++"); } @catch (Failure *f) { got = -1; } @finally { finals++; } } catch (const std::exception &e) { got = e.what()[0]; }
    CHECK(got == 'c');
    @try { throw 5; } @catch (...) { got = 11; }
    CHECK(got == 11 && finals == 6);
    @try { @synchronized(objc_getClass("Base")) { throws(1); } } @catch (id) {}
    std::atomic<bool> free{false};
    std::thread([&] { @synchronized(objc_getClass("Base")) { free = true; } }).join();
    CHECK(free);
  }
  CHECK(counts[1] == 0);
}

static void dynamic() {
  Class c = objc_allocateClassPair([Base class], "Made", 0);
  CHECK(c && class_addIvar(c, "extra", 8, 3, "q") && class_addMethod(c, @selector(number), imp_implementationWithBlock(^long(Base *me) { return me->first + 1000; }), "q@:"));
  objc_registerClassPair(c);
  Base *b = [c new];
  CHECK(b.number == 1007 && objc_getClass("Made") == c && class_getSuperclass(c) == [Base class] && [b twice] == 2014);
  CHECK(ivar_getOffset(class_getInstanceVariable(c, "extra")) == (long)class_getInstanceSize([Base class]) && class_getInstanceSize(c) == class_getInstanceSize([Base class]) + 8);
  Base *p = [Base withNumber:1]; object_setClass(p, c); CHECK(p.number == 1007);
  Method a = class_getInstanceMethod([Base class], @selector(twice)), r = class_getInstanceMethod([Base class], @selector(replaced));
  method_exchangeImplementations(a, r);
  CHECK([b twice] == 2 && [b replaced] == 2014 && !std::strcmp(method_getTypeEncoding(a), "q16@0:8") && method_getNumberOfArguments(a) == 2);
  method_exchangeImplementations(a, r); CHECK([b twice] == 2014);
  Method many = class_getInstanceMethod([Base class], @selector(add:to:many::::::));
  char *t = method_copyArgumentType(many, 3); CHECK(method_getNumberOfArguments(many) == 10 && !std::strcmp(t, "d")); free(t);
  unsigned n = 0; objc_property_t *list = class_copyPropertyList([Base class], &n); CHECK(n == 4); free(list);
  char *v = property_copyAttributeValue(class_getProperty([Base class], "block"), "V"); CHECK(v && !std::strcmp(v, "_block")); free(v);
  Ivar *ivars = class_copyIvarList([Base class], &n); CHECK(n == 7 && !std::strcmp(ivar_getName(ivars[0]), "first")); free(ivars);
  CHECK(protocol_getMethodDescription(@protocol(Named), @selector(maybe), NO, YES).name == @selector(maybe) && objc_getProtocol("Named") == @protocol(Named));
  objc_property_attribute_t attributes[] = {{"T", "q"}, {"V", "x"}};
  CHECK(class_addProperty(c, "x", attributes, 2) && !std::strcmp(property_getAttributes(class_getProperty(c, "x")), "Tq,Vx"));
}

// Memory that was used before must not make a difference.
static void fill_heap() {
  std::vector<void *> all;
  for (int size = 16; size <= 512; size += 16) for (int i = 0; i < 200; i++) all.push_back(std::memset(std::malloc(size), 0x5a, size));
  for (void *p : all) std::free(p);
}

int main(int argc, char **argv) {
  fill_heap();
  if (argc > 1 && !std::strcmp(argv[1], "unknown")) [[Forwarder new] undefinedOne];
  if (argc > 1) throws(1);
  messages(); memory(); exceptions(); dynamic();
  std::printf("objc: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
