// Libraries that belong to macOS besides the frameworks: libxml2, libxslt, SQLite, libffi.
#include <compression.h>
#include <ffi.h>
#include <libexslt/exslt.h>
#include <libxml/HTMLparser.h>
#include <libxml/xmlreader.h>
#include <libxml/xpath.h>
#include <libxml/xpathInternals.h>
#include <libxslt/transform.h>
#include <libxslt/xsltutils.h>
#include <pthread.h>
#include <sqlite3.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

static void packed(void) {
  enum { N = 200000 }; static uint8_t in[N], out[N], back[N]; for (int i = 0; i < N; i++) in[i] = (uint8_t)(i / 100 * 7);
  size_t n = compression_encode_buffer(out, N, in, N, NULL, COMPRESSION_ZLIB); CHECK(n > 100 && n < N / 10);
  CHECK(compression_decode_buffer(back, N, out, n, NULL, COMPRESSION_ZLIB) == N && !memcmp(in, back, N)); CHECK(compression_decode_buffer(back, 1000, out, n, NULL, COMPRESSION_ZLIB) == 1000);
  CHECK(!compression_encode_buffer(out + n, 10, in, N, NULL, COMPRESSION_ZLIB)); memset(back, 0, N);
  compression_stream s; CHECK(compression_stream_init(&s, COMPRESSION_STREAM_DECODE, COMPRESSION_ZLIB) == COMPRESSION_STATUS_OK); size_t at = 0, got = 0; compression_status r = COMPRESSION_STATUS_OK; s.src_size = 0;
  while (r == COMPRESSION_STATUS_OK && got < N + 1) { if (!s.src_size && at < n) { s.src_ptr = out + at; s.src_size = n - at < 77 ? n - at : 77; at += s.src_size; } s.dst_ptr = back + got; s.dst_size = N - got < 999 ? N - got : 999; r = compression_stream_process(&s, at == n ? COMPRESSION_STREAM_FINALIZE : 0); got = (size_t)(s.dst_ptr - back); }
  CHECK(r == COMPRESSION_STATUS_END && got == N && !memcmp(in, back, N)); CHECK(compression_stream_destroy(&s) == COMPRESSION_STATUS_OK && !s.state);
  CHECK(!compression_decode_buffer(back, N, out, n / 2, NULL, COMPRESSION_ZLIB)); CHECK(compression_stream_init(&s, COMPRESSION_STREAM_DECODE, COMPRESSION_LZFSE) == COMPRESSION_STATUS_ERROR);
}
static void quiet(void *x, const char *f, ...) {}
static void xml(void) {
  const char *text = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><r xmlns:a=\"urn:a\"><a:b n=\"1\">Gr\xfc\xdf""e</a:b><c>2</c><c>40</c></r>";
  xmlDocPtr d = xmlReadMemory(text, (int)strlen(text), NULL, NULL, 0); CHECK(d); if (!d) return;
  xmlXPathContextPtr c = xmlXPathNewContext(d); CHECK(!xmlXPathRegisterNs(c, BAD_CAST "x", BAD_CAST "urn:a")); xmlXPathObjectPtr o = xmlXPathEval(BAD_CAST "sum(//c)", c); CHECK(o && o->floatval == 42); xmlXPathFreeObject(o);
  o = xmlXPathEval(BAD_CAST "string(//x:b)", c); CHECK(o && !strcmp((char *)o->stringval, "Gr\xc3\xbc\xc3\x9f""e")); xmlXPathFreeObject(o); xmlXPathFreeContext(c);
  const char *sheet = "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:m=\"http://exslt.org/math\"><xsl:output method=\"text\"/><xsl:template match=\"/\"><xsl:for-each select=\"//c\"><xsl:sort data-type=\"number\" order=\"descending\"/><xsl:value-of select=\".\"/>,</xsl:for-each><xsl:value-of select=\"m:max(//c)\"/></xsl:template></xsl:stylesheet>";
  exsltRegisterAll(); xsltStylesheetPtr s = xsltParseStylesheetDoc(xmlReadMemory(sheet, (int)strlen(sheet), NULL, NULL, 0)); CHECK(s); xmlDocPtr r = xsltApplyStylesheet(s, d, NULL); CHECK(r); xmlChar *out = NULL; int n = 0;
  CHECK(!xsltSaveResultToString(&out, &n, r, s) && n == 7 && !memcmp(out, "40,2,40", 7)); xmlFree(out); xmlFreeDoc(r); xsltFreeStylesheet(s); xmlFreeDoc(d);
  xmlSetGenericErrorFunc(NULL, quiet); CHECK(!xmlReadMemory("<a><b></a>", 10, NULL, NULL, XML_PARSE_NOERROR)); const char *bomb = "<!DOCTYPE a [<!ENTITY x \"yyyyyyyyyy\"><!ENTITY f SYSTEM \"file:///etc/passwd\">]><a>&f;</a>"; d = xmlReadMemory(bomb, (int)strlen(bomb), NULL, NULL, XML_PARSE_NOERROR | XML_PARSE_NONET); CHECK(d); xmlFreeDoc(d);
  d = htmlReadMemory("<p>one<p>two", 12, NULL, NULL, HTML_PARSE_NOERROR); c = xmlXPathNewContext(d); o = xmlXPathEval(BAD_CAST "count(//p)", c); CHECK(o && o->floatval == 2); xmlXPathFreeObject(o); xmlXPathFreeContext(c); xmlFreeDoc(d);
}

static void squares(sqlite3_context *c, int n, sqlite3_value **v) { sqlite3_int64 x = sqlite3_value_int64(v[0]); sqlite3_result_int64(c, x * x); }
static int one(sqlite3 *d, const char *q) { sqlite3_stmt *s = NULL; int r = -1; if (!sqlite3_prepare_v2(d, q, -1, &s, NULL) && sqlite3_step(s) == SQLITE_ROW) r = sqlite3_column_int(s, 0); sqlite3_finalize(s); return r; }
static void *add(void *path) { sqlite3 *d; long bad = sqlite3_open(path, &d); sqlite3_busy_timeout(d, 20000); for (int i = 0; i < 25; i++) bad += sqlite3_exec(d, "insert into t(v) values(1)", NULL, NULL, NULL) != 0; sqlite3_close(d); return (void *)bad; }
static void base(void) {
  char dir[] = "/tmp/mxe-libs-XXXXXX", path[64]; CHECK(mkdtemp(dir)); snprintf(path, sizeof path, "%s/a.db", dir); sqlite3 *d = NULL; CHECK(!sqlite3_open(path, &d));
  char *mode = NULL; sqlite3_stmt *s; CHECK(!sqlite3_prepare_v2(d, "pragma journal_mode=wal", -1, &s, NULL) && sqlite3_step(s) == SQLITE_ROW); mode = strdup((const char *)sqlite3_column_text(s, 0)); sqlite3_finalize(s); CHECK(!strcmp(mode, "wal")); free(mode);
  CHECK(!sqlite3_exec(d, "create table t(id integer primary key, v int); create virtual table f using fts5(x); insert into f values('red apple'),('green pear')", NULL, NULL, NULL)); CHECK(one(d, "select count(*) from f where f match 'pear'") == 1);
  pthread_t t[4]; void *bad; for (int i = 0; i < 4; i++) pthread_create(&t[i], NULL, add, path); for (int i = 0; i < 4; i++) { pthread_join(t[i], &bad); CHECK(!bad); }
  CHECK(one(d, "select count(*) from t") == 100); CHECK(!sqlite3_create_function_v2(d, "sq", 1, SQLITE_UTF8, NULL, squares, NULL, NULL, NULL)); CHECK(one(d, "select sq(12)") == 144); CHECK(one(d, "select json_extract('{\"a\":7}','$.a')") == 7);
  CHECK(!sqlite3_exec(d, "begin; delete from t; rollback", NULL, NULL, NULL)); CHECK(one(d, "select count(*) from t") == 100); CHECK(!sqlite3_close(d)); CHECK(!sqlite3_open(path, &d) && one(d, "pragma quick_check") != 1 && one(d, "select sum(v) from t") == 100); sqlite3_close(d);
  unlink(path); CHECK(!rmdir(dir));
}

typedef struct { double x, y; } Point; typedef struct { long a, b, c; } Large;
static double mix(int a, double b, Point p, float f, long c) { return a + b + p.x * p.y + f + (double)c; }
static Large large(long a) { return (Large){a, a + 1, a + 2}; }
static void handler(ffi_cif *c, void *r, void **a, void *x) { *(double *)r = *(int *)a[0] + ((Point *)a[1])->y + *(double *)a[2] + *(int *)x; }
static void calls(void) {
  ffi_type *of[] = {&ffi_type_double, &ffi_type_double, NULL}, point = {0, 0, FFI_TYPE_STRUCT, of}, *three[] = {&ffi_type_slong, &ffi_type_slong, &ffi_type_slong, NULL}, big = {0, 0, FFI_TYPE_STRUCT, three}; ffi_cif c;
  ffi_type *t[] = {&ffi_type_sint32, &ffi_type_double, &point, &ffi_type_float, &ffi_type_slong}; int a = 1; double b = 2.5, r = 0; Point p = {3, 4}; float f = .5f; long l = 100; void *v[] = {&a, &b, &p, &f, &l};
  CHECK(ffi_prep_cif(&c, FFI_DEFAULT_ABI, 5, &ffi_type_double, t) == FFI_OK); ffi_call(&c, FFI_FN(mix), &r, v); CHECK(r == 116);
  ffi_type *u[] = {&ffi_type_slong}; Large g; CHECK(ffi_prep_cif(&c, FFI_DEFAULT_ABI, 1, &big, u) == FFI_OK); ffi_call(&c, FFI_FN(large), &g, (void *[]){&l}); CHECK(g.a == 100 && g.c == 102);
  char line[64]; char *to = line; size_t n = sizeof line; const char *how = "%d %.1f %s"; char *word = "x"; ffi_type *w[] = {&ffi_type_pointer, &ffi_type_ulong, &ffi_type_pointer, &ffi_type_sint32, &ffi_type_double, &ffi_type_pointer}; int made = 0; ffi_arg back;
  CHECK(ffi_prep_cif_var(&c, FFI_DEFAULT_ABI, 3, 6, &ffi_type_sint32, w) == FFI_OK); ffi_call(&c, FFI_FN(snprintf), &back, (void *[]){&to, &n, &how, &a, &b, &word}); made = (int)back; CHECK(made == 7 && !strcmp(line, "1 2.5 x"));
  // Many of them, so that the memory of one is used again.
  int add = 1000; ffi_cif k; ffi_type *q[] = {&ffi_type_sint32, &point, &ffi_type_double}; CHECK(ffi_prep_cif(&k, FFI_DEFAULT_ABI, 3, &ffi_type_double, q) == FFI_OK); int good = 0;
  for (int i = 0; i < 300; i++) { double (*code)(int, Point, double) = NULL; ffi_closure *m = ffi_closure_alloc(sizeof *m, (void **)&code); if (!m) break; if (ffi_prep_closure_loc(m, &k, handler, &add, (void *)code) == FFI_OK && code(i, p, .5) == i + 1004.5) good++; if (i % 3) ffi_closure_free(m); } CHECK(good == 300);
}
// expat: names with their namespace, text in pieces, and an entity that grows without end.
#include <expat.h>
static char seen[128];
static void XMLCALL opened(void *x, const XML_Char *name, const XML_Char **more) { strlcat(seen, name, sizeof seen); strlcat(seen, more[0] ? "+" : ";", sizeof seen); }
static void XMLCALL letters(void *x, const XML_Char *t, int n) { strncat(seen, t, (size_t)n); }
static void events(void) {
  const char *text = "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a:r xmlns:a=\"urn:a\" n=\"1\"><b>\xfc</b></a:r>"; const int half = 60, all = (int)strlen(text);
  XML_Parser p = XML_ParserCreateNS(NULL, '!'); CHECK(p); XML_SetElementHandler(p, opened, NULL); XML_SetCharacterDataHandler(p, letters);
  CHECK(XML_Parse(p, text, half, 0) == XML_STATUS_OK && XML_Parse(p, text + half, all - half, 1) == XML_STATUS_OK); CHECK(!strcmp(seen, "urn:a!r+b;\xc3\xbc")); XML_ParserFree(p);
  p = XML_ParserCreate(NULL); CHECK(XML_Parse(p, "<a><b></a>", 10, 1) == XML_STATUS_ERROR && XML_GetErrorCode(p) == XML_ERROR_TAG_MISMATCH); XML_ParserFree(p);
  char many[4096] = "<!DOCTYPE a [<!ENTITY x0 \"yyyyyyyyyyyyyyyyyyyy\">"; for (int i = 1; i < 12; i++) { char one[128]; snprintf(one, sizeof one, "<!ENTITY x%d \"&x%d;&x%d;&x%d;&x%d;&x%d;&x%d;&x%d;&x%d;\">", i, i - 1, i - 1, i - 1, i - 1, i - 1, i - 1, i - 1, i - 1); strlcat(many, one, sizeof many); }
  strlcat(many, "]><a>&x11;</a>", sizeof many); p = XML_ParserCreate(NULL); CHECK(XML_Parse(p, many, (int)strlen(many), 1) == XML_STATUS_ERROR && XML_GetErrorCode(p) == XML_ERROR_AMPLIFICATION_LIMIT_BREACH); XML_ParserFree(p);
}
int main(void) { xml(); packed(); events(); base(); calls(); printf("libs: %d checks, %d failures\n", checks, failures); return failures != 0; }
