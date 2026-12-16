// Independent CPU reference for libinfer's two TinyStories fixtures.
// Built separately against libllama 8681 and libggml 0.9.11, see README.md.
#define _POSIX_C_SOURCE 200809L
#include <llama.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { CONTEXT = 128, OUTPUT = 24, WARMUP = 5, SAMPLES = 31 };
static const char prompt[] = "Once upon a time";

static double now_ms(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) {
        perror("clock_gettime");
        exit(EXIT_FAILURE);
    }
    return 1000. * t.tv_sec + 1e-6 * t.tv_nsec;
}

static int order(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static int measure(struct llama_context *ctx, const struct llama_vocab *vocab,
                   struct llama_sampler *sampler) {
    llama_token expected[OUTPUT];
    double ms[SAMPLES];
    for (int iter = -WARMUP; iter < SAMPLES; iter++) {
        llama_token input[CONTEXT], tokens[OUTPUT];
        char text[1024];
        int offset = 0;
        double start = now_ms();
        llama_memory_clear(llama_get_memory(ctx), true);
        llama_sampler_reset(sampler);
        int n = llama_tokenize(vocab, prompt, strlen(prompt), input, CONTEXT, true, false);
        if (n <= 0 || n + OUTPUT - 1 > CONTEXT ||
            llama_decode(ctx, llama_batch_get_one(input, n))) {
            return 1;
        }
        for (int i = 0; i < OUTPUT; i++) {
            tokens[i] = llama_sampler_sample(sampler, ctx, -1);
            if (llama_vocab_is_eog(vocab, tokens[i])) return 1;
            if (i + 1 < OUTPUT && llama_decode(ctx, llama_batch_get_one(tokens + i, 1))) {
                return 1;
            }
        }
        for (int i = 0; i < OUTPUT; i++) {
            int room = (int)sizeof(text) - offset - 1;
            int k = llama_token_to_piece(vocab, tokens[i], text + offset, room, 0, false);
            if (k < 0 || k > room) return 1;
            offset += k;
        }
        text[offset] = 0;
        double elapsed = now_ms() - start;
        if (iter == -WARMUP) {
            memcpy(expected, tokens, sizeof(tokens));
            printf("prompt ids");
            for (int i = 0; i < n; i++) printf(" %d", input[i]);
            printf("\ngenerated ids");
            for (int i = 0; i < OUTPUT; i++) printf(" %d", tokens[i]);
            printf("\noutput %s\n", text);
        } else if (memcmp(expected, tokens, sizeof(tokens))) {
            fprintf(stderr, "greedy tokens changed between repetitions\n");
            return 1;
        }
        if (iter >= 0) ms[iter] = elapsed;
    }
    qsort(ms, SAMPLES, sizeof(double), order);
    double median = ms[SAMPLES / 2];
    if (median <= 0) return 1;
    // LXE may report only whole milliseconds. Sum all samples so a short
    // generation's throughput need not be inferred from a rounded median.
    double total = 0;
    for (int i = 0; i < SAMPLES; ++i) total += ms[i];
    printf("total %.4f ms, %.1f tokens/s across %d tokens\n",
           total, OUTPUT * SAMPLES * 1000. / total, OUTPUT * SAMPLES);
    printf("median %.4f ms, %.1f tokens/s (31 samples, p10/p90 %.4f/%.4f ms)\n",
           median, OUTPUT * 1000. / median, ms[3], ms[27]);
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 3) {
        fprintf(stderr, "usage: %s GGUF CPU_BACKEND_SO\n", argv[0]);
        return 2;
    }
    // Explicit selection keeps CPU comparisons on the requested SIMD class.
    if (!ggml_backend_load(argv[2])) return 1;
    struct llama_model_params mp = llama_model_default_params();
    mp.n_gpu_layers = 0;
    struct llama_model *model = llama_model_load_from_file(argv[1], mp);
    if (!model) return 1;
    struct llama_context_params cp = llama_context_default_params();
    cp.n_ctx = CONTEXT;
    cp.n_threads = cp.n_threads_batch = 1;
    struct llama_context *ctx = llama_init_from_model(model, cp);
    struct llama_sampler *sampler = llama_sampler_init_greedy();
    printf("model %s backend %s\n", argv[1], argv[2]);
    int rc = !ctx || !sampler || measure(ctx, llama_model_get_vocab(model), sampler);
    if (rc) fprintf(stderr, "failed to generate 24 tokens for the test fixture\n");
    if (sampler) llama_sampler_free(sampler);
    if (ctx) llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
    return rc;
}
