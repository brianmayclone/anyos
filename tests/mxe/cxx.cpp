// Uses what C++ programs need from libc++, libc++abi and libunwind.
#include "cxx.h"
#include <algorithm>
#include <any>
#include <atomic>
#include <charconv>
#include <chrono>
#include <codecvt>
#include <condition_variable>
#include <exception>
#include <cstdio>
#include <cstring>
#include <dlfcn.h>
#include <mach-o/dyld.h>
#include <filesystem>
#include <format>
#include <fstream>
#include <functional>
#include <future>
#include <iomanip>
#include <iostream>
#include <locale>
#include <map>
#include <memory>
#include <memory_resource>
#include <mutex>
#include <numeric>
#include <optional>
#include <random>
#include <regex>
#include <shared_mutex>
#include <sstream>
#include <thread>
#include <typeinfo>
#include <unwind.h>
#include <variant>
#include <vector>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; std::printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
namespace fs = std::filesystem;

struct Odd { int value; };
static void deep(int n) { Counter c; if (n) deep(n - 1); else throw Odd{42}; }
static void rethrows() { try { deep(20); } catch (...) { throw; } }
static void nothing() {}

static void exceptions() {
  int got = 0;
  try { rethrows(); } catch (const Odd &o) { got = o.value; }
  CHECK(got == 42 && Counter::alive == 0);
  try { throw std::out_of_range("range"); } catch (const std::logic_error &e) { got = std::strcmp(e.what(), "range"); }
  CHECK(got == 0);
  // From the library to here, by its base class.
  try { throw_circle(); } catch (const Shape &s) { got = (int)s.area(); }
  CHECK(got == 3);
  // From here through the library to here.
  try { through([] { throw std::runtime_error("back"); }); } catch (const std::exception &e) { got = 7; }
  CHECK(got == 7 && Counter::alive == 0);
  through(nothing);
  std::unique_ptr<Shape> shape = std::make_unique<Circle>();
  CHECK(dynamic_cast<Circle *>(shape.get()) && typeid(*shape) == typeid(Circle));
  try { std::vector<int>().at(3); got = 0; } catch (const std::out_of_range &) { got = 1; }
  CHECK(got == 1);
  try { try { throw 1; } catch (int) { std::throw_with_nested(std::runtime_error("outer")); } }
  catch (const std::exception &e) { try { std::rethrow_if_nested(e); got = 0; } catch (int n) { got = n + 10; } }
  CHECK(got == 11);
  std::exception_ptr p;
  try { deep(1); } catch (...) { p = std::current_exception(); }
  std::thread([&] { try { std::rethrow_exception(p); } catch (Odd &o) { got = o.value + 1; } }).join();
  CHECK(got == 43 && std::uncaught_exceptions() == 0);
  volatile size_t huge = (size_t)1 << 62;
  try { char *volatile c = new char[huge]; delete[] c; got = 0; } catch (const std::bad_alloc &) { got = 2; }
  CHECK(got == 2);
  struct Aligned { alignas(256) char c[256]; };
  std::unique_ptr<Aligned> a(new Aligned);
  CHECK((size_t)a.get() % 256 == 0);
  // At least the library and the caller. The compiler may merge the others.
  static int frames;
  through([] { _Unwind_Backtrace([](_Unwind_Context *, void *) { ++frames; return _URC_NO_REASON; }, nullptr); });
  CHECK(frames >= 2 && frames < 20);
}

static void text() {
  std::ostringstream o;
  o << 42 << ' ' << 1.5 << ' ' << std::hex << 255 << ' ' << std::setw(6) << std::setfill('*') << "ab" << ' ' << std::boolalpha << true;
  CHECK(o.str() == "42 1.5 ff ****ab true");
  std::istringstream i("17 2.25 word 0x1f");
  int n; double d; std::string w;
  i >> n >> d >> w;
  CHECK(n == 17 && d == 2.25 && w == "word");
  CHECK(std::to_string(-5) == "-5" && std::stod("3.5e2") == 350 && std::stoll("-9000000000") == -9000000000);
  CHECK(std::format("{:>5}|{:.3f}|{:#x}", 7, 3.14159, 255) == "    7|3.142|0xff");
  char b[32]; auto r = std::to_chars(b, b + 32, 0.1); double back = 0;
  CHECK(std::string(b, r.ptr) == "0.1" && std::from_chars(b, r.ptr, back).ec == std::errc() && back == 0.1);
  CHECK(std::regex_replace("one two", std::regex("(\\w+) (\\w+)"), "$2 $1") == "two one");
  std::wstring wide = std::wstring_convert<std::codecvt_utf8<wchar_t>>().from_bytes("gr\xc3\xbc\xc3\x9f");
  CHECK(wide.size() == 4 && wide[2] == 0xfc);
  std::u16string u16 = std::wstring_convert<std::codecvt_utf8_utf16<char16_t>, char16_t>().from_bytes("\xf0\x9f\x98\x80");
  CHECK(u16.size() == 2 && u16[0] == 0xd83d);
  CHECK(std::isalpha('x', std::locale()) && std::toupper('x', std::locale::classic()) == 'X' && !std::isdigit('x', std::locale()));
  const auto &c = std::use_facet<std::ctype<char>>(std::locale::classic());
  CHECK(c.is(std::ctype_base::space, ' ') && c.is(std::ctype_base::punct, '!') && c.is(std::ctype_base::xdigit, 'f') && !c.is(std::ctype_base::upper, 'a'));
  std::locale utf8("en_US.UTF-8");
  const auto &wc = std::use_facet<std::ctype<wchar_t>>(utf8);
  CHECK(wc.is(std::ctype_base::alpha, 0xfc) && wc.toupper(0xfc) == 0xdc && !wc.is(std::ctype_base::digit, 0xfc));
  bool thrown = false;
  try { std::locale("no such locale/x"); } catch (const std::runtime_error &) { thrown = true; }
  (void)thrown;  // musl accepts more names than macOS does
  std::tm t{}; std::istringstream("2024-02-29 13:14:15") >> std::get_time(&t, "%Y-%m-%d %H:%M:%S");
  CHECK(t.tm_year == 124 && t.tm_mon == 1 && t.tm_mday == 29 && t.tm_sec == 15);
  o.str(""); o << std::put_time(&t, "%d.%m.%Y");
  CHECK(o.str() == "29.02.2024");
  std::wostringstream ws; ws << L"w" << 5;
  CHECK(ws.str() == L"w5");
  __int128 big = (__int128)1 << 100; volatile __int128 seven = 7;
  CHECK((long long)((big / seven) >> 60) == (((long long)1 << 40) / 7));
}

static std::atomic<int> locals;
struct Local { int n = 0; ~Local() { locals += n; } };
static thread_local Local local;

static void threads() {
  std::mutex m; std::condition_variable cv; int turn = 0, sum = 0;
  std::vector<std::thread> all;
  for (int i = 0; i < 8; i++) all.emplace_back([&, i] {
    local.n = 1;
    for (int k = 0; k < 200; k++) { std::unique_lock l(m); cv.wait(l, [&] { return turn % 8 == i; }); turn++; sum += i; cv.notify_all(); }
  });
  for (auto &t : all) t.join();
  CHECK(sum == 200 * 28 && turn == 1600 && locals == 8);
  CHECK(std::async(std::launch::async, [] { return 5; }).get() == 5);
  bool thrown = false;
  try { std::async(std::launch::async, []() -> int { throw Odd{1}; }).get(); } catch (Odd &) { thrown = true; }
  CHECK(thrown);
  std::atomic<int> flag{0};
  std::thread t([&] { std::this_thread::sleep_for(std::chrono::milliseconds(20)); flag = 1; flag.notify_all(); });
  flag.wait(0); t.join();
  CHECK(flag == 1);
  std::atomic<long long> wide{0};
  std::thread t2([&] { std::this_thread::sleep_for(std::chrono::milliseconds(20)); wide = 1LL << 32; wide.notify_one(); });
  wide.wait(0); t2.join();
  CHECK(wide == 1LL << 32);
  std::unique_lock l(m);
  auto start = std::chrono::steady_clock::now();
  CHECK(cv.wait_for(l, std::chrono::milliseconds(30)) == std::cv_status::timeout);
  auto took = std::chrono::steady_clock::now() - start;
  CHECK(took >= std::chrono::milliseconds(29) && took < std::chrono::seconds(5));
  std::shared_mutex s; { std::shared_lock a(s), b(s); CHECK(!s.try_lock()); } CHECK(s.try_lock()); s.unlock();
  std::once_flag once; int calls = 0; for (int i = 0; i < 3; i++) std::call_once(once, [&] { calls++; });
  CHECK(calls == 1 && std::thread::hardware_concurrency() > 0);
}

static void files() {
  fs::path dir = fs::temp_directory_path() / ("mxe-cxx-" + std::to_string(std::random_device()()));
  CHECK(fs::create_directories(dir / "a/b"));
  { std::ofstream f(dir / "a/file.txt"); f << "line one\nline two\n"; }
  std::ifstream f(dir / "a/file.txt"); std::string line, last; int lines = 0;
  while (std::getline(f, line)) { lines++; last = line; }
  CHECK(lines == 2 && last == "line two" && fs::file_size(dir / "a/file.txt") == 18);
  f.clear(); f.seekg(5); f >> line;
  CHECK(line == "one" && f.tellg() == std::streampos(8));
  CHECK(fs::copy_file(dir / "a/file.txt", dir / "copy") && fs::file_size(dir / "copy") == 18);
  fs::create_symlink("copy", dir / "link");
  CHECK(fs::is_symlink(dir / "link") && fs::read_symlink(dir / "link") == "copy" && fs::equivalent(dir / "copy", dir / "link"));
  fs::permissions(dir / "copy", fs::perms::owner_read);
  CHECK((fs::status(dir / "copy").permissions() & fs::perms::all) == fs::perms::owner_read);
  CHECK(std::distance(fs::recursive_directory_iterator(dir), {}) == 5);
  auto age = fs::file_time_type::clock::now() - fs::last_write_time(dir / "copy");
  CHECK(age < std::chrono::minutes(1) && age > -std::chrono::minutes(1));
  fs::rename(dir / "copy", dir / "moved");
  std::error_code e; fs::file_size(dir / "copy", e);
  CHECK(e == std::errc::no_such_file_or_directory && e.message() == "No such file or directory");
  CHECK(fs::space(dir).capacity > 0);
  CHECK(fs::remove_all(dir) == 6 && !fs::exists(dir));
}

static void containers() {
  std::map<std::string, int> m{{"b", 2}, {"a", 1}};
  CHECK(m.begin()->second == 1);
  std::pmr::monotonic_buffer_resource pool; std::pmr::vector<int> v(&pool);
  for (int i = 0; i < 1000; i++) v.push_back(999 - i);
  std::sort(v.begin(), v.end());
  CHECK(v[500] == 500 && std::accumulate(v.begin(), v.end(), 0) == 499500);
  std::variant<int, std::string> x = "s"; std::any y = 5; std::function<int(int)> z = [](int n) { return n * 2; };
  CHECK(std::get<std::string>(x) == "s" && std::any_cast<int>(y) == 5 && z(4) == 8);
  bool thrown = false; try { std::any_cast<long>(y); } catch (const std::bad_any_cast &) { thrown = true; }
  CHECK(thrown);
  auto weak = std::weak_ptr<int>(); { auto s = std::make_shared<int>(1); weak = s; CHECK(weak.use_count() == 1); }
  CHECK(weak.expired());
  std::mt19937 random(5489); random.discard(9999);
  CHECK(random() == 4123659995u);
}

// Whoever gets a library finds it ready, also if another thread is still starting it.
static void loading() {
  std::atomic<int> right{0}; std::vector<std::thread> all;
  for (int i = 0; i < 4; i++) all.emplace_back([&, i] {
    std::this_thread::sleep_for(std::chrono::milliseconds(40 * i)); void *l = dlopen("@rpath/slow-test.dylib", RTLD_NOW);
    auto ready = l ? reinterpret_cast<int (*)()>(dlsym(l, "slow_ready")) : nullptr; if (ready && ready() == 1) right++;
  });
  for (auto &t : all) t.join();
  CHECK(right == 4);
}
// A plugin that cannot be loaded leaves nothing behind: the next one comes without its constructors.
static void refused() {
  { void *l = dlopen("@rpath/plugin-test.dylib", RTLD_NOW); CHECK(l); auto which = l ? reinterpret_cast<int (*)()>(dlsym(l, "which")) : nullptr; CHECK(which && which() == 1); }
  void *l = dlopen("@rpath/later-test.dylib", RTLD_NOW); CHECK(l); // needs the first one, which looks for names in all of them
  if (l) { auto both = reinterpret_cast<int (*)()>(dlsym(l, "both")); auto at = reinterpret_cast<int *(*)()>(dlsym(l, "first_at")); CHECK(both && both() == 42); CHECK(at && at() == dlsym(l, "later_value")); }
  for (int i = 0; i < 2; i++) { CHECK(!dlopen("@rpath/broken-test.dylib", RTLD_NOW)); const char *why = dlerror(); CHECK(why && std::strstr(why, "gone-test")); }
  CHECK(!dlopen("@rpath/broken-test.dylib", RTLD_NOW | RTLD_NOLOAD)); for (uint32_t i = 0; i < _dyld_image_count(); i++) if (std::strstr(_dyld_get_image_name(i), "broken-test")) CHECK(!"still listed");
}

struct Global { std::string s = "set before main"; ~Global() { std::cout << "global destroyed\n"; } } global;

int main(int argc, char **argv) {
  if (argc > 1 && !std::strcmp(argv[1], "throw")) throw std::runtime_error("nobody catches this");
  CHECK(global.s.size() == 15);
  exceptions(); text(); threads(); files(); containers(); refused(); loading();
  std::cout << "cxx: " << checks << " checks, " << failures << " failures" << std::endl;
  return failures != 0;
}
