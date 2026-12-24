# Opacity micromaps

`micromap DRIVER.so` checks `VK_EXT_opacity_micromap` of a Vulkan driver for Android. It sends
a ray through the middle of every small part of sixteen triangles and compares each answer with
the reference code of the extension: all levels from 0 to 6, two and four states, the special
values, every type of index, the flags of rays, instances and geometry, and maps that were
copied or stored and read back.

Build it with the Android NDK and glslang, start it inside the Android tree:

```
glslangValidator -V --target-env vulkan1.3 --vn rays rays.comp -o rays.h
x86_64-linux-android34-clang -O1 -I. -I MESA/include -I MESA/include/android_stub micromap.c -ldl -o micromap
```

It ends with `MICROMAP_OK 47185920 rays, 0 wrong`.
