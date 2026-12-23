# Glassy

Open **Settings → Display → Appearance**. Glassy is available only after the active physical GPU has rendered the compositor shader and passed a pixel readback test. On a supported system, open quick search with **Alt+R** over a photograph and move the pointer near the panel edge. The photograph should curve near the edge while the text stays sharp.

| Mode | Behaviour |
| --- | --- |
| Automatic (default) | Enables the material while the physical GPU and shader probe are valid. Settings shows Automatic (Off) when unavailable. |
| Off | Keeps each app’s ordinary appearance, including the standard search blur. |
| On | Appears only with verified shader support. A saved On preference displays as Off during an outage and resumes when the verified device is available again. |

The **Blur** slider controls the proportion of diffuse light when Glassy is active. The four labels run from Minimal to Much. Little is the default. Settings saves the mode and blur independently in the current user profile. Values outside 10–60 are clamped on read. The default is 25.

## Application integration

Set the normal window background first. The client can opt in using the following call.

```rust
libanyui_client::set_glass(&window, 0, 0, 0, 0, 20);
```

Coordinates and radius are logical pixels. Zero width and height follow the whole window. Use a local rectangle for a surface surrounded by transparent margins, as the Dock does for its pill. In a window with `WIN_FLAG_ALPHA_HIT_TEST`, such a rectangle also decides about clicks: outside it, only pixels with at least half opacity take them, so a drawn shadow lets them through. A zero radius clears the request. Older UI libraries keep the normal appearance. The optional export sends command `0x103B` with the window ID, owner TID and two packed words. Each word stores a pair of 14-bit coordinates or dimensions and one nibble of the radius. The compositor checks window ownership and clips to the window and output. Policy updates use `0x103A` with mode and blur. An unchanged field carries `u32::MAX`. The compositor rejects On requests without a successful probe. The shared uisys display word at offset `0x1C` reports availability in bit 0 and active rendering in bit 1. This word is a display hint for clients. The renderer makes its decision from its own verified driver state.

The compositor revokes Glassy on context loss, a failed draw or failed readback. It discards stale backdrop caches and the saved driver program. An unsuccessful adapter remains ineligible until its capabilities change. Standard search and Dock tints are restored. There is no software lens.

The compositor samples the wallpaper and windows underneath the surface before compositing client content. A quartic lens profile, Snell refraction, small wavelength-dependent sampling offsets, grazing reflections and a soft band of concentrated light give the rim depth. The pointer changes the highlights. A short eased entrance and damped motion settle into a cached backdrop. Contrast adjustment applies only to particularly bright or dark backgrounds. The diffuse pass can run at half resolution on large regions. Refraction and rounded coverage run at full resolution after upsampling.

The lens width is three eighths of the shorter side, capped at 76 physical pixels. A 580 × 192 search panel uses a 72-pixel band and a 436 × 64 Dock uses 24 pixels. The corner radius controls the outline. The colour channels spread apart toward the rim and converge in the centre.

## Native GPU path

The compositor first checks the active PCI adapter for a verified Glassy queue. A physical GPU can drive the shader while firmware still owns scanout. The fallback 3D path requires isolated contexts and the compiled fragment program. Virtual adapters and a firmware framebuffer alone cannot enable Glassy.

The [native contract](../libs/libgpu_abi/src/glass.rs) uses operation 32 of syscall 520. Only the compositor can submit this operation. It supplies the adapter identity, twelve material parameters and two BGRA8 images. The kernel checks the dimensions and constants and takes private snapshots. The device executes a fixed program. The kernel copies the result to the diffuse image only after completion. A failed dispatch revokes that queue without disabling independent matrix or grid operations.

The native drivers and the compositor each test an asymmetric 32 × 32 image before enabling the material. The [AMD path](../tests/graphics/amd.md) uses a dedicated AQL queue and wave32 code for GFX1036 or GFX1100. The [NVIDIA path](../tests/graphics/nvidia.md) uses a private Blackwell compute channel and an SM120 program generated from the fragment source.

**Boot status.** Both physical paths still require device startup work. AMD needs authenticated firmware and an isolated, mapped AQL queue. NVIDIA needs the GSP and an active graphics channel. Until those resources exist and readback succeeds, Automatic stays off on those devices.

## Verification and limits

```sh
rustc --edition 2021 --test -O system/compositor/compositor/src/compositor/glassy_policy.rs -o build/glassy-policy
build/glassy-policy
rustc --edition 2021 --test -O tests/compositor_pixels.rs -o build/comp-pixels
build/comp-pixels
rustc --edition 2021 --test -O tests/graphics/glassy_native.rs -o build/glassy-native
build/glassy-native
python3 tests/graphics/glass_egl.py
```

The optional Linux EGL test compiles the same fragment source on a host GPU and checks pixel changes after moving the light, changing the theme and varying the lens. Exit 77 means no supported hardware device. The test also checks that changing the pane size affects straight-edge refraction while changing only the corner radius leaves that edge stable. The anyOS GLSL compiler builds the TGSI variant at compile time.

Offline checks of the AMD GFX1100 program in Remu and a host CUDA run on an RTX 5090 both returned blue-channel values of 132, 83 and 203 at the centre, top and bottom of the probe. Offscreen Linux EGL draws on integrated Radeon graphics and an RTX 5090 agreed to within one 8-bit channel value on two captured desktop regions. These measurements cover the shader and its inputs. Physical anyOS boot and display readback still need verification.

The current effect covers fully visible primary-output surfaces up to 1,200,000 pixels with each side between 4 and 8,192 pixels. Clipped surfaces, secondary outputs, VRAM-only windows and larger requests keep the standard appearance. The shader requires scene capture and readback. Measure the cost on physical hardware before expanding the default scope.

On a software framebuffer or a virtual GPU, check that the menu excludes On, the blur slider is disabled, and search and the Dock retain their ordinary appearance. On a verified physical GPU, capture the same search query over the bridge wallpaper with Glassy Off and On at Little. Repeat over the night wallpaper with the Dock crossing the snow line. Check that the scene moves at the rim, the centre and labels stay stable, transparent corners keep the underlying wallpaper, and switching Off immediately clears the effect. Compare the same coordinates before and after pointer movement.
