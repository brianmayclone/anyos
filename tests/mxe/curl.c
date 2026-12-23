// libz and libcurl. Arguments are addresses: "+URL" has to load, "-URL" has
// to be refused because of its certificate.
#include <curl/curl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <zlib.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)
static size_t take(char *p, size_t s, size_t n, void *to) { *(size_t *)to += s * n; return s * n; }

int main(int argc, char **argv) {
  enum { N = 200000 };
  unsigned char *a = malloc(N), *b = malloc(N), *c = malloc(N + 1000); uLongf packed = N + 1000, plain = N;
  for (int i = 0; i < N; i++) a[i] = (unsigned char)(i * i >> 7);
  CHECK(compress(c, &packed, a, N) == Z_OK && packed < N); CHECK(uncompress(b, &plain, c, packed) == Z_OK && plain == N && !memcmp(a, b, N));
  c[packed / 2] ^= 0x55; plain = N; CHECK(uncompress(b, &plain, c, packed) != Z_OK); CHECK(crc32(0, (const Bytef *)"123456789", 9) == 0xcbf43926);

  CHECK(curl_global_init(CURL_GLOBAL_ALL) == CURLE_OK);
  curl_version_info_data *v = curl_version_info(CURLVERSION_NOW); CHECK(v->features & CURL_VERSION_SSL); CHECK(v->features & CURL_VERSION_LIBZ); CHECK(v->features & CURL_VERSION_IPV6);
  CURL *h = curl_easy_init(); char *roots = NULL; CHECK(h != NULL); CHECK(curl_easy_getinfo(h, CURLINFO_CAINFO, &roots) == CURLE_OK && roots);
  FILE *f = roots ? fopen(roots, "r") : NULL; CHECK(f != NULL); if (f) fclose(f);
  curl_easy_setopt(h, CURLOPT_URL, "https://127.0.0.1:1/"); CHECK(curl_easy_perform(h) == CURLE_COULDNT_CONNECT);
  for (int i = 1; i < argc; i++) {
    size_t n = 0; long code = 0; curl_easy_reset(h); curl_easy_setopt(h, CURLOPT_URL, argv[i] + 1); curl_easy_setopt(h, CURLOPT_TIMEOUT, 15L);
    curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, take); curl_easy_setopt(h, CURLOPT_WRITEDATA, &n); curl_easy_setopt(h, CURLOPT_ACCEPT_ENCODING, "");
    CURLcode r = curl_easy_perform(h); curl_easy_getinfo(h, CURLINFO_RESPONSE_CODE, &code); printf("%s: %s, %ld, %zu bytes\n", argv[i], curl_easy_strerror(r), code, n);
    if (argv[i][0] == '+') CHECK(r == CURLE_OK && code == 200 && n > 0); else CHECK(r == CURLE_PEER_FAILED_VERIFICATION && n == 0);
  }
  curl_easy_cleanup(h); curl_global_cleanup(); printf("%d checks, %d failures\n", checks, failures); return failures != 0;
}
