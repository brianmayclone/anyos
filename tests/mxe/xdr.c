// Check each stream against the wire format independently of the round trip.
#include <stdio.h>
#include <string.h>
#include <rpc/xdr.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("FAIL %d: %s\n", __LINE__, #x); } } while (0)

static const unsigned char wire[] = {
  0xff, 0xff, 0xff, 0xd6,                         // -42
  0xbf, 0xf1, 0x99, 0x99, 0x99, 0x99, 0x99, 0x9a, // -1.1
  0, 0, 0, 2, 'h', 'i', 0, 0,
  0, 0, 0, 3, 0x80, 0, 0xff, 0
};

static void encode(XDR *x) {
  int i = -42;
  double d = -1.1;
  unsigned n = 3;
  char *s = "hi", *b = "\x80\0\xff";
  CHECK(xdr_int(x, &i) && xdr_getpos(x) == 4);
  CHECK(xdr_double(x, &d) && xdr_getpos(x) == 12);
  CHECK(xdr_string(x, &s, 2) && xdr_getpos(x) == 20);
  CHECK(xdr_bytes(x, &b, &n, 3) && xdr_getpos(x) == sizeof wire);
}

static void decode(XDR *x) {
  int i = 0;
  double d = 0;
  unsigned n = 0;
  char *s = NULL, *b = NULL;
  CHECK(xdr_int(x, &i) && i == -42);
  CHECK(xdr_double(x, &d) && d == -1.1);
  CHECK(xdr_string(x, &s, 2) && s && !memcmp(s, "hi", 3));
  CHECK(xdr_bytes(x, &b, &n, 3) && n == 3 && b && !memcmp(b, wire + 24, 3));
  CHECK(xdr_getpos(x) == sizeof wire && !xdr_int(x, &i));
  d = 0;
  CHECK(xdr_setpos(x, 4) && xdr_double(x, &d) && d == -1.1 && xdr_getpos(x) == 12);
  XDR release = { .x_op = XDR_FREE };
  CHECK(xdr_string(&release, &s, 2) && !s);
  CHECK(xdr_bytes(&release, &b, &n, 3) && !b);
}

static void memory(void) {
  XDR x;
  char buf[sizeof wire + 4];
  memset(buf, '!', sizeof buf);
  xdrmem_create(&x, buf, sizeof wire, XDR_ENCODE);
  char *invalid = "text";
  CHECK(!xdr_bytes(&x, &invalid, NULL, 4) && !xdr_getpos(&x));
  encode(&x);
  int i = 1;
  CHECK(!xdr_int(&x, &i) && !memcmp(buf + sizeof wire, "!!!!", 4));
  CHECK(!xdr_setpos(&x, sizeof wire + 1));
  xdr_destroy(&x);
  CHECK(!memcmp(buf, wire, sizeof wire));

  memcpy(buf, wire, sizeof wire);
  xdrmem_create(&x, buf, sizeof wire, XDR_DECODE);
  CHECK(!xdr_bytes(&x, &invalid, NULL, 4) && !xdr_getpos(&x));
  decode(&x);
  char *s = NULL, *b = NULL;
  unsigned n = 0;
  CHECK(xdr_setpos(&x, 12) && !xdr_string(&x, &s, 1) && !s);
  CHECK(xdr_setpos(&x, 20) && !xdr_bytes(&x, &b, &n, 2) && !b);
  xdr_destroy(&x);

  // The actual bytes exist, but the final padding byte is outside the stream.
  char data[3];
  b = data;
  xdrmem_create(&x, buf + 20, 7, XDR_DECODE);
  CHECK(!xdr_bytes(&x, &b, &n, sizeof data));
  xdr_destroy(&x);
}

static void stream(void) {
  FILE *f = tmpfile();
  CHECK(f != NULL);
  if (!f) return;
  XDR x;
  xdrstdio_create(&x, f, XDR_ENCODE);
  encode(&x);
  xdr_destroy(&x);
  rewind(f);
  char buf[sizeof wire];
  CHECK(fread(buf, 1, sizeof buf, f) == sizeof buf && !memcmp(buf, wire, sizeof buf));
  rewind(f);
  xdrstdio_create(&x, f, XDR_DECODE);
  decode(&x);
  xdr_destroy(&x);
  CHECK(fclose(f) == 0);
}

int main(void) {
  memory();
  stream();
  printf("xdr: %d checks, %d failures\n", checks, failures);
  return failures != 0;
}
