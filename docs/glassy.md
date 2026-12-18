# Glassy

Open **Settings → Display → Appearance**. Glassy changes how the Dock and quick search show the desktop behind them. Press **Alt+R** over a photograph, then move the pointer near the edge of the search panel. Straight lines in the photograph should curve near the edge while the text stays sharp.

| Mode | Behaviour |
| --- | --- |
| Automatic (default) | Enables the material when the active display reports accelerated 2D or 3D. A verified physical graphics driver can run the fragment shader. Otherwise the compositor computes the lens on the CPU. |
| Off | Keeps each app’s ordinary appearance, including the standard search blur. |
| On | Enables the material even on a simple framebuffer, with the same hardware checks and CPU fallback. |

The **Blur** slider controls the proportion of diffuse light. The four labels run from Minimal to Much. Little is the default. Settings saves the mode and blur independently in the current user profile. Values outside 10–60 are clamped on read. The default is 25.

## Application integration

Set the normal window background first. The client can opt in using the following call.

```rust
libanyui_client::set_glass(&window, 0, 0, 0, 0, 20);
```

Coordinates and radius are logical pixels. Zero width and height follow the whole window. Use a local rectangle for a surface surrounded by transparent margins, as the Dock does for its pill. A zero radius clears the request. Older UI libraries keep the normal appearance. The optional export sends command `0x103B` with the window ID, owner TID and two packed words. Each word stores a pair of 14-bit coordinates or dimensions and one nibble of the radius. The compositor checks window ownership and clips to the window and output. Policy updates use `0x103A` with mode and blur. An unchanged field carries `u32::MAX`.

The compositor samples the wallpaper and windows underneath the surface before compositing client content. A quartic lens profile, Snell refraction, small wavelength-dependent sampling offsets, grazing reflections and a soft band of concentrated light give the rim depth. The pointer changes the highlights. A short eased entrance and damped motion settle into a cached backdrop. Contrast adjustment applies only to particularly bright or dark backgrounds. The diffuse pass can run at half resolution on large regions. Refraction and rounded coverage run at full resolution after upsampling.

## Verification and limits

```sh
rustc --edition 2021 --test -O system/compositor/compositor/src/compositor/glassy_cpu.rs -o build/glassy-cpu
build/glassy-cpu
rustc --edition 2021 --test -O tests/compositor_pixels.rs -o build/comp-pixels
build/comp-pixels
python3 tests/graphics/glass_egl.py
```

The optional Linux EGL test compiles the same fragment source on a host GPU and checks pixel changes after moving the light, changing the theme and varying the lens. Exit 77 means no supported hardware device. The guest uses the anyOS GLSL compiler to produce TGSI at build time. Its runtime probe checks shader creation, both scene textures, orientation and pixel readback. Virtual GPUs and firmware scanout cannot pass the physical shader gate. Native AMD and NVIDIA drivers still need an eligible 3D implementation. A passing host test alone cannot validate those drivers.

The current effect covers fully visible primary-output surfaces up to 1,200,000 pixels. Clipped surfaces, secondary outputs, VRAM-only windows and larger requests keep the standard appearance. The shader requires scene capture and readback. Measure the cost on physical hardware before expanding the default scope. The CPU and GPU use slightly different interpolation and highlight approximations.

To verify a change, capture the same search query over the bridge wallpaper with Glassy Off and On at Little. Repeat over the night wallpaper with the Dock crossing the snow line. Check that the scene moves at the rim, the centre and labels stay stable, transparent corners keep the underlying wallpaper, and switching Off immediately clears the effect. Compare the same coordinates before and after pointer movement.
