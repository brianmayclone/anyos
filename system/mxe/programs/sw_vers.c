// sw_vers: the version of the system, for programs that ask by starting this command.
#include <stdio.h>
#include <string.h>
#include <sys/sysctl.h>

static const struct { const char *option, *title, *text, *value; } lines[] = {
  {"productName", "ProductName:", "macOS", NULL},
  {"productVersion", "ProductVersion:", NULL, "kern.osproductversion"},
  {"buildVersion", "BuildVersion:", NULL, "kern.osversion"},
};
enum { LINES = sizeof lines / sizeof *lines };

static const char *text(int i) {
  static char value[64];
  size_t n = sizeof value;
  return lines[i].text ? lines[i].text : sysctlbyname(lines[i].value, value, &n, NULL, 0) ? "" : value;
}

int main(int count, char **words) {
  if (count == 1) {
    for (int i = 0; i < LINES; i++) printf("%s\t\t%s\n", lines[i].title, text(i));
    return 0;
  }
  const char *asked = words[1];
  while (*asked == '-') asked++;
  for (int i = 0; i < LINES; i++)
    if (!strcmp(asked, lines[i].option)) return puts(text(i)) < 0;
  fprintf(stderr, "Usage: sw_vers [--productName|--productVersion|--buildVersion]\n");
  return 1;
}
