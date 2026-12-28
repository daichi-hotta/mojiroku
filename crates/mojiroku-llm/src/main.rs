//! Local llama.cpp summary sidecar.
//!
//! Keep Whisper and llama.cpp in separate binaries to prevent ggml symbol collisions.
//!
//! ## Command line protocol
//!
//! Pass the GGUF model path and a temporary file with instructions and transcript from
//! mojiroku-core's `build_prompt`. The optional third argument limits output to a token
//! count (default 2,048). A file avoids argument length limits on long transcripts.
//! `--max-context N` sets how many tokens prompt and output may take together (default 32,768). Of a
//! longer prompt the middle is left out, and stderr says which bytes (`omitted bytes START..END`).
//!
//! `MOJIROKU_LLM_GPU_LAYERS` selects Metal layers for summaries and both translation modes.
//! The default offloads all layers. App E2E sets it to zero for CPU only because Metal was
//! 2.6 times slower on virtual macOS CI runners (eval/app/README.md). Leave unset on user devices.
//!
//! ## Translation (ADR-0037)
//!
//! `--translate-live MODEL ja|en [--no-think]` is for the captions of a running recording (ADR-0080).
//! It loads the model and reads turns from stdin until stdin closes, each a JSON array of captions on
//! one line. The captions of a turn are translated side by side.
//!
//! `--translate-lines MODEL LINES.json ja|en [--no-think]` takes a JSON array of up to 20,000
//! objects and 32 MiB for saved transcripts (Issue #363): `text`, the line to translate, and
//! `before`, an array with the lines that were said just before it. Load the model once and reset
//! context per line. Line failures leave exit status zero.
//!
//! Both flush one JSON result per input with index and text or a fixed error without source content,
//! `--translate-lines` in order and `--translate-live` as each is done, with `{"done":true}` after the
//! last one of a turn. Without lines before it, a line gets the same prompt in both. Exit if the parent
//! app disappears.
//!
//! Tauri bundles this executable as an external binary.

use std::num::NonZeroU32;

mod japanese;
mod translate;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
// Keep the deprecated Special handling for tokenizer compatibility.
#[allow(deprecated)]
use llama_cpp_2::model::{AddBos, LlamaChatMessage, LlamaChatTemplate, LlamaModel, Special};
use llama_cpp_2::sampling::LlamaSampler;

/// The most tokens that a prompt and its answer may take together, unless `--max-context` allows more.
const MAX_CONTEXT: u32 = 32_768;

/// The context for a prompt of `prompt` tokens and an answer of up to `max_new`.
///
/// Its memory is reserved at once (32 MiB for every 1,024 tokens with Qwen3.5), so a short meeting
/// takes only what it needs.
fn context_size(prompt: usize, max_new: usize, limit: u32) -> u32 {
    const STEP: usize = 2048;
    let needed = (prompt + max_new + ROOM).next_multiple_of(STEP);
    u32::try_from(needed).unwrap_or(u32::MAX).min(limit)
}

/// Spare tokens between the end of the longest answer and the end of the context.
const ROOM: usize = 16;

/// Context settings for summaries and translation.
///
/// llama.cpp starts four CPU threads by default. They spin while they wait for each other, so on a
/// Mac with fewer cores they block one another and a short summary takes minutes.
fn context_params(n_ctx: u32) -> LlamaContextParams {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(4))
        .unwrap_or(1) as i32;
    LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(n_ctx))
        .with_n_threads(threads)
        .with_n_threads_batch(threads)
}

/// Match system prompt language to app content.
fn system_prompt(lang: &str) -> &'static str {
    if lang == "en" {
        "You are a precise and concise meeting-minutes assistant."
    } else {
        "あなたは正確で簡潔な日本語の議事録アシスタントです。"
    }
}

/// Build Qwen2.5 ChatML manually for fallback.
fn chatml_fallback(lang: &str, body: &str, no_think: bool) -> String {
    let think = if no_think {
        "<think>\n\n</think>\n\n"
    } else {
        ""
    };
    format!(
        "<|im_start|>system\n{}<|im_end|>\n<|im_start|>user\n{}<|im_end|>\n<|im_start|>assistant\n{}",
        system_prompt(lang),
        body,
        think
    )
}

/// Use the model's own chat template to build prompts.
///
/// Hard-coded Qwen2.5 markers fail on other model families.
///
/// llama_chat_apply_template uses the GGUF template. parse_special recognizes its control tokens
/// when switching models.
fn render_prompt(
    model: &LlamaModel,
    tmpl: Option<&LlamaChatTemplate>,
    lang: &str,
    body: &str,
    no_think: bool,
) -> String {
    let Some(t) = tmpl else {
        return chatml_fallback(lang, body, no_think);
    };
    let sys = system_prompt(lang);

    // Some models such as Gemma reject the system role.
    let attempts: [Vec<(&str, String)>; 2] = [
        vec![("system", sys.to_string()), ("user", body.to_string())],
        vec![("user", format!("{sys}\n\n{body}"))],
    ];
    for msgs in attempts {
        let built: Result<Vec<_>, _> = msgs
            .into_iter()
            .map(|(role, content)| LlamaChatMessage::new(role.to_string(), content))
            .collect();
        let Ok(built) = built else { continue };
        if let Ok(mut s) = model.apply_chat_template(t, &built, true) {
            if no_think {
                // Disable Qwen3 reasoning after rendering the generation prompt.
                s.push_str("<think>\n\n</think>\n\n");
            }
            return s;
        }
    }
    eprintln!("[mojiroku-llm] chat template の適用に失敗 -> ChatML へフォールバック");
    chatml_fallback(lang, body, no_think)
}

/// Tokenize the completed prompt.
///
/// Try without BOS first. Templates may already provide it. If absent, respect model settings.
/// Gemma expects the tokenizer to add BOS while Qwen needs none.
///
/// With AddBos::Never, Gemma returned only three dashes despite a correct template.
fn tokenize_prompt(model: &LlamaModel, prompt: &str) -> Vec<llama_cpp_2::token::LlamaToken> {
    let plain = model
        .str_to_token(prompt, AddBos::Never)
        .expect("tokenize prompt");
    if plain.first() == Some(&model.token_bos()) {
        return plain;
    }
    // AddBos::Always honors add_bos_token and adds nothing for Qwen.
    model.str_to_token(prompt, AddBos::Always).unwrap_or(plain)
}

/// Decode truncated body tokens for the template.
fn detokenize(model: &LlamaModel, tokens: &[llama_cpp_2::token::LlamaToken]) -> String {
    String::from_utf8_lossy(&token_bytes(model, tokens)).into_owned()
}

fn token_bytes(model: &LlamaModel, tokens: &[llama_cpp_2::token::LlamaToken]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for &t in tokens {
        #[allow(deprecated)]
        if let Ok(b) = model.token_to_bytes(t, Special::Tokenize) {
            bytes.extend_from_slice(&b);
        }
    }
    bytes
}

/// How many tokens of a body of `n` tokens to keep from its start and from its end, or `None`
/// when it fits in `budget`: the first 60% and the last 40% of what is left after the
/// omission marker (`marker_len` tokens).
fn head_tail(n: usize, budget: usize, marker_len: usize) -> Option<(usize, usize)> {
    if n <= budget {
        return None;
    }
    let keep = budget.saturating_sub(marker_len);
    let head_len = keep * 6 / 10;
    Some((head_len, keep - head_len))
}

/// A prompt that fits, with the byte offsets in the body of what was left out for that (Issue #395).
struct Prompt {
    tokens: Vec<llama_cpp_2::token::LlamaToken>,
    omitted: Option<(usize, usize)>,
}

/// Put `body` into the chat template of the model. When that leaves no room for `max_new` tokens
/// below `limit`, cut the middle of the body: the end holds conclusions, recaps and questions.
fn build_prompt(
    model: &LlamaModel,
    body: &str,
    lang: &str,
    no_think: bool,
    max_new: usize,
    limit: u32,
) -> Prompt {
    let tmpl = model.chat_template(None).ok();
    if tmpl.is_none() {
        eprintln!("[mojiroku-llm] chat template を持たないモデル -> ChatML で組む");
    }
    let max_prompt = (limit as usize).saturating_sub(max_new + ROOM);
    // Measure overhead with an empty body because template lengths vary.
    let overhead = tokenize_prompt(
        model,
        &render_prompt(model, tmpl.as_ref(), lang, "", no_think),
    )
    .len();
    let body_toks = model
        .str_to_token(body, AddBos::Never)
        .expect("tokenize body");
    let mut body_budget = max_prompt.saturating_sub(overhead);
    let ellipsis_text = if lang == "en" {
        "\n…(omitted)…\n"
    } else {
        "\n…（中略）…\n"
    };
    let ellipsis_len = model
        .str_to_token(ellipsis_text, AddBos::Never)
        .map(|t| t.len())
        .unwrap_or(8);

    // Trim body tokens, decode and apply the template again.
    let mut attempt = 0;
    loop {
        let (kept, omitted) = if let Some((head_len, tail_len)) =
            head_tail(body_toks.len(), body_budget, ellipsis_len)
        {
            let head = &body_toks[..head_len];
            let tail = &body_toks[body_toks.len() - tail_len..];
            let tail_start = body.len().saturating_sub(token_bytes(model, tail).len());
            let head_end = token_bytes(model, head).len().min(tail_start);
            let kept = format!(
                "{}{}{}",
                detokenize(model, head),
                ellipsis_text,
                detokenize(model, tail)
            );
            (kept, Some((head_end, tail_start)))
        } else {
            (body.to_string(), None)
        };
        let prompt = render_prompt(model, tmpl.as_ref(), lang, &kept, no_think);
        let tokens = tokenize_prompt(model, &prompt);
        attempt += 1;
        if tokens.len() <= max_prompt || attempt >= 3 {
            return Prompt { tokens, omitted };
        }
        eprintln!(
            "[mojiroku-llm] prompt {} tokens > {} -> 予算を詰めて組み直す（{attempt} 回目）",
            tokens.len(),
            max_prompt
        );
        // Force progress by reducing the budget below the current length.
        body_budget = body_budget.min(body_toks.len()) * 9 / 10;
    }
}

/// Create a context of `n_ctx` tokens and let the model read `tokens` there. The batch that comes back
/// holds the last ones, whose logits the first word of the answer is drawn from.
fn read_prompt<'a>(
    backend: &LlamaBackend,
    model: &'a LlamaModel,
    tokens: &[llama_cpp_2::token::LlamaToken],
    n_ctx: u32,
) -> Result<(LlamaContext<'a>, LlamaBatch<'static>), String> {
    // Maximum tokens per decode call.
    const N_BATCH: usize = 2048;
    let mut ctx = model
        .new_context(backend, context_params(n_ctx))
        .map_err(|e| e.to_string())?;
    let mut batch = LlamaBatch::new(N_BATCH, 1);
    for (i, chunk) in tokens.chunks(N_BATCH).enumerate() {
        batch.clear();
        for (j, &token) in chunk.iter().enumerate() {
            let at = i * N_BATCH + j;
            let is_last = at + 1 == tokens.len(); // Request logits only for the final token
            batch
                .add(token, at as i32, &[0], is_last)
                .map_err(|e| e.to_string())?;
        }
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;
    }
    Ok((ctx, batch))
}

/// The numbers of GPU layers to try, in this order. All layers by default. The graphics card of a PC
/// can have less memory than the model needs, so there fewer follow, down to the CPU alone.
fn gpu_layers(asked: Option<&str>, may_be_too_small: bool) -> Vec<u32> {
    match asked.and_then(|v| v.trim().parse().ok()) {
        Some(layers) => vec![layers],
        None if may_be_too_small => vec![1000, 24, 12, 0],
        None => vec![1000],
    }
}

/// Load the model with as many layers on the GPU as fit there together with a context of `params`,
/// which can depend on the model.
fn load_model(
    backend: &LlamaBackend,
    path: &str,
    params: impl Fn(&LlamaModel) -> LlamaContextParams,
) -> Result<LlamaModel, String> {
    let asked = std::env::var("MOJIROKU_LLM_GPU_LAYERS").ok();
    let steps = gpu_layers(asked.as_deref(), cfg!(feature = "vulkan"));
    let mut error = String::new();
    for (index, &layers) in steps.iter().enumerate() {
        let options = LlamaModelParams::default().with_n_gpu_layers(layers);
        match LlamaModel::load_from_file(backend, path, &options) {
            // Nothing smaller is left to try, so the caller sees the error of its own context.
            Ok(model) if index + 1 == steps.len() => return Ok(model),
            Ok(model) => match model.new_context(backend, params(&model)).map(drop) {
                Ok(()) => return Ok(model),
                Err(e) => error = e.to_string(),
            },
            Err(e) => error = e.to_string(),
        }
        eprintln!("[mojiroku-llm] {layers} GPU layers: {error}");
    }
    Err(error)
}

fn main() {
    // Extract --lang and leave positional arguments intact.
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--translate-live") {
        if let Err(error) = translate::live::run(&args[1..]) {
            eprintln!("translation failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--translate-lines") {
        if let Err(error) = translate::run_lines(&args[1..]) {
            eprintln!("translation failed: {error}");
            std::process::exit(1);
        }
        return;
    }
    let mut lang = String::from("ja");
    if let Some(i) = args.iter().position(|a| a == "--lang") {
        args.remove(i);
        if i < args.len() {
            lang = args.remove(i);
        }
    }
    let mut max_context = MAX_CONTEXT;
    if let Some(i) = args.iter().position(|a| a == "--max-context") {
        args.remove(i);
        if i < args.len() {
            max_context = args
                .remove(i)
                .parse()
                .expect("--max-context takes a number");
        }
    }
    // Use --no-think to suppress Qwen reasoning.
    let no_think = args.iter().position(|a| a == "--no-think").map(|i| {
        args.remove(i);
        true
    }) == Some(true);
    let model_path = args.first().cloned().expect(
        "usage: mojiroku-llm <model.gguf> <prompt_file> [max_tokens] [--lang ja|en] [--no-think] [--max-context N]",
    );
    let prompt_file = args.get(1).cloned().expect("prompt file path");
    let max_new: i32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2048);

    let user = std::fs::read_to_string(&prompt_file).expect("read prompt file");

    let backend = LlamaBackend::init().expect("llama backend init");
    // More than the model was trained for would give nonsense.
    let limit = |model: &LlamaModel| max_context.min(model.n_ctx_train());
    let build = |model: &LlamaModel, limit: u32| {
        let prompt = build_prompt(model, user.trim(), &lang, no_think, max_new as usize, limit);
        let size = context_size(prompt.tokens.len(), max_new as usize, limit);
        (prompt, size)
    };
    let model = load_model(&backend, &model_path, |model| {
        context_params(build(model, limit(model)).1)
    })
    .expect("load model");

    // Check template application when switching models.
    if std::env::var("MOJIROKU_LLM_DEBUG").is_ok() {
        let tmpl = model.chat_template(None).ok();
        let dump = render_prompt(&model, tmpl.as_ref(), &lang, "《本文》", no_think);
        eprintln!(
            "[mojiroku-llm] --- 組み上がったプロンプト（本文は伏字） ---\n{dump}\n--- ここまで ---"
        );
    }

    let mut limit = limit(&model);
    let (mut ctx, mut batch, prompt_len) = loop {
        let (Prompt { tokens, omitted }, n_ctx) = build(&model, limit);
        eprintln!(
            "[mojiroku-llm] prompt tokens = {}, context = {n_ctx}",
            tokens.len()
        );
        match read_prompt(&backend, &model, &tokens, n_ctx) {
            Ok((ctx, batch)) => {
                if let Some((start, end)) = omitted {
                    // The core turns this into a note on the summary (`summarize::omitted_time_range`).
                    eprintln!("[mojiroku-llm] omitted bytes {start}..{end}");
                }
                break (ctx, batch, tokens.len());
            }
            // Other apps can leave too little memory. Minutes with a gap are better than none.
            Err(e) if n_ctx > MAX_CONTEXT => {
                eprintln!("[mojiroku-llm] context of {n_ctx} tokens: {e}, trying {MAX_CONTEXT}");
                limit = MAX_CONTEXT;
            }
            Err(e) => panic!("read the prompt: {e}"),
        }
    };

    let mut n_cur = prompt_len as i32;
    let n_max = n_cur + max_new;
    // Low temperature and no repeat penalty (Issue #190). Minutes must repeat dates, times, names,
    // `#` and `- `; a repeat penalty of 1.1 over the last 256 tokens at temperature 0.7 made the
    // models write other dates and leave whole sections out (numbers: eval/summary/README.md).
    // Loops are what the penalty was for. DRY stops them instead: it only acts on a token that
    // would extend an exact repeat of 64 tokens or more. A right list of alike items had one of 31.
    // The fixed seed keeps the output of one prompt the same.
    const SEED: u32 = 1234;
    let mut samplers = Vec::new();
    if lang != "en" {
        let t_bias = std::time::Instant::now();
        let biases = japanese::non_japanese_token_biases(&model);
        eprintln!(
            "[mojiroku-llm] blocked {} non-Japanese ideograph tokens ({} ms)",
            biases.len(),
            t_bias.elapsed().as_millis()
        );
        samplers.push(LlamaSampler::logit_bias(model.n_vocab(), &biases));
    }
    samplers.extend([
        LlamaSampler::dry(&model, 0.8, 1.75, 64, 1024, ["\n\n\n"]),
        LlamaSampler::top_k(20),
        LlamaSampler::top_p(0.8, 1),
        LlamaSampler::min_p(0.05, 1),
        LlamaSampler::temp(0.3),
        LlamaSampler::dist(SEED),
    ]);
    let mut sampler = LlamaSampler::chain_simple(samplers);
    // Handle UTF-8 characters split across tokens.
    let mut out_bytes: Vec<u8> = Vec::new();

    while n_cur <= n_max {
        // sample() also accepts the token. A second accept would double it in DRY's history.
        let token = sampler.sample(&ctx, batch.n_tokens() - 1);
        if model.is_eog_token(token) {
            break;
        }
        // Keep deprecated token_to_bytes until token_to_piece_bytes is verified on real outputs for
        // ChatML markers and repetition.
        #[allow(deprecated)]
        if let Ok(bytes) = model.token_to_bytes(token, Special::Tokenize) {
            out_bytes.extend_from_slice(&bytes);
        }
        batch.clear();
        batch.add(token, n_cur, &[0], true).expect("batch gen");
        n_cur += 1;
        ctx.decode(&mut batch).expect("decode gen");
    }

    if n_cur > n_max {
        eprintln!("[mojiroku-llm] generation limit reached");
    }
    let out = String::from_utf8_lossy(&out_bytes);
    print!("{}", out.trim());
}

#[cfg(test)]
mod tests {
    use super::{context_size, gpu_layers, head_tail};

    #[test]
    fn a_body_that_fits_is_not_cut() {
        assert_eq!(head_tail(100, 100, 8), None);
        assert_eq!(head_tail(0, 0, 8), None);
    }

    #[test]
    fn a_long_body_keeps_its_first_60_and_last_40_percent() {
        // 1000 - 8 marker tokens = 992 kept: 595 from the start, 397 from the end.
        assert_eq!(head_tail(5000, 1000, 8), Some((595, 397)));
        assert_eq!(head_tail(101, 100, 0), Some((60, 40)));
        assert_eq!(head_tail(10, 5, 8), Some((0, 0)));
    }

    #[test]
    fn a_context_is_as_large_as_the_prompt_needs_and_never_over_the_limit() {
        assert_eq!(context_size(1000, 2048, 32_768), 4096);
        assert_eq!(context_size(2032, 2048, 32_768), 4096);
        assert_eq!(context_size(2033, 2048, 32_768), 6144);
        assert_eq!(context_size(30_704, 2048, 32_768), 32_768);
        assert_eq!(context_size(60_000, 2048, 65_536), 63_488);
        assert_eq!(context_size(60_000, 2048, 32_768), 32_768);
    }

    #[test]
    fn gpu_layers_default_to_full_offload_and_accept_zero() {
        assert_eq!(gpu_layers(None, false), [1000]);
        assert_eq!(gpu_layers(Some("0"), false), [0]);
        assert_eq!(gpu_layers(Some(" 12 "), false), [12]);
        assert_eq!(gpu_layers(Some("cpu"), false), [1000]);
    }

    #[test]
    fn a_small_graphics_card_gets_fewer_layers_and_at_last_none() {
        let steps = gpu_layers(None, true);
        assert!(steps.is_sorted_by(|a, b| a > b), "{steps:?}");
        assert_eq!(steps.last(), Some(&0));
        assert_eq!(gpu_layers(Some("0"), true), [0]);
    }
}
