# libinfer

This `no_std` library borrows a complete GGUF model from the caller. Supply
a four-byte aligned, immutable byte slice for the lifetime of the model.

```rust
let mut model = libinfer::Model::from_gguf(&gguf)?;
let (continuation, generated) = model.generate_up_to("Once upon a time", 24)?;
```

Both generation methods return only the continuation and the number of
generated tokens. Each call starts with an empty KV cache. `generate` requires
room for the requested token count. `generate_up_to` caps the count at the
remaining model context and rejects an overlong prompt. The last prompt
position already yields the first prediction.

## Supported models

* Little-endian GGUF v2/v3 with dense Llama blocks, F32 normalization,
  F32 or Q8_0 matrices, optional shared input and output weights, standard
  RoPE, multi-head or grouped-query attention and SwiGLU.
* The `llama` SentencePiece vocabulary with scores, space prefix handling
  and byte fallback.
* Dense Qwen2 blocks with Q/K/V biases, grouped-query attention, NeoX
  rotary embeddings and a byte-level BPE tokenizer. The built-in single-turn
  chat format handles the tested Qwen2.5 Instruct variants. See the
  [guest test](../../tests/ai/qwen.py) for exact Q8_0 models.
* Generation uses greedy selection. Arbitrary Jinja templates, custom
  normalization rules and sampling controls are outside this API.
* The decoder checks tensor shapes, alignment, ranges and overlap before
  accessing weights. Other architectures, quantization formats, scaled RoPE
  and additional tensors are unsupported.
* The maximum prompt size is 1 MiB. The maximum model context is 131,072
  positions. The FP32 key and value cache uses
  `8 × layers × KV width × (prompt tokens + requested predictions − 1)`
  bytes, capped at 512 MiB per call.
* On x86-64, runtime selection checks CPU features and OS support for YMM
  state. The AVX2 path requires FMA and F16C. SSE4.1 also supports vector
  Q8_0 projections and SwiGLU. The SSE2 fallback uses scalar Q8_0 and
  SwiGLU. The public matrix-vector kernels and all hidden layers retain
  FP32 activations.

## Greedy Q8_0 output projection

The AVX2 backend interleaves eight vocabulary rows at load time. This
applies to a Q8_0 output matrix with at least 4,096 rows divisible by eight,
32 to 1,024 columns in whole blocks of 32 and at most 64 MiB of weights.
The extra buffer has the same size as this matrix. Unsupported shapes,
non-finite scales and failed allocations use the original FP32 path.

During decoding a first pass uses signed 16-bit activations and signed
32-bit dot products to identify potential winners. A bound on truncation
and floating-point roundoff determines which rows must be re-evaluated in
FP32. Exact ties keep the earlier vocabulary entry. Only the winning score
and index are needed for greedy decoding. The intermediate scores are
private and unsuitable for probabilities or sampling. The error bound and
fallback conditions are in [greedy.rs](src/backend/greedy.rs).

GPU calibration validates every row against the full FP32 projection.
Its timing comparison uses the CPU path that would actually serve this
request, including candidate filtering and re-evaluation.

## Prompt processing and GPU selection

The decoder processes up to eight known prompt tokens per layer at once.
The final group can be shorter. Attention at position `p` sees keys and
values only through `p`, even when later positions have already been
projected. Generated tokens still depend on the previous answer and are
decoded individually. On AVX2/FMA/F16C, the CPU reuses the same decoded
Q8_0 block for two inputs with independent FP32 accumulators.

On x86-64 anyOS with the `gpu` feature, eligible projections have at least
1,048,576 matrix coefficients. Inputs and outputs contain one contiguous
vector per token. All batch widths share the same uploaded matrix. Each
matrix is checked against the CPU at first use of a width, including
every output of every token. A bad result discards the entire group and
the CPU recomputes it. The automatic choice also compares three timed
trials per format, matrix shape and width, requiring GPU median time below
90% of CPU median time. Matrix uploads and shader compilation contribute
to the cold request time. They are excluded from those selection trials.

The normal upload budget is 512 MiB. `Model::benchmark_gpu()` raises the
budget to 2 GiB and permits slower GPU results after verification.
`Model::disable_gpu()` selects a CPU reference. `projection_counts()`
counts accepted GPU results and eligible projections per token.
`gpu_calls()` counts successful batched and individual requests to
[libgpu](../libgpu/src/compute.rs). A request may require multiple draws
or dispatches depending on tiling and device capabilities.

### Measuring chat in the guest

Install the Qwen2.5-Coder 1.5B Instruct Q8_0 file separately in a guest
with enough memory. The [Qwen guest runner](../../tests/ai/qwen.py)
checks the file digest and uses `/q.gguf` on its private image.

```text
ai bench-chat --cpu /q.gguf 24 write a rust function to add two integers
ai bench-chat --gpu /q.gguf 24 write a rust function to add two integers
```

`bench-chat` uses the same prompt format as `infer`. It reports model
loading separately, then times one cold request and three warm requests
on the same model. Each request starts with an empty KV cache and includes
tokenization, the prompt and the answer. The program checks the decoded
text, generated token count and eligible projection count on every repeat.
An explicit `--gpu` run fails if any eligible projection falls back or
if there are none. `warm_ms` is the sum of the three warm durations.
The final GPU counters include all four requests. The existing `bench`
command retains its raw completion format and 31 timed runs.

For this exact prompt, the Coder model uses 27 prompt positions and
24 predictions. The last prompt position predicts the first output,
giving 50 transformer steps. Five projections in each of 28 layers and
24 output projections give 7,024 eligible results. With all eligible
results accepted on GPU, four prompt groups require 560 batched calls
and the remaining positions and vocabulary projection require 3,244
individual calls per request.

## Reproduce the CPU tests

Run from the repository root. The default tests use synthetic inputs only.

```sh
cargo test --locked -p libinfer --features host --release --lib
```

Include the `gpu` feature to exercise upload reuse, batch validation
and device failure with an isolated test double. The Qwen reference
tests below use CPU execution. Set both variables to the verified GGUF
files from the [inference guide](../../docs/ai-inferenz.md).

```sh
export ANYOS_QWEN=/path/to/qwen2.5-0.5b-instruct-q8_0.gguf
export ANYOS_QWEN_CODER=/path/to/qwen2.5-coder-1.5b-instruct-q8_0.gguf
cargo test --locked -p libinfer --features host,gpu --release --lib \
    qwen2_ -- --ignored --test-threads=1 --nocapture
```

`qwen2_prefill_timings` alternates single-token and batched CPU prompt
processing across six requests, checks each predicted token against
llama.cpp and excludes file loading and prompt tokenization.

For the independent reference tests set `ANYOS_TINYLLAMAS` to a directory
containing these two [GGUF files](https://huggingface.co/ggml-org/models-moved/tree/main/tinyllamas)
from the [TinyLlamas series](https://huggingface.co/karpathy/tinyllamas).
The tests never fetch model data. Check the SHA-256 digests before comparing.

```text
270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d  stories260K.gguf
2eda49203f2f044f3dddf29a7dd7cc861ef5a0340f518a19613d73ba6d9c06b6  stories15M-q8_0.gguf
```

The following command checks all five prompt IDs, all 24 output IDs, the
decoded text, context boundaries and truncated files. It also measures all
available CPU paths. Choose a logical CPU available to your process.

```sh
export ANYOS_TINYLLAMAS="$PWD/build/diagnose/infer-model"
cpu=9
taskset -c "$cpu" cargo test --locked -p libinfer --features host --release --lib \
    greedy -- --include-ignored --test-threads=1 --nocapture
```

[tests/llama_cpu.c](tests/llama_cpu.c) generates independent token IDs and
timings. The following Linux example uses extracted Ubuntu amd64 packages
`libllama0` and `libllama-dev` (8681+dfsg-1), `libggml0` and `libggml-dev`
(0.9.11-1). Set `prefix` to the extracted `usr` directory. Run only the
plugins supported by the CPU and operating system.

```sh
prefix="$ANYOS_TINYLLAMAS/llama/usr"
lib="$prefix/lib/x86_64-linux-gnu"
export LD_LIBRARY_PATH="$lib:$lib/llama:$lib/ggml/backends0"
cc -std=c99 -O2 -march=x86-64-v2 -I"$prefix/include" -I"$prefix/include/llama" \
    libs/libinfer/tests/llama_cpu.c -L"$lib/llama" -L"$lib" -lllama -lggml \
    -o "$ANYOS_TINYLLAMAS/llama_cpu"
for plugin in haswell sse42; do
    for model in stories260K.gguf stories15M-q8_0.gguf; do
        taskset -c "$cpu" "$ANYOS_TINYLLAMAS/llama_cpu" \
            "$ANYOS_TINYLLAMAS/$model" "$lib/ggml/backends0/libggml-cpu-$plugin.so"
    done
done
```

## Host CPU measurements

A Linux host with an AMD Ryzen 9 9950X ran both programs on logical CPU 9,
one thread each. The Rust release build used nightly 2026-06-11 with runtime
SIMD dispatch. The C program loaded the named ggml plugin explicitly with
zero GPU layers and a context of 128. Each timed request reset the KV cache,
tokenized `Once upon a time`, evaluated the prompt, generated 24 greedy
tokens and decoded them to text. Model loading and printing were outside the
timer. libllama reused a context with cleared memory. libinfer allocated
scratch buffers per call.

Each table entry is the median of three run medians. Each run had five
warmups and 31 timed requests. Throughput divides 24 output tokens by total
request time, including prompt evaluation.

| CPU implementation | F32 260K ms | F32 tokens/s | Q8_0 15M ms | Q8_0 tokens/s |
| --- | ---: | ---: | ---: | ---: |
| libinfer scalar | 1.7694 | 13,564 | 109.8579 | 218 |
| libinfer SSE4.1 | 0.5633 | 42,606 | 26.3163 | 912 |
| libllama SSE4.2 | 3.0162 | 7,957 | 27.2769 | 880 |
| libinfer AVX2/FMA | 0.4619 | 51,959 | 9.6212 | 2,494 |
| libllama Haswell | 1.6838 | 14,253 | 11.7812 | 2,037 |

All CPU paths agreed on the five prompt IDs and all 24 output IDs for both
fixtures. The 260K fixture has only 512 vocabulary entries. The 15M fixture
uses 32,000 entries with 288 columns per row. On the latter, the measured
AVX2 throughput with a loaded model was 22.5% higher than libllama Haswell.
Before interleaving and candidate selection libinfer took 14.4359 ms
per request on the same host.

The 15M packed output weights use 9,792,000 extra bytes. For a separate
load-time check we repeatedly created the model from the same in-memory
GGUF slice before each request. After five warmups, the 31-sample median
was 4.98 ms for model construction and 14.74 ms for construction plus
the first request. These figures exclude disk I/O. Prefer reusing a loaded
model. Results depend on CPU load, model shape, context length, virtual
machine scheduling and GPU use.
