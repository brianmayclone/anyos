// Android goes on without the code that was translated in advance when it does
// not fit, only slower and without a word. Its memory map tells: the runtime
// makes boot.oat executable once it has accepted it.
#include "prepared.h"

#include <stdio.h>
#include <string.h>

bool axe_prepared() {
  FILE *maps = fopen("/proc/self/maps", "re");
  if (!maps) return false;
  char line[512];
  bool found = false;
  // It lies far in front, so this ends after a few lines.
  while (!found && fgets(line, sizeof line, maps))
    found = strstr(line, " r-xp ") && strstr(line, "/boot.oat");
  fclose(maps);
  return found;
}
