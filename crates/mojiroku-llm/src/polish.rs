//! Clean up dictated text (ADR-0065): remove fillers and false starts, add punctuation.
//!
//! The model is loaded and the instructions are read before the text arrives, so the app can
//! start this while the user is still speaking. Each stdin line is one JSON string and gets one
//! JSON line on stdout.
use std::{
    io::{BufRead, Write},
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::Instant,
};

#[allow(deprecated)]
use llama_cpp_2::model::Special;
use llama_cpp_2::{
    context::{params::LlamaContextParams, LlamaContext},
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::{LlamaChatMessage, LlamaModel},
    sampling::LlamaSampler,
    token::LlamaToken,
};

use super::translate::{answer, load_model, watch_parent};

const N_CTX: u32 = 8192;
const N_BATCH: usize = 2048;
/// Five minutes of fast speech is about 2,000 Japanese characters.
const MAX_INPUT_BYTES: usize = 12 * 1024;
/// llama.cpp sequence that holds the instructions, and the one a text is cleaned up in.
const INSTRUCTIONS: i32 = 0;
const TEXT: i32 = 1;
/// Stands for the dictated text while the chat template is applied.
const PLACEHOLDER: &str = "@@DICTATED@@";

/// The wording was chosen on `eval/dictation`. Run it again after a change.
fn system_prompt(lang: &str) -> &'static str {
    if lang == "en" {
        include_str!("polish_en.txt").trim_end()
    } else {
        include_str!("polish_ja.txt").trim_end()
    }
}

/// The prompt before and after the dictated text.
fn prompt_parts(
    model: &LlamaModel,
    lang: &str,
    no_think: bool,
) -> Result<(String, String), String> {
    let system = system_prompt(lang);
    let user = format!("<speech>\n{PLACEHOLDER}\n</speech>");
    let mut rendered = None;
    if let Ok(template) = model.chat_template(None) {
        for messages in [
            vec![("system", system.to_owned()), ("user", user.clone())],
            vec![("user", format!("{system}\n\n{user}"))],
        ] {
            let messages: Result<Vec<_>, _> = messages
                .into_iter()
                .map(|(role, content)| LlamaChatMessage::new(role.into(), content))
                .collect();
            if let Ok(messages) = messages {
                if let Ok(text) = model.apply_chat_template(&template, &messages, true) {
                    rendered = Some(text);
                    break;
                }
            }
        }
    }
    let mut rendered = rendered.unwrap_or_else(|| {
        format!("<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n")
    });
    if no_think {
        rendered.push_str("<think>\n\n</think>\n\n");
    }
    rendered
        .split_once(PLACEHOLDER)
        .map(|(before, after)| (before.to_owned(), after.to_owned()))
        .ok_or_else(|| "the chat template dropped the text".into())
}

/// Decodes `tokens` after `past` and asks for the logits of the last one.
fn decode(
    ctx: &mut LlamaContext,
    tokens: &[LlamaToken],
    past: usize,
    seq: i32,
) -> Result<i32, String> {
    let mut last = 0;
    for (chunk_index, chunk) in tokens.chunks(N_BATCH).enumerate() {
        let mut batch = LlamaBatch::new(N_BATCH, 1);
        let start = past + chunk_index * N_BATCH;
        for (index, &token) in chunk.iter().enumerate() {
            batch
                .add(
                    token,
                    (start + index) as i32,
                    &[seq],
                    index + 1 == chunk.len(),
                )
                .map_err(|e| e.to_string())?;
        }
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        last = batch.n_tokens() - 1;
    }
    Ok(last)
}

/// A context that has read the instructions in [`INSTRUCTIONS`]; each text runs in [`TEXT`].
struct Ready<'a> {
    ctx: LlamaContext<'a>,
    past: usize,
}

impl<'a> Ready<'a> {
    /// Reading the instructions takes seconds on a small Mac, so what the model made of them is
    /// kept in `saved` for the next start. The file never has anything of a dictated text.
    fn new(
        backend: &LlamaBackend,
        model: &'a LlamaModel,
        before: &str,
        saved: Option<&Path>,
    ) -> Result<Self, String> {
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(N_CTX))
            .with_n_seq_max(2)
            .with_kv_unified(true);
        let mut ctx = model
            .new_context(backend, params)
            .map_err(|e| e.to_string())?;
        let tokens = super::tokenize_prompt(model, before);
        let past = tokens.len();
        if let Some(saved) = saved {
            // Fails for a file of another model or llama.cpp version. Other instructions show in
            // the tokens.
            let loaded = ctx.state_seq_load_file(saved, INSTRUCTIONS, past);
            if loaded.is_ok_and(|(read, _)| read == tokens) {
                return Ok(Self { ctx, past });
            }
            ctx.clear_kv_cache_seq(Some(INSTRUCTIONS as u32), None, None)
                .map_err(|e| e.to_string())?;
        }
        decode(&mut ctx, &tokens, 0, INSTRUCTIONS)?;
        if let Some(saved) = saved {
            if let Err(e) = save_state(&ctx, &tokens, saved) {
                eprintln!("polish: instructions not saved: {e}");
            }
        }
        Ok(Self { ctx, past })
    }

    /// Starts a text right after the instructions, without anything from the text before it.
    fn start_text(&mut self) -> Result<(), String> {
        self.ctx
            .clear_kv_cache_seq(Some(TEXT as u32), None, None)
            .map_err(|e| e.to_string())?;
        self.ctx
            .copy_kv_cache_seq(INSTRUCTIONS, TEXT, None, None)
            .map_err(|e| e.to_string())
    }
}

/// Writes beside `path` first, so that a killed process leaves no half file there.
fn save_state(ctx: &LlamaContext, tokens: &[LlamaToken], path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = path.with_extension("part");
    ctx.state_seq_save_file(&part, INSTRUCTIONS, tokens)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

/// Where the state for these instructions and this model is kept.
fn state_file(dir: &str, model_path: &str, lang: &str) -> PathBuf {
    let model = Path::new(model_path).file_stem().unwrap_or_default();
    Path::new(dir).join(format!("{}-{lang}.state", model.to_string_lossy()))
}

/// Copying the source is the task, so there is no repetition penalty and no randomness.
fn sampler(model: &LlamaModel, lang: &str) -> LlamaSampler {
    let mut samplers = Vec::new();
    if lang == "ja" {
        // No simplified Chinese in Japanese text (ADR-0043).
        let biases = super::japanese::non_japanese_token_biases(model);
        samplers.push(LlamaSampler::logit_bias(model.n_vocab(), &biases));
    }
    samplers.push(LlamaSampler::greedy());
    LlamaSampler::chain_simple(samplers)
}

/// A cleaned text is about as long as the source, never much longer.
fn output_limit(source_tokens: usize) -> usize {
    source_tokens + source_tokens / 2 + 32
}

fn polish(
    model: &LlamaModel,
    ready: &mut Ready,
    sampler: &mut LlamaSampler,
    source: &str,
    after: &str,
) -> Result<String, String> {
    use llama_cpp_2::model::AddBos;
    ready.start_text()?;
    let past = ready.past;
    let ctx = &mut ready.ctx;
    let tokens = model
        .str_to_token(&format!("{source}{after}"), AddBos::Never)
        .map_err(|e| e.to_string())?;
    let limit = output_limit(tokens.len());
    if past + tokens.len() + limit + 1 > N_CTX as usize {
        return Err("the text exceeds the context limit".into());
    }
    let mut last = decode(ctx, &tokens, past, TEXT)?;
    let mut bytes = Vec::new();
    let mut batch = LlamaBatch::new(1, 1);
    for index in 0..limit {
        let token = sampler.sample(ctx, last);
        if model.is_eog_token(token) {
            let text = String::from_utf8(bytes).map_err(|_| "invalid UTF-8")?;
            return match text.trim() {
                "" => Err("the model returned no text".into()),
                text => Ok(text.to_owned()),
            };
        }
        #[allow(deprecated)]
        bytes.extend(
            model
                .token_to_bytes(token, Special::Tokenize)
                .map_err(|e| e.to_string())?,
        );
        batch.clear();
        batch
            .add(token, (past + tokens.len() + index) as i32, &[TEXT], true)
            .map_err(|e| e.to_string())?;
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;
        last = 0;
    }
    Err("the text exceeded the output limit".into())
}

fn parse_source(line: &str) -> Result<String, String> {
    let source: String =
        serde_json::from_str(line).map_err(|_| "a line must be one JSON string".to_string())?;
    if source.len() > MAX_INPUT_BYTES {
        return Err("the text is too long".into());
    }
    // A NUL cannot reach llama.cpp's C string and would panic in tokenization.
    if source.trim().is_empty() || source.contains('\0') {
        return Err("the text is empty or has a NUL character".into());
    }
    Ok(source.trim().to_owned())
}

/// `--polish MODEL ja|en [STATE_DIR] [--no-think]`: answers until stdin closes.
pub(super) fn run(args: &[String]) -> Result<(), String> {
    let no_think = args.iter().any(|arg| arg == "--no-think");
    let positional: Vec<_> = args.iter().filter(|arg| *arg != "--no-think").collect();
    let (model_path, lang, state_dir) = match positional[..] {
        [model_path, lang] => (model_path, lang, None),
        [model_path, lang, state_dir] => (model_path, lang, Some(state_dir)),
        _ => return Err("usage: --polish <model.gguf> <ja|en> [state_dir] [--no-think]".into()),
    };
    if !matches!(lang.as_str(), "ja" | "en") {
        return Err("the language must be ja or en".into());
    }
    #[cfg(unix)]
    watch_parent()?;
    let started = Instant::now();
    let backend = LlamaBackend::init().map_err(|e| e.to_string())?;
    let model = load_model(&backend, model_path)?;
    let (before, after) = prompt_parts(&model, lang, no_think)?;
    let saved = state_dir.map(|dir| state_file(dir, model_path, lang));
    let mut ready = Ready::new(&backend, &model, &before, saved.as_deref())?;
    let mut sampler = sampler(&model, lang);
    eprintln!("polish: ready_ms={}", started.elapsed().as_millis());
    let mut stdout = std::io::stdout().lock();
    for (index, line) in std::io::stdin().lock().lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let started = Instant::now();
        let result = parse_source(&line)
            .and_then(|source| polish(&model, &mut ready, &mut sampler, &source, &after));
        eprintln!("polish: line_ms={}", started.elapsed().as_millis());
        writeln!(stdout, "{}", answer(index, &result))
            .and_then(|()| stdout.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{output_limit, parse_source, state_file, system_prompt, MAX_INPUT_BYTES, N_CTX};

    #[test]
    fn each_model_and_language_has_its_own_state() {
        let file = |model, lang| state_file("/cache", model, lang).display().to_string();
        assert_eq!(
            file("/m/Qwen3.5-9B-Q4_K_M.gguf", "ja"),
            "/cache/Qwen3.5-9B-Q4_K_M-ja.state"
        );
        assert_ne!(file("/m/a.gguf", "ja"), file("/m/a.gguf", "en"));
        assert_ne!(file("/m/a.gguf", "ja"), file("/m/b.gguf", "ja"));
    }

    #[test]
    fn a_line_is_one_json_string_with_text() {
        assert_eq!(
            parse_source(r#"" 一行目\n\"二行目\" ""#).unwrap(),
            "一行目\n\"二行目\""
        );
        for line in ["", "text", r#"["a"]"#, r#""""#, r#""  ""#, r#""a\u0000b""#] {
            assert!(parse_source(line).is_err(), "accepted {line:?}");
        }
        let long = serde_json::to_string(&"a".repeat(MAX_INPUT_BYTES + 1)).unwrap();
        assert!(parse_source(&long).is_err());
    }

    /// The instructions take under 1,500 tokens (a token is at least one byte of them, and
    /// Japanese has three bytes per character). Five minutes of speech must fit beside them.
    #[test]
    fn five_minutes_of_speech_fit_in_the_context() {
        let speech = 2_000;
        assert!(1_500 + speech + output_limit(speech) < N_CTX as usize);
        for lang in ["ja", "en"] {
            assert!(system_prompt(lang).chars().count() < 1_500, "{lang}");
        }
    }
}
