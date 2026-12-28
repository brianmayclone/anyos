# Optional Metal diagnostics for MXE on ARM64

These probes run separately from the normal examples and regression tests.
Build a Mach-O executable against an existing local MXE framework tree.
The builder creates temporary object files and a linker stub outside that
tree. No SDK, new host build or download is required.

```sh
python3 -B tests/mxe/probes/build.py --root "$MXE_ROOT" --emit build/metal-probes
"$MXE_HOST" build/metal-probes/metal-probes-arm64 all
```

Set `MXE_HOST` to the matching ARM64 host executable and export `MXE_ROOT`.
For a prepared anyOS test image, add only the probe executable under
`/System/mxe/tests` and run `mxe run /System/mxe/tests/metal-probes-arm64`.
Omit the argument for all probes or select one of the following names.

* `sync` compares producer and consumer compute kernels on untracked
  textures. One pair uses separate encoders with a fence. Two pairs request
  concurrent dispatch in one encoder with a texture-scope barrier or a
  resource-list barrier. Each pair repeats the workload on fresh textures
  with the synchronization calls omitted. A mirrored, swizzled color
  pattern is checked at every pixel. The omitted case has no guaranteed
  outcome on a concurrent backend. Identical results are inconclusive.
* `heap` requests two shared buffers at the same nonzero aligned placement
  offset and checks writes through each view plus an independent guard.
  It also checks a texture's reported placement offset. A separate
  automatic heap tests whether marking a live allocation aliasable frees
  its capacity. CPU observations here do not establish GPU alias ordering.
* `mixed` checks reflection and explicit descriptor creation for a texture
  and an integer in the same table. Dispatch requires a recognized shader
  layout so an unsupported table cannot be misinterpreted as a texture.
* `nested` checks the parent encoder and its child-encoder method. When
  the latter is unavailable it separately tests GPU pointer traversal with
  a manually described child table. The output identifies that fallback.

Exit status zero means the diagnostic ran. Read the capability lines for
unsupported or inconclusive results. An incorrect synchronized image,
corrupted guard, shader output mismatch or failed prerequisite returns
one. An unknown probe name returns two.

## Baseline at 19d9456a4

The Vulkan backend issues a barrier after every compute dispatch in
`system/mxe/metal/commands.cpp`. MXE returns a serial encoder for the
concurrent request, and the Metal fence and barrier methods in
`system/mxe/small/Metal/encoders.m` have empty bodies. All three pairs
returned the correct 512 pixels with and without explicit synchronization.

Both placement buffer views and the texture reported zero instead of the
requested 65536 offset. The views shared no writes, and the automatic heap
could not reuse the marked allocation. The mixed shader compiled but both
encoders were unavailable. The nested parent exposed no child encoder.
The manually described child returned 412 with an intact guard.
