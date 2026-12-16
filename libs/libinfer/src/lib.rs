//! CPU and GPU inference for dense Llama and Qwen2 models in GGUF files.
#![no_std]
extern crate alloc;

mod backend;
mod qwen;
pub use backend::Backend;

use alloc::{
    collections::{BTreeMap, BinaryHeap},
    format,
    string::String,
    vec,
    vec::Vec,
};
use core::cmp::Ordering;

type Result<T> = core::result::Result<T, &'static str>;

// GGUF v2/v3 use u64 lengths for strings, element counts and blob offsets.
// Never create a typed reference until bounds and alignment have been checked.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(n).ok_or("truncated GGUF")?;
        self.0 = rest;
        Ok(bytes)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn size(&mut self) -> Result<usize> {
        let n = u64::from_le_bytes(self.take(8)?.try_into().unwrap());
        n.try_into().map_err(|_| "GGUF size overflow")
    }
    fn string(&mut self) -> Result<&'a str> {
        let len = self.size()?;
        core::str::from_utf8(self.take(len)?).map_err(|_| "invalid UTF-8 in GGUF")
    }
    fn skip(&mut self, kind: u32, count: usize) -> Result<()> {
        let width = match kind {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4..=6 => 4,
            10..=12 => 8,
            8 => {
                for _ in 0..count {
                    let len = self.size()?;
                    self.take(len)?;
                }
                return Ok(());
            }
            _ => return Err("unsupported GGUF metadata type"),
        };
        self.take(count.checked_mul(width).ok_or("GGUF array overflow")?)?;
        Ok(())
    }
}

const MAX_VOCAB: usize = 524_288;
const MAX_CTX: usize = 131_072;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Architecture {
    Llama,
    Qwen2,
}

struct Metadata<'a> {
    arch: Architecture,
    merges: Vec<&'a str>,
    chat: bool,
    integers: BTreeMap<&'a str, usize>,
    floats: BTreeMap<&'a str, f32>,
    tokens: Vec<&'a str>,
    scores: Vec<f32>,
    types: Vec<u32>,
    bos: bool,
    prefix: bool,
}
impl<'a> Metadata<'a> {
    fn read(reader: &mut Reader<'a>, entries: usize) -> Result<Self> {
        let mut m = Self {
            arch: Architecture::Llama,
            merges: Vec::new(),
            chat: false,
            integers: BTreeMap::new(),
            floats: BTreeMap::new(),
            tokens: Vec::new(),
            scores: Vec::new(),
            types: Vec::new(),
            bos: true,
            prefix: true,
        };
        let (mut arch, mut tokenizer, mut pre) = (None, None, None);
        let mut add_bos = None;
        for _ in 0..entries {
            let name = reader.string()?;
            let ty = reader.u32()?;
            match ty {
                4 => {
                    let v = reader.u32()? as usize;
                    if m.integers.insert(name, v).is_some() {
                        return Err("duplicate GGUF parameter");
                    }
                }
                6 => {
                    let v = f32::from_bits(reader.u32()?);
                    if !v.is_finite() || m.floats.insert(name, v).is_some() {
                        return Err("invalid GGUF float");
                    }
                }
                7 => {
                    let value = reader.take(1)?[0] != 0;
                    match name {
                        "tokenizer.ggml.add_bos_token" => add_bos = Some(value),
                        "tokenizer.ggml.add_space_prefix" => m.prefix = value,
                        _ => {}
                    }
                }
                8 => {
                    let value = reader.string()?;
                    match name {
                        "general.architecture" => arch = Some(value),
                        "tokenizer.ggml.model" => tokenizer = Some(value),
                        "tokenizer.ggml.pre" => pre = Some(value),
                        "tokenizer.chat_template" => {
                            m.chat = value.contains("<|im_start|>") && value.contains("<|im_end|>");
                        }
                        "llama.rope.scaling.type" | "qwen2.rope.scaling.type" if value != "none" => {
                            return Err("scaled RoPE is unsupported")
                        }
                        _ => {}
                    }
                }
                9 => {
                    let kind = reader.u32()?;
                    let n = reader.size()?;
                    if n > MAX_VOCAB || n > reader.0.len() {
                        return Err("invalid GGUF metadata array");
                    }
                    match (name, kind) {
                        ("tokenizer.ggml.merges", 8) if m.merges.is_empty() => {
                            m.merges.try_reserve_exact(n).map_err(|_| "tokenizer allocation failed")?;
                            for _ in 0..n {
                                let pair = reader.string()?;
                                if pair.len() > 8193 {
                                    return Err("merge too large");
                                }
                                m.merges.push(pair);
                            }
                        }
                        ("tokenizer.ggml.tokens", 8) if m.tokens.is_empty() => {
                            m.tokens.reserve(n);
                            for _ in 0..n {
                                let token = reader.string()?;
                                if token.len() > 4096 {
                                    return Err("token too large");
                                }
                                m.tokens.push(token);
                            }
                        }
                        ("tokenizer.ggml.scores", 6) if m.scores.is_empty() => {
                            m.scores.reserve(n);
                            for _ in 0..n {
                                let score = f32::from_bits(reader.u32()?);
                                if !score.is_finite() {
                                    return Err("invalid tokenizer score");
                                }
                                m.scores.push(score);
                            }
                        }
                        ("tokenizer.ggml.token_type", 5) if m.types.is_empty() => {
                            m.types.reserve(n);
                            for _ in 0..n {
                                m.types.push(reader.u32()?);
                            }
                        }
                        _ => reader.skip(kind, n)?,
                    }
                }
                _ => reader.skip(ty, 1)?,
            }
        }
        m.arch = match (arch, tokenizer, pre) {
            (Some("llama"), Some("llama"), _) => Architecture::Llama,
            (Some("qwen2"), Some("gpt2"), Some("qwen2")) => Architecture::Qwen2,
            _ => return Err("expected Llama SentencePiece or Qwen2 byte BPE"),
        };
        m.bos = add_bos.unwrap_or(m.arch == Architecture::Llama);
        Ok(m)
    }
    fn get(&self, key: &str, default: usize) -> usize {
        self.integers.get(key).copied().unwrap_or(default)
    }
}

// Read GGML row-major tensors directly from the immutable model bytes.
// The caller retains the model file for the lifetime of these views.
#[derive(Clone, Copy)]
enum Matrix<'a> {
    F32(&'a [f32]),
    Q8(&'a [u8]),
}
impl Matrix<'_> {
    fn apply(&self, backend: &mut Backend<'_>, src: &[f32], dst: &mut [f32]) {
        match self {
            Self::F32(w) => backend.gemv(w, src, dst),
            Self::Q8(w) => backend.gemv_q8(w, src, dst),
        }
    }
    fn apply_batch(&self, backend: &mut Backend<'_>, src: &[f32], dst: &mut [f32], batch: usize) {
        match self {
            Self::F32(w) => backend.gemv_batch(w, src, dst, batch),
            Self::Q8(w) => backend.gemv_q8_batch(w, src, dst, batch),
        }
    }

    fn lookup(&self, index: usize, out: &mut [f32]) {
        match self {
            Self::F32(values) => {
                let w = out.len();
                out.copy_from_slice(&values[index * w..(index + 1) * w]);
            }
            Self::Q8(blocks) => {
                let width = out.len() / 32 * 34;
                let data = &blocks[index * width..(index + 1) * width];
                for (raw, chunk) in data.chunks_exact(34).zip(out.chunks_exact_mut(32)) {
                    let scale = backend::f16_to_f32(u16::from_le_bytes([raw[0], raw[1]]));
                    for (dst, &byte) in chunk.iter_mut().zip(&raw[2..]) {
                        *dst = scale * byte as i8 as f32;
                    }
                }
            }
        }
    }
}
struct Tensor {
    dims: [usize; 2],
    rank: u32,
    kind: u32,
    offset: usize,
    bytes: usize,
}
struct Tensors<'a> {
    map: BTreeMap<&'a str, Tensor>,
    data: &'a [u8],
}
impl<'a> Tensors<'a> {
    fn read(
        mut reader: Reader<'a>,
        file_len: usize,
        count: usize,
        alignment: usize,
    ) -> Result<Self> {
        if !alignment.is_power_of_two() || !(4..=4096).contains(&alignment) {
            return Err("invalid GGUF alignment");
        }
        let mut map = BTreeMap::new();
        let mut ranges = Vec::with_capacity(count);
        for _ in 0..count {
            let name = reader.string()?;
            let rank = reader.u32()?;
            if !(1..=2).contains(&rank) {
                return Err("unsupported tensor rank");
            }
            let mut dims = [1, 1];
            for v in &mut dims[..rank as usize] {
                *v = reader.size()?;
                if *v == 0 {
                    return Err("empty GGUF tensor");
                }
            }
            let kind = reader.u32()?;
            let offset = reader.size()?;
            let bytes = match kind {
                0 => dims[0].checked_mul(4),
                8 if dims[0] % 32 == 0 => (dims[0] / 32).checked_mul(34),
                _ => return Err("expected F32 or Q8_0 tensor"),
            }
            .and_then(|row| row.checked_mul(dims[1]))
            .ok_or("GGUF tensor overflow")?;
            if offset % alignment != 0 {
                return Err("misaligned GGUF tensor");
            }
            ranges.push((
                offset,
                offset.checked_add(bytes).ok_or("tensor out of range")?,
            ));
            if map
                .insert(
                    name,
                    Tensor {
                        dims,
                        rank,
                        kind,
                        offset,
                        bytes,
                    },
                )
                .is_some()
            {
                return Err("duplicate GGUF tensor");
            }
        }
        let skip = (file_len - reader.0.len()).wrapping_neg() & (alignment - 1);
        reader.take(skip)?;
        ranges.sort_unstable();
        let mut last = 0;
        for (start, end) in ranges {
            if start < last || end > reader.0.len() {
                return Err("overlapping or truncated GGUF tensor");
            }
            last = end;
        }
        Ok(Self {
            map,
            data: reader.0,
        })
    }
    fn take(&mut self, name: &str, cols: usize, rows: usize, rank: u32) -> Result<Matrix<'a>> {
        let t = self.map.remove(name).ok_or("missing Llama tensor")?;
        if t.dims != [cols, rows] || t.rank != rank {
            return Err("incorrect Llama tensor shape");
        }
        let data = &self.data[t.offset..t.offset + t.bytes];
        if t.kind == 8 {
            return Ok(Matrix::Q8(data));
        }
        if (data.as_ptr() as usize) % 4 != 0 || cfg!(target_endian = "big") {
            return Err("F32 tensors need 4-byte aligned little-endian storage");
        }
        // SAFETY: the tensor range, element count, 4-byte alignment and
        // lifetime are checked above. Every bit pattern is a valid f32.
        Ok(Matrix::F32(unsafe {
            core::slice::from_raw_parts(data.as_ptr().cast(), data.len() / 4)
        }))
    }
    fn norm(&mut self, name: &str, width: usize) -> Result<&'a [f32]> {
        match self.take(name, width, 1, 1)? {
            Matrix::F32(v) => Ok(v),
            _ => Err("expected F32 normalization weights"),
        }
    }
}

struct Layer<'a> {
    bias: Option<[&'a [f32]; 3]>,
    q: Matrix<'a>,
    k: Matrix<'a>,
    v: Matrix<'a>,
    out: Matrix<'a>,
    q_norm: &'a [f32],
    ff_norm: &'a [f32],
    gate: Matrix<'a>,
    up: Matrix<'a>,
    down: Matrix<'a>,
}
impl<'a> Layer<'a> {
    fn load(t: &mut Tensors<'a>, i: usize, c: &Config) -> Result<Self> {
        let (d, kv, ff) = (c.d, c.kv, c.ff);
        let name = |suffix: &str| format!("blk.{i}.{suffix}.weight");
        Ok(Self {
            bias: if c.arch == Architecture::Qwen2 {
                Some([
                    t.norm(&format!("blk.{i}.attn_q.bias"), d)?,
                    t.norm(&format!("blk.{i}.attn_k.bias"), kv)?,
                    t.norm(&format!("blk.{i}.attn_v.bias"), kv)?,
                ])
            } else {
                None
            },
            q: t.take(&name("attn_q"), d, d, 2)?,
            k: t.take(&name("attn_k"), d, kv, 2)?,
            v: t.take(&name("attn_v"), d, kv, 2)?,
            out: t.take(&name("attn_output"), d, d, 2)?,
            q_norm: t.norm(&name("attn_norm"), d)?,
            ff_norm: t.norm(&name("ffn_norm"), d)?,
            gate: t.take(&name("ffn_gate"), d, ff, 2)?,
            up: t.take(&name("ffn_up"), d, ff, 2)?,
            down: t.take(&name("ffn_down"), ff, d, 2)?,
        })
    }
}

// SentencePiece BPE merges the highest-scored adjacent pair, breaking
// ties by position. Keep offsets into the normalized prompt so a merge
// does not allocate or copy either token.
struct Piece {
    start: usize,
    end: usize,
    prev: usize,
    next: usize,
}
#[derive(PartialEq)]
struct Merge {
    score: f32,
    left: usize,
    right: usize,
    end: usize,
}
impl Eq for Merge {}
impl Ord for Merge {
    fn cmp(&self, other: &Self) -> Ordering {
        // Scores have already been checked for NaN.
        self.score
            .partial_cmp(&other.score)
            .unwrap()
            .then_with(|| other.left.cmp(&self.left))
            .then_with(|| self.right.cmp(&other.right))
            .then_with(|| self.end.cmp(&other.end))
    }
}
impl PartialOrd for Merge {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
struct Vocabulary<'a> {
    tokens: Vec<&'a str>,
    lookup: BTreeMap<&'a str, usize>,
    scores: Vec<f32>,
    bytes: [usize; 256],
    byte_ids: Vec<Option<u8>>,
    bos: Option<usize>,
    eos: usize,
    prefix: bool,
    unknown: usize,
}

impl<'a> Vocabulary<'a> {
    fn new(m: Metadata<'a>) -> Result<Self> {
        let len = m.tokens.len();
        let unknown = m.get("tokenizer.ggml.unknown_token_id", 0);
        let bos = m.get("tokenizer.ggml.bos_token_id", 1);
        let eos = m.get("tokenizer.ggml.eos_token_id", 2);
        if len != m.scores.len()
            || (!m.types.is_empty() && len != m.types.len())
            || unknown >= len
            || eos >= len
            || (m.bos && bos >= len)
        {
            return Err("invalid tokenizer metadata");
        }
        let mut lookup = BTreeMap::new();
        let mut bytes = [unknown; 256];
        let mut byte_ids = vec![None; len];
        for (i, &token) in m.tokens.iter().enumerate() {
            let ty = m.types.get(i).copied();
            if ty == Some(6) || (ty.is_none() && token.starts_with("<0x") && token.len() == 6) {
                let value = token
                    .strip_prefix("<0x")
                    .and_then(|v| v.strip_suffix('>'))
                    .filter(|s| s.len() == 2)
                    .and_then(|s| u8::from_str_radix(s, 16).ok())
                    .ok_or("invalid byte token")?;
                bytes[value as usize] = i;
                byte_ids[i] = Some(value);
            } else if !matches!(ty, Some(2 | 3 | 5)) && i != bos && i != eos && i != unknown {
                if lookup.insert(token, i).is_some() {
                    return Err("duplicate text token");
                }
            }
        }
        Ok(Self {
            tokens: m.tokens,
            scores: m.scores,
            lookup,
            bytes,
            byte_ids,
            bos: m.bos.then_some(bos),
            eos,
            prefix: m.prefix,
            unknown,
        })
    }
    fn encode(&self, prompt: &str) -> Result<Vec<usize>> {
        if prompt.len() > 1024 * 1024 {
            return Err("prompt exceeds tokenizer input limit");
        }
        let mut text = String::new();
        if self.prefix && !prompt.is_empty() {
            text.push('▁');
        }
        for c in prompt.chars() {
            text.push(if c == ' ' { '▁' } else { c });
        }
        let mut pieces: Vec<_> = text
            .char_indices()
            .enumerate()
            .map(|(i, (at, c))| Piece {
                start: at,
                end: at + c.len_utf8(),
                prev: i.wrapping_sub(1),
                next: i + 1,
            })
            .collect();
        let mut queue = BinaryHeap::new();
        let enqueue = |queue: &mut BinaryHeap<Merge>, pieces: &[Piece], left: usize| {
            let Some(a) = pieces.get(left) else { return };
            let Some(b) = pieces.get(a.next) else { return };
            if b.end - a.start > 4096 {
                return;
            }
            let key = &text[a.start..b.end];
            if let Some(&id) = self.lookup.get(key) {
                queue.push(Merge {
                    score: self.scores[id],
                    left,
                    right: a.next,
                    end: b.end,
                });
            }
        };
        for i in 0..pieces.len() {
            enqueue(&mut queue, &pieces, i);
        }
        while let Some(Merge {
            left, right, end, ..
        }) = queue.pop()
        {
            if pieces[left].next != right || pieces[right].end != end {
                continue;
            }
            let after = pieces[right].next;
            pieces[left].end = end;
            pieces[left].next = after;
            pieces[right].next = usize::MAX;
            if let Some(p) = pieces.get_mut(after) {
                p.prev = left;
            }
            enqueue(&mut queue, &pieces, pieces[left].prev);
            enqueue(&mut queue, &pieces, left);
        }
        let mut ids = Vec::new();
        if let Some(bos) = self.bos {
            ids.push(bos);
        }
        let mut i = 0;
        while let Some(p) = pieces.get(i) {
            let t = &text[p.start..p.end];
            if let Some(&id) = self.lookup.get(t) {
                ids.push(id);
            } else {
                ids.extend(t.bytes().map(|b| self.bytes[b as usize]));
            }
            i = p.next;
        }
        if ids.is_empty() {
            return Err("empty prompt with no BOS token");
        }
        Ok(ids)
    }
    fn decode(&self, ids: &[usize]) -> String {
        let mut out = Vec::new();
        for &id in ids {
            if let Some(byte) = self.byte_ids[id] {
                out.push(byte);
            } else if id == self.unknown {
                out.extend_from_slice("�".as_bytes());
            } else {
                for part in self.tokens[id].split_inclusive('▁') {
                    if let Some(word) = part.strip_suffix('▁') {
                        out.extend_from_slice(word.as_bytes());
                        out.push(b' ');
                    } else {
                        out.extend_from_slice(part.as_bytes());
                    }
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

enum Tokenizer<'a> {
    SentencePiece(Vocabulary<'a>),
    Qwen {
        bpe: qwen::QwenBpe<'a>,
        eos: usize,
        end_of_text: Option<usize>,
        chat: bool,
    },
}

impl<'a> Tokenizer<'a> {
    fn new(m: Metadata<'a>) -> Result<Self> {
        if m.arch == Architecture::Llama {
            return Vocabulary::new(m).map(Self::SentencePiece);
        }
        let eos = m.get("tokenizer.ggml.eos_token_id", usize::MAX);
        if eos >= m.tokens.len() || m.bos || m.merges.is_empty() {
            return Err("unsupported Qwen2 tokenizer configuration");
        }
        let end_of_text = m.tokens.iter().position(|&s| s == "<|endoftext|>");
        if m.chat && !["<|im_start|>", "<|im_end|>"].iter().all(|s|
            m.tokens.iter().zip(&m.types).any(|(t, ty)| t == s && *ty == 3)
        ) {
            return Err("missing Qwen2 chat delimiters");
        }
        Ok(Self::Qwen {
            bpe: qwen::QwenBpe::new(m.tokens, m.merges, m.types)?,
            eos,
            end_of_text,
            chat: m.chat,
        })
    }

    fn encode(&self, prompt: &str) -> Result<Vec<usize>> {
        match self {
            Self::SentencePiece(v) => v.encode(prompt),
            Self::Qwen { bpe, .. } => bpe.encode(prompt),
        }
    }

    fn decode(&self, ids: &[usize]) -> String {
        match self {
            Self::SentencePiece(v) => v.decode(ids),
            Self::Qwen { bpe, .. } => bpe.decode(ids),
        }
    }

    fn stop(&self, id: usize) -> bool {
        match self {
            Self::SentencePiece(v) => id == v.eos || Some(id) == v.bos,
            Self::Qwen { eos, end_of_text, .. } => id == *eos || Some(id) == *end_of_text,
        }
    }
}

/// A GGUF model borrows its complete weight mapping. Each generation starts
/// with an empty KV cache and returns only the newly decoded continuation.
pub struct Model<'a> {
    backend: Backend<'a>,
    vocab: Tokenizer<'a>,
    embeddings: Matrix<'a>,
    layers: Vec<Layer<'a>>,
    norm: &'a [f32],
    output: Matrix<'a>,
    #[cfg(target_arch = "x86_64")]
    greedy: Option<backend::Greedy<'a>>,
    config: Config,
}

struct Config {
    arch: Architecture,
    vocab_size: usize,
    d: usize,
    ff: usize,
    kv: usize,
    head: usize,
    context: usize,
    epsilon: f32,
    theta: Vec<f32>,
}

impl<'a> Model<'a> {
    pub fn from_gguf(data: &'a [u8]) -> Result<Self> {
        let mut r = Reader(data);
        if r.take(4)? != b"GGUF" || !matches!(r.u32()?, 2 | 3) {
            return Err("expected GGUF v2 or v3");
        }
        let count = r.size()?;
        let entries = r.size()?;
        if count > 4096 || entries > 8192 {
            return Err("too many GGUF entries");
        }
        let m = Metadata::read(&mut r, entries)?;
        let prefix = match m.arch {
            Architecture::Llama => "llama",
            Architecture::Qwen2 => "qwen2",
        };
        let param = |name: &str, default| m.get(&format!("{prefix}.{name}"), default);
        let d = param("embedding_length", 0);
        let ff = param("feed_forward_length", 0);
        let depth = param("block_count", 0);
        let heads = param("attention.head_count", 0);
        let kv_heads = param("attention.head_count_kv", heads);
        let context = param("context_length", 0);
        if !(1..=16_384).contains(&d)
            || !(1..=65_536).contains(&ff)
            || !(1..=256).contains(&depth)
            || !(1..=MAX_CTX).contains(&context)
            || heads == 0
            || kv_heads == 0
            || d % heads != 0
            || heads % kv_heads != 0
        {
            return Err("invalid transformer dimensions");
        }
        let head = d / heads;
        let kv = head * kv_heads;
        let rope = param("rope.dimension_count", head);
        let epsilon = m
            .floats
            .get(format!("{prefix}.attention.layer_norm_rms_epsilon").as_str())
            .copied()
            .unwrap_or(1e-5);
        let base = m
            .floats
            .get(format!("{prefix}.rope.freq_base").as_str())
            .copied()
            .unwrap_or(10000.);
        if rope == 0
            || rope % 2 != 0
            || rope > head
            || epsilon <= 0.
            || base < 1.
            || param("attention.key_length", head) != head
            || param("attention.value_length", head) != head
        {
            return Err("unsupported attention parameters");
        }
        let theta = (0..rope)
            .step_by(2)
            .map(|i| libm::powf(base, -(i as f32) / rope as f32))
            .collect();
        let size = m.tokens.len();
        let config = Config {
            arch: m.arch,
            vocab_size: size,
            d,
            ff,
            head,
            kv,
            context,
            epsilon,
            theta,
        };
        let mut t = Tensors::read(r, data.len(), count, m.get("general.alignment", 32))?;
        let vocab = Tokenizer::new(m)?;
        let embeddings = t.take("token_embd.weight", d, size, 2)?;
        let norm = t.norm("output_norm.weight", d)?;
        let output = if t.map.contains_key("output.weight") {
            t.take("output.weight", d, size, 2)?
        } else {
            embeddings
        };
        let mut layers = Vec::with_capacity(depth);
        for i in 0..depth {
            layers.push(Layer::load(&mut t, i, &config)?);
        }
        if !t.map.is_empty() {
            return Err("unsupported additional tensors");
        }
        Ok(Self {
            backend: Backend::with_weights(data),
            vocab,
            embeddings,
            norm,
            output,
            #[cfg(target_arch = "x86_64")]
            greedy: match output {
                Matrix::Q8(w) => backend::Greedy::prepare(w, d, size),
                Matrix::F32(_) => None,
            },
            layers,
            config,
        })
    }
    pub fn backend(&self) -> &'static str {
        self.backend.name()
    }

    /// Median CPU and GPU TSC ticks for the most recently timed projection.
    pub fn projection_ticks(&self) -> Option<(u64, u64)> {
        self.backend.projection_ticks()
    }

    /// Call before generation to benchmark large GPU projections even when
    /// slower than SIMD. Numerical checks and CPU fallback remain enabled.
    pub fn benchmark_gpu(&mut self) {
        self.backend.benchmark_gpu();
    }

    /// Keep subsequent projections on the CPU for a reference run.
    pub fn disable_gpu(&mut self) {
        self.backend.disable_gpu();
    }

    /// GPU results used and eligible projections requested across all
    /// generations. Excludes discarded calibration runs and small matrices.
    pub fn projection_counts(&self) -> (u64, u64) {
        self.backend.projection_counts()
    }

    /// Successful logical GPU calls as (batched, single-token). Each call
    /// can use multiple physical draws when a matrix spans texture tiles.
    /// Timed trials and numerical validation retries are excluded.
    pub fn gpu_calls(&self) -> (u64, u64) {
        self.backend.gpu_calls()
    }

    /// Require space for all requested predictions, even if the decoder
    /// might produce EOS early. Useful for fixed-length measurements.
    pub fn generate(&mut self, prompt: &str, limit: usize) -> Result<(String, usize)> {
        self.complete(prompt, limit, false)
    }

    /// Use the remaining context without truncating the user's prompt.
    pub fn generate_up_to(&mut self, prompt: &str, limit: usize) -> Result<(String, usize)> {
        self.complete(prompt, limit, true)
    }

    /// Single-turn chat for Qwen2 Instruct. Message text cannot produce
    /// ChatML control tokens. Plain completion models keep their own format.
    pub fn respond_up_to(&mut self, prompt: &str, limit: usize) -> Result<(String, usize)> {
        let Tokenizer::Qwen { bpe, chat: true, .. } = &self.vocab else {
            return self.generate_up_to(prompt, limit);
        };
        let mut tokens = bpe.encode("<|im_start|>system\nYou are a helpful assistant.<|im_end|>\n<|im_start|>user\n")?;
        tokens.extend(bpe.encode_plain(prompt)?);
        tokens.extend(bpe.encode("<|im_end|>\n<|im_start|>assistant\n")?);
        self.finish(&tokens, limit, true)
    }

    fn complete(&mut self, prompt: &str, limit: usize, clamp: bool) -> Result<(String, usize)> {
        if limit == 0 {
            return Ok((String::new(), 0));
        }
        let tokens = self.vocab.encode(prompt)?;
        self.finish(&tokens, limit, clamp)
    }

    fn finish(&mut self, tokens: &[usize], limit: usize, clamp: bool) -> Result<(String, usize)> {
        if tokens.is_empty() {
            return Err("empty prompt");
        }
        if limit == 0 {
            return Ok((String::new(), 0));
        }
        // The last prompt token already produces the first prediction.
        let available = self
            .config
            .context
            .checked_sub(tokens.len())
            .ok_or("prompt exceeds model context")?
            + 1;
        if !clamp && limit > available {
            return Err("prompt and completion exceed model context");
        }
        let generated = self.generate_tokens(tokens, limit.min(available))?;
        Ok((self.vocab.decode(&generated), generated.len()))
    }
    fn generate_tokens(&mut self, tokens: &[usize], limit: usize) -> Result<Vec<usize>> {
        self.decode(tokens, limit, backend::MAX_BATCH)
    }

    fn decode(&mut self, tokens: &[usize], limit: usize, width: usize) -> Result<Vec<usize>> {
        let positions = tokens.len() + limit - 1;
        let batch = width.min(tokens.len());
        let c = &self.config;
        let mut state = Scratch::new(c, self.layers.len(), c.vocab_size, positions, batch)?;
        let mut generated = Vec::new();
        let mut pos = 0;
        while pos < positions {
            // Prompt tokens are known up front. Share each projection across
            // them while retaining causal attention inside the batch. Generated
            // tokens still depend on the immediately preceding prediction.
            let input = if pos < tokens.len() {
                &tokens[pos..(pos + batch).min(tokens.len())]
            } else {
                core::slice::from_ref(&generated[pos - tokens.len()])
            };
            for (lane, &token) in input.iter().enumerate() {
                self.embeddings
                    .lookup(token, &mut state.x[lane * c.d..(lane + 1) * c.d]);
                state.rotation(pos + lane, lane, c);
            }
            let count = input.len();
            for (i, layer) in self.layers.iter().enumerate() {
                state.layer(&mut self.backend, c, layer, i, pos, count);
            }
            pos += count;
            if pos < tokens.len() {
                continue;
            }
            let last = &state.x[(count - 1) * c.d..count * c.d];
            let normal = &mut state.normal[..c.d];
            rms_norm(last, self.norm, normal, c.epsilon);
            #[cfg(target_arch = "x86_64")]
            if let Some(p) = &self.greedy {
                p.project(&mut self.backend, normal, &mut state.logits);
            } else {
                self.output
                    .apply(&mut self.backend, normal, &mut state.logits);
            }
            #[cfg(not(target_arch = "x86_64"))]
            self.output
                .apply(&mut self.backend, normal, &mut state.logits);
            let mut best = 0;
            for (i, &value) in state.logits.iter().enumerate() {
                if !value.is_finite() {
                    return Err("non-finite model logits");
                }
                if value > state.logits[best] {
                    best = i;
                }
            }
            if self.vocab.stop(best) {
                break;
            }
            generated.push(best);
        }
        Ok(generated)
    }
}

fn rms_norm(input: &[f32], weights: &[f32], dst: &mut [f32], epsilon: f32) {
    let sum: f32 = input.iter().map(|&v| v * v).sum();
    let scale = 1. / libm::sqrtf(sum / input.len() as f32 + epsilon);
    for ((out, &x), &w) in dst.iter_mut().zip(input).zip(weights) {
        *out = x * scale * w;
    }
}

fn rotate(x: &mut [f32], head: usize, phases: &[(f32, f32)]) {
    for group in x.chunks_exact_mut(head) {
        for (pair, &(sin, cos)) in group.chunks_exact_mut(2).zip(phases) {
            let (a, b) = (pair[0], pair[1]);
            pair[0] = a * cos - b * sin;
            pair[1] = a * sin + b * cos;
        }
    }
}

// Qwen stores the real and imaginary halves of each rotary head separately.
fn rotate_neox(x: &mut [f32], head: usize, phases: &[(f32, f32)]) {
    for group in x.chunks_exact_mut(head) {
        let (a, b) = group.split_at_mut(phases.len());
        for ((x, y), &(sin, cos)) in a.iter_mut().zip(b).zip(phases) {
            (*x, *y) = (*x * cos - *y * sin, *x * sin + *y * cos);
        }
    }
}

fn softmax(x: &mut [f32]) {
    let max = x.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut total = 0.;
    for s in x.iter_mut() {
        *s = libm::expf(*s - max);
        total += *s;
    }
    let inv = 1. / total;
    for s in x {
        *s *= inv;
    }
}

// Once per request. Reuse projections and attention scores across layers;
// the KV cache grows with actual prompt plus generation, not GGUF n_ctx.
struct Scratch {
    x: Vec<f32>,
    normal: Vec<f32>,
    q: Vec<f32>,
    proj: Vec<f32>,
    gate: Vec<f32>,
    up: Vec<f32>,
    logits: Vec<f32>,
    scores: Vec<f32>,
    keys: Vec<f32>,
    values: Vec<f32>,
    phases: Vec<(f32, f32)>,
}
impl Scratch {
    fn new(c: &Config, depth: usize, vocab: usize, n: usize, batch: usize) -> Result<Self> {
        let elements = n
            .checked_mul(depth)
            .and_then(|len| len.checked_mul(c.kv))
            .filter(|&len| len <= 64 * 1024 * 1024)
            .ok_or("KV cache exceeds 512 MiB")?;
        let cache = || {
            let mut data = Vec::new();
            data.try_reserve_exact(elements)
                .map_err(|_| "KV cache allocation failed")?;
            data.resize(elements, 0.);
            Ok::<_, &'static str>(data)
        };
        // Tensor dimensions and batch size were bounded by the decoder.
        // Fallibly allocate the larger, shared prefill workspace.
        let scratch = |width: usize| {
            let mut data = Vec::new();
            data.try_reserve_exact(width * batch)
                .map_err(|_| "prompt workspace allocation failed")?;
            data.resize(width * batch, 0.);
            Ok::<_, &'static str>(data)
        };
        Ok(Self {
            x: scratch(c.d)?,
            normal: scratch(c.d)?,
            q: scratch(c.d)?,
            proj: scratch(c.d)?,
            gate: scratch(c.ff)?,
            up: scratch(c.ff)?,
            logits: vec![0.; vocab],
            scores: vec![0.; n],
            keys: cache()?,
            values: cache()?,
            phases: vec![(0., 0.); c.theta.len() * batch],
        })
    }

    fn rotation(&mut self, pos: usize, lane: usize, c: &Config) {
        let offset = lane * c.theta.len();
        for (&freq, phase) in c.theta.iter().zip(&mut self.phases[offset..]) {
            *phase = libm::sincosf(freq * pos as f32);
        }
    }

    fn layer(
        &mut self,
        backend: &mut Backend<'_>,
        c: &Config,
        layer: &Layer<'_>,
        idx: usize,
        pos: usize,
        count: usize,
    ) {
        let d = count * c.d;
        let ff = count * c.ff;
        let start = idx * self.scores.len() * c.kv;
        let range = start + pos * c.kv..start + (pos + count) * c.kv;
        for (src, dst) in self.x[..d]
            .chunks_exact(c.d)
            .zip(self.normal[..d].chunks_exact_mut(c.d))
        {
            rms_norm(src, layer.q_norm, dst, c.epsilon);
        }
        let normal = &self.normal[..d];
        layer
            .q
            .apply_batch(backend, normal, &mut self.q[..d], count);
        layer
            .k
            .apply_batch(backend, normal, &mut self.keys[range.clone()], count);
        layer
            .v
            .apply_batch(backend, normal, &mut self.values[range], count);
        for lane in 0..count {
            self.attend(c, layer, start, pos + lane, lane);
        }
        let x = &mut self.x[..d];
        let normal = &mut self.normal[..d];
        let proj = &mut self.proj[..d];
        let gate = &mut self.gate[..ff];
        let up = &mut self.up[..ff];
        layer.out.apply_batch(backend, normal, proj, count);
        for (x, &delta) in x.iter_mut().zip(proj.iter()) {
            *x += delta;
        }
        for (src, dst) in x.chunks_exact(c.d).zip(normal.chunks_exact_mut(c.d)) {
            rms_norm(src, layer.ff_norm, dst, c.epsilon);
        }
        layer.gate.apply_batch(backend, normal, gate, count);
        layer.up.apply_batch(backend, normal, up, count);
        for (g, u) in gate.chunks_exact_mut(c.ff).zip(up.chunks_exact(c.ff)) {
            backend.swiglu(g, u);
        }
        layer.down.apply_batch(backend, gate, proj, count);
        for (x, &delta) in x.iter_mut().zip(proj.iter()) {
            *x += delta;
        }
    }

    fn attend(&mut self, c: &Config, layer: &Layer<'_>, start: usize, pos: usize, lane: usize) {
        // Future keys and values have already been projected. Hide them from
        // this query, even when they belong to the same group of prompt tokens.
        let end = start + (pos + 1) * c.kv;
        let keys = &mut self.keys[start..end];
        let values = &mut self.values[start..end];
        let key = &mut keys[pos * c.kv..];
        let q = &mut self.q[lane * c.d..(lane + 1) * c.d];
        let normal = &mut self.normal[lane * c.d..(lane + 1) * c.d];
        let phases = &self.phases[lane * c.theta.len()..(lane + 1) * c.theta.len()];
        if let Some([qb, kb, vb]) = layer.bias {
            for (dst, bias) in [
                (&mut *q, qb),
                (&mut *key, kb),
                (&mut values[pos * c.kv..], vb),
            ] {
                for (x, b) in dst.iter_mut().zip(bias) {
                    *x += b;
                }
            }
            rotate_neox(q, c.head, phases);
            rotate_neox(key, c.head, phases);
        } else {
            rotate(q, c.head, phases);
            rotate(key, c.head, phases);
        }
        // GQA shares each KV head across consecutive query heads.
        let sharing = c.d / c.kv;
        let scale = 1. / libm::sqrtf(c.head as f32);
        let scores = &mut self.scores[..=pos];
        for (h, (query, answer)) in q
            .chunks_exact(c.head)
            .zip(normal.chunks_exact_mut(c.head))
            .enumerate()
        {
            let at = h / sharing * c.head;
            for (s, k) in scores.iter_mut().zip(keys.chunks_exact(c.kv)) {
                let dot: f32 = query
                    .iter()
                    .zip(&k[at..at + c.head])
                    .map(|(&a, &b)| a * b)
                    .sum();
                *s = dot * scale;
            }
            softmax(scores);
            answer.fill(0.);
            for (&p, v) in scores.iter().zip(values.chunks_exact(c.kv)) {
                for (a, &b) in answer.iter_mut().zip(&v[at..at + c.head]) {
                    *a += p * b;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn bpe_merges_by_score_then_leftmost_and_preserves_bytes() {
        let tokens = vec![
            "<unk>", "<s>", "</s>", "a", "b", "▁", "ab", "aa", "<0xC3>", "<0xA9>",
        ];
        let mut scores = vec![0.; tokens.len()];
        scores[6] = 1.;
        let vocab = Vocabulary::new(Metadata {
            arch: Architecture::Llama,
            merges: Vec::new(),
            chat: false,
            tokens,
            scores,
            types: Vec::new(),
            integers: BTreeMap::new(),
            floats: BTreeMap::new(),
            bos: true,
            prefix: true,
        })
        .unwrap();
        assert_eq!(vocab.encode("aab aaa").unwrap(), [1, 5, 3, 6, 5, 7, 3]);
        assert_eq!(vocab.encode("é").unwrap(), [1, 5, 8, 9]);
        assert_eq!(vocab.decode(&[6, 5, 8, 9]), "ab é");
        assert_eq!(vocab.encode("").unwrap(), [1]);
    }

    #[test]
    fn tensor_validation_precedes_typed_views() {
        // Two 1x32 tensors with explicit offsets. No model file needed.
        fn file(second: u64, cols: u64) -> Vec<u8> {
            let mut out = Vec::new();
            for (name, offset) in [(b'a', 0u64), (b'b', second)] {
                out.extend(1u64.to_le_bytes());
                out.push(name);
                out.extend(2u32.to_le_bytes());
                out.extend(cols.to_le_bytes());
                out.extend(1u64.to_le_bytes());
                out.extend(8u32.to_le_bytes());
                out.extend(offset.to_le_bytes());
            }
            out.resize(96 + 64 + 34, 0);
            out
        }
        let raw = file(64, 32);
        let parse = |data| Tensors::read(Reader(data), raw.len(), 2, 32);
        let mut t = parse(&raw).unwrap();
        assert!(matches!(t.take("a", 32, 1, 2), Ok(Matrix::Q8(_))));
        assert!(t.take("b", 16, 1, 2).is_err());
        for (off, cols) in [
            (0, 32),
            (32, 32),
            (35, 32),
            (96, 32),
            (64, 33),
            (64, 0),
            (64, u64::MAX - 31),
        ] {
            let bad = file(off, cols);
            assert!(Tensors::read(Reader(&bad), bad.len(), 2, 32).is_err());
        }
        for n in 0..raw.len() {
            assert!(Tensors::read(Reader(&raw[..n]), n, 2, 32).is_err());
        }
    }

    #[test]
    fn q8_lookup_uses_the_row_offset_and_signed_bytes() {
        let mut data = [0u8; 68];
        data[34..36].copy_from_slice(&0x3800u16.to_le_bytes()); // scale 0.5
        data[36] = 0x80;
        data[67] = 0x7f;
        let mut out = [0.; 32];
        Matrix::Q8(&data).lookup(1, &mut out);
        assert_eq!(out[0], -64.);
        assert_eq!(out[31], 63.5);
    }

    #[test]
    fn prompt_batch_keeps_causal_attention_and_kv_order() {
        // Two query heads share one KV head. Use a second batch so the
        // comparison covers a nonzero cache offset and a partial final batch.
        let c = Config {
            arch: Architecture::Qwen2,
            vocab_size: 1,
            d: 4,
            kv: 2,
            head: 2,
            ff: 4,
            context: 11,
            epsilon: 0.00001,
            theta: vec![1.],
        };
        let weights = Matrix::F32(&[
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]);
        let layer = Layer {
            bias: Some([&[0.1; 4], &[0.2; 2], &[-0.3; 2]]),
            q: weights,
            k: Matrix::F32(&[1., 0., 0., 0., 0., 1., 0., 0.]),
            v: Matrix::F32(&[0., 0., 1., 0., 0., 0., 0., 1.]),
            out: weights,
            q_norm: &[1.; 4],
            ff_norm: &[1.; 4],
            gate: weights,
            up: weights,
            down: weights,
        };
        let run = |width| {
            let mut state = Scratch::new(&c, 2, 1, c.context, width).unwrap();
            let mut backend = Backend::new();
            let mut result = Vec::new();
            for pos in (0..c.context).step_by(width) {
                let count = width.min(c.context - pos);
                for lane in 0..count {
                    let t = (pos + lane) as f32;
                    state.x[lane * c.d..(lane + 1) * c.d].copy_from_slice(&[t, 1., -t, t + 2.]);
                    state.rotation(pos + lane, lane, &c);
                }
                for depth in 0..2 {
                    state.layer(&mut backend, &c, &layer, depth, pos, count);
                }
                result.extend_from_slice(&state.x[..count * c.d]);
            }
            (result, state.keys, state.values)
        };
        let reference = run(1);
        for width in 2..=backend::MAX_BATCH {
            assert_eq!(run(width), reference);
        }
    }

    #[test]
    fn rotary_pairs_keep_head_boundaries_and_softmax_is_stable() {
        let mut x = [1., 2., 3., 4., 5., 6., 7., 8.];
        rotate(&mut x, 4, &[(1., 0.)]);
        assert_eq!(x, [-2., 1., 3., 4., -6., 5., 7., 8.]);
        let mut scores = [10000., 10000., 0.];
        softmax(&mut scores);
        assert_eq!(scores, [0.5, 0.5, 0.0]);
        let mut x = [1., 2., 3., 4., 5., 6., 7., 8.];
        rotate_neox(&mut x, 4, &[(1., 0.), (0., 1.)]);
        assert_eq!(x, [-3., 2., 1., 4., -7., 6., 5., 8.]);
    }

    #[test]
    #[ignore = "requires ANYOS_QWEN pointing to Qwen2.5-0.5B-Instruct-Q8_0 GGUF"]
    fn qwen2_reference() {
        let bytes = std::fs::read(std::env::var("ANYOS_QWEN").unwrap()).unwrap();
        let mut m = Model::from_gguf(&bytes).unwrap();
        let prompt = m.vocab.encode("The capital of France is").unwrap();
        assert_eq!(prompt, [785, 6722, 315, 9625, 374]);
        // llama.cpp 8681, CPU, greedy, no chat template.
        assert_eq!(m.generate_tokens(&prompt, 24).unwrap(), [
            12095, 13, 1084, 374, 279, 7772, 3283, 304, 4505, 323, 279, 2086,
            7772, 304, 279, 1879, 13, 1084, 374, 7407, 304, 279, 4126, 315,
        ]);
        let (reply, count) = m.respond_up_to("What is the capital of France? Answer with one word.", 16).unwrap();
        assert_eq!((reply.as_str(), count), ("Paris", 1));
    }

    #[test]
    #[ignore = "requires ANYOS_QWEN_CODER pointing to Qwen2.5-Coder-1.5B-Instruct-Q8_0 GGUF"]
    fn qwen2_prefill_timings() {
        let bytes = std::fs::read(std::env::var("ANYOS_QWEN_CODER").unwrap()).unwrap();
        let mut model = Model::from_gguf(&bytes).unwrap();
        model.disable_gpu();
        // Same 27 prompt tokens as qwen2_coder_reference, before timing.
        let prompt = model.vocab.encode(
            "<|im_start|>system\nYou are a helpful assistant.<|im_end|>\n<|im_start|>user\nwrite a rust function to add two integers<|im_end|>\n<|im_start|>assistant\n"
        ).unwrap();
        assert_eq!(prompt.len(), 27);
        let expected = [
            95456, 0, 21193, 374, 264, 4285, 33789, 729, 429, 4990, 1378, 25780, 438, 1946, 323,
            4675, 862, 2629, 1447, 73594, 35788, 198, 8822, 912,
        ];
        for width in [1, 8, 8, 1, 1, 8] {
            let start = std::time::Instant::now();
            let tokens = model.decode(&prompt, 24, width).unwrap();
            let elapsed = start.elapsed();
            assert_eq!(tokens, expected);
            std::println!("Coder 1.5B 27+24, CPU prompt width {width}: {elapsed:?}");
        }
    }

    #[test]
    #[ignore = "requires ANYOS_QWEN_CODER pointing to Qwen2.5-Coder-1.5B-Instruct-Q8_0 GGUF"]
    fn qwen2_coder_reference() {
        let bytes = std::fs::read(std::env::var("ANYOS_QWEN_CODER").unwrap()).unwrap();
        let mut model = Model::from_gguf(&bytes).unwrap();
        model.disable_gpu();
        // Independent Linux llama.cpp 8681, greedy with the exact ChatML prefix.
        let prompt = "write a rust function to add two integers";
        let start = std::time::Instant::now();
        let (reply, count) = model.respond_up_to(prompt, 24).unwrap();
        std::println!(
            "Coder 1.5B 27 input + 24 generated, CPU: {:?}",
            start.elapsed()
        );
        assert_eq!(count, 24);
        assert_eq!(reply, "Certainly! Below is a simple Rust function that takes two integers as input and returns their sum:\n\n```rust\nfn add");
    }

    #[test]
    #[ignore = "requires the two external GGUFs in ANYOS_TINYLLAMAS"]
    fn greedy_tokens_match_llama_cpp() {
        // Independent libllama 8681, CPU, one thread, greedy decoding.
        let dir = std::env::var("ANYOS_TINYLLAMAS").unwrap();
        let prompt = "Once upon a time";

        for (name, encoded, expected, answer) in [
            (
                "stories260K.gguf",
                [1, 403, 407, 261, 378],
                [
                    432, 383, 286, 261, 376, 298, 315, 421, 395, 317, 426, 338,
                    401, 396, 267, 337, 410, 408, 419, 292, 411, 322, 265, 282,
                ],
                ", there was a little girl named Lily. She loved to play outside in the p",
            ),
            (
                "stories15M-q8_0.gguf",
                [1, 9038, 2501, 263, 931],
                [
                    29892, 727, 471, 263, 2217, 7826, 4257, 365, 2354, 29889, 2296, 18012,
                    304, 1708, 5377, 297, 278, 6575, 845, 457, 29889, 3118, 2462, 29892,
                ],
                ", there was a little girl named Lily. She loved to play outside in the sunshine. One day,",
            ),
        ] {
            let raw = std::fs::read(std::path::Path::new(&dir).join(name)).unwrap();
            let mut model = Model::from_gguf(&raw).unwrap();
            assert_eq!(model.vocab.encode(prompt).unwrap(), encoded);
            for cpu in Backend::test_cpus() {
                model.backend = cpu;
                assert_eq!(
                    model.generate_tokens(&encoded, 24).unwrap(),
                    expected,
                    "{} on {name}",
                    model.backend()
                );
                assert_eq!(model.generate(prompt, 24).unwrap(), (String::from(answer), 24));
            }
            assert_eq!(model.generate(prompt, 0).unwrap().1, 0);
            assert!(model.generate(prompt, usize::MAX).is_err());
            // Exactly one position remains after prompt evaluation.
            model.config.context = encoded.len();
            assert!(model.generate(prompt, 2).is_err());
            assert_eq!(
                model.generate_up_to(prompt, usize::MAX).unwrap(),
                (String::from(","), 1)
            );
            assert!(model.generate_up_to("Once upon a time in the sun", 1).is_err());
            for n in [0, 4, 8, 24, 128, raw.len() / 2, raw.len() - 1] {
                assert!(Model::from_gguf(&raw[..n]).is_err());
            }
        }
    }

    #[test]
    #[ignore = "CPU generation timing requires the two external GGUFs in ANYOS_TINYLLAMAS"]
    fn greedy_cpu_timings() {
        use std::{hint::black_box, time::Instant};
        let dir = std::env::var("ANYOS_TINYLLAMAS").unwrap();
        for name in ["stories260K.gguf", "stories15M-q8_0.gguf"] {
            let raw = std::fs::read(std::path::Path::new(&dir).join(name)).unwrap();
            let mut model = Model::from_gguf(&raw).unwrap();
            let mut previous = None;
            for cpu in Backend::test_cpus() {
                model.backend = cpu;
                let mut times = [0.; 31];
                for iter in -5..31 {
                    let start = Instant::now();
                    let (result, count) =
                        model.generate(black_box("Once upon a time"), 24).unwrap();
                    let ms = start.elapsed().as_secs_f64() * 1000.;
                    assert_eq!(count, 24);
                    if let Some(ref expected) = previous {
                        assert_eq!(&result, expected);
                    } else {
                        previous = Some(result);
                    }
                    if iter >= 0 {
                        times[iter as usize] = ms;
                    }
                }
                times.sort_by(f64::total_cmp);
                std::println!(
                    "{name} {} median {:.4} ms, {:.1} tokens/s (31 samples, p10/p90 {:.4}/{:.4} ms)",
                    model.backend(), times[15], 24000. / times[15], times[3], times[27]
                );
            }
        }
    }
}
