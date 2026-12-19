#include <stdint.h>
// Release metadata from the verified manifests and resource tables.
// The runtime does not accept a class, path or digest from a caller.
struct game_profile {
  const char *profile, *id, *launcher, *title, *data;
  unsigned minimum, target, theme, label;
  const uint16_t *resource;
  size_t resource_size, size;
  unsigned char digest[32];
};
static const struct game_profile *game;
static const struct game_profile *find_game(const char *id) {
  static const struct game_profile games[] = {
      {"org.anyos.axe.fdroid.unciv",
       "com.unciv.app",
       "com.unciv.app.AndroidLauncher",
       "Unciv",
       "/data/user/0/com.unciv.app",
       21,
       36,
       0x7f0b0000,
       0x7f0a0011,
       u"com.unciv.app:string/app_name",
       29,
       27662625,
       {0xfa, 0x1b, 0x42, 0x9b, 0x5a, 0xc3, 0xc9, 0x69, 0x8e, 0x32, 0xc3,
        0xab, 0x28, 0x46, 0x70, 0xaa, 0xb6, 0xad, 0x5d, 0xed, 0x1,  0xe5,
        0x2d, 0x4,  0x7a, 0x7f, 0xe0, 0x5e, 0xbe, 0x1b, 0xa7, 0x1f}},
      {"org.anyos.axe.fdroid.feudal",
       "de.sesu8642.feudaltactics",
       "de.sesu8642.feudaltactics.android.AndroidLauncher",
       "Feudal Tactics",
       "/data/user/0/de.sesu8642.feudaltactics",
       24,
       36,
       0x7f0a0000,
       0x7f090001,
       u"de.sesu8642.feudaltactics:string/app_name",
       41,
       9855266,
       {0x29, 0x93, 0x6e, 0xe8, 0x2d, 0x34, 0x40, 0x22, 0xfb, 0x11, 0xd2,
        0x31, 0x7a, 0xba, 0x54, 0xe8, 0xb9, 0xea, 0x1a, 0x88, 0x98, 0x7c,
        0x45, 0xc8, 0x82, 0x16, 0x56, 0x64, 0xab, 0xcb, 0x9d, 0x9e}},
      {"org.anyos.axe.fdroid.shattered",
       "com.shatteredpixel.shatteredpixeldungeon",
       "com.shatteredpixel.shatteredpixeldungeon.android.AndroidLauncher",
       "Shattered Pixel Dungeon",
       "/data/user/0/com.shatteredpixel.shatteredpixeldungeon",
       21,
       37,
       0x7f0a0000,
       0x0,
       NULL,
       0,
       30517605,
       {0x15, 0xb2, 0x9,  0x36, 0x88, 0x7e, 0xcd, 0x3f, 0x3a, 0x18, 0x95,
        0xcc, 0x89, 0xd,  0xa9, 0xe7, 0x31, 0x80, 0xff, 0xd6, 0xc1, 0xdc,
        0x72, 0x6d, 0x7f, 0x9f, 0x8a, 0xef, 0x65, 0x8f, 0x5c, 0xbd}},
  };
  for (size_t i = 0; i < sizeof games / sizeof games[0]; i++)
    if (!__builtin_strcmp(id, games[i].profile))
      return &games[i];
  return NULL;
}
