//! `--translate-live`: the captions of a running recording (ADR-0080). The model stays loaded
//! between the turns, and the captions of one turn are translated side by side.
use std::io::{BufRead, Write};
use std::time::Instant;

use llama_cpp_2::context::{params::LlamaContextParams, LlamaContext};
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::AddBos;
use llama_cpp_2::token::logit_bias::LlamaLogitBias;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::{model::LlamaModel, sampling::LlamaSampler};

use super::{answer, blocked_tokens, check_source, make_sampler, prompt, split_args};
use super::{LlamaBackend, MAX_NEW};

/// Captions translated at the same time. A turn with more runs again for the rest.
const SIDE_BY_SIDE: usize = 6;
/// Tokens of all captions of a run together, with room for their translations.
const N_CTX: u32 = 4096;
const UNCHANGED: &str = "UNCHANGED";
const TRANSLATION: &str = "TRANSLATION\n";
/// Room for the tokens of `TRANSLATION`.
const MAX_HEADER: usize = 16;

/// A caption that is not being translated yet.
struct Waiting<'a> {
    index: usize,
    source: &'a str,
    tokens: Vec<LlamaToken>,
    /// How many of `tokens` the model has read already.
    known: usize,
}

impl Waiting<'_> {
    /// The cells it needs at most.
    fn cells(&self) -> usize {
        self.tokens.len() - self.known + MAX_HEADER + MAX_NEW
    }
}

/// A caption that is being translated in its own sequence.
struct Running {
    index: usize,
    sequence: i32,
    /// Where its next token goes.
    position: i32,
    /// Where the batch has the logits for its next token.
    logits: i32,
    sampler: LlamaSampler,
    bytes: Vec<u8>,
    generated: usize,
}

struct Translator<'a> {
    model: &'a LlamaModel,
    context: LlamaContext<'a>,
    batch: LlamaBatch<'a>,
    blocked: &'a [LlamaLogitBias],
    target: &'a str,
    no_think: bool,
    /// The tokens that every prompt begins with. Sequence 0 holds their state.
    start: Vec<LlamaToken>,
    unchanged: LlamaToken,
    translation: Vec<LlamaToken>,
}

fn text<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

fn context_params() -> LlamaContextParams {
    crate::context_params(N_CTX)
        .with_n_batch(N_CTX)
        .with_n_seq_max(SIDE_BY_SIDE as u32 + 1)
        // All sequences share the cells, so the start is there only once.
        .with_kv_unified(true)
}

fn common_start(a: &[LlamaToken], b: &[LlamaToken]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

impl<'a> Translator<'a> {
    fn new(
        backend: &LlamaBackend,
        model: &'a LlamaModel,
        blocked: &'a [LlamaLogitBias],
        target: &'a str,
        no_think: bool,
    ) -> Result<Self, String> {
        let context = model.new_context(backend, context_params()).map_err(text)?;
        let word = |word| model.str_to_token(word, AddBos::Never).map_err(text);
        let mut translator = Self {
            model,
            context,
            batch: LlamaBatch::new(N_CTX as usize, 1),
            blocked,
            target,
            no_think,
            start: Vec::new(),
            unchanged: *word(UNCHANGED)?.first().ok_or("no token")?,
            translation: word(TRANSLATION)?,
        };
        let (one, other) = (translator.tokens("1")?, translator.tokens("議題")?);
        let shared = common_start(&one, &other);
        for (position, &token) in one[..shared].iter().enumerate() {
            let last = position + 1 == shared;
            translator
                .batch
                .add(token, position as i32, &[0], last)
                .map_err(text)?;
        }
        translator
            .context
            .decode(&mut translator.batch)
            .map_err(text)?;
        translator.start = one[..shared].to_vec();
        Ok(translator)
    }

    fn tokens(&self, source: &str) -> Result<Vec<LlamaToken>, String> {
        let prompt = prompt(self.model, source, "", self.target, self.no_think)?;
        Ok(crate::tokenize_prompt(self.model, &prompt))
    }

    /// Translates `lines` and calls `on_answer` for each as soon as it is done.
    fn turn(
        &mut self,
        lines: &[String],
        mut on_answer: impl FnMut(usize, Result<String, String>) -> Result<(), String>,
    ) -> Result<(), String> {
        let room = N_CTX as usize - self.start.len();
        let mut waiting = std::collections::VecDeque::new();
        for (index, line) in lines.iter().enumerate() {
            let caption = check_source(line).and_then(|source| {
                let tokens = self.tokens(source)?;
                let known = if tokens.starts_with(&self.start) {
                    self.start.len()
                } else {
                    // It contains the usual delimiters, so its prompt names others.
                    0
                };
                let caption = Waiting {
                    index,
                    source,
                    tokens,
                    known,
                };
                if caption.cells() > room {
                    return Err("translation input exceeds the context limit".into());
                }
                Ok(caption)
            });
            match caption {
                Ok(caption) => waiting.push_back(caption),
                Err(error) => on_answer(index, Err(error))?,
            }
        }
        while !waiting.is_empty() {
            let mut free = room;
            let mut now = Vec::new();
            while now.len() < SIDE_BY_SIDE && waiting.front().is_some_and(|c| c.cells() <= free) {
                let caption = waiting.pop_front().ok_or("no caption")?;
                free -= caption.cells();
                now.push(caption);
            }
            self.run(&now, &mut on_answer)?;
        }
        Ok(())
    }

    fn run(
        &mut self,
        captions: &[Waiting],
        on_answer: &mut impl FnMut(usize, Result<String, String>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.batch.clear();
        let mut decisions = Vec::new();
        for (sequence, caption) in (1..).zip(captions) {
            self.forget(sequence)?;
            if caption.known > 0 {
                self.context
                    .copy_kv_cache_seq(0, sequence, None, None)
                    .map_err(text)?;
            }
            // The model may only begin with one of two words, so the longer one is read together with
            // the prompt. The logits before it tell which of the two the model wanted.
            let (prompt, header) = (&caption.tokens, &self.translation);
            let last = [prompt.len() - 1, prompt.len() + header.len() - 1];
            let all = prompt.iter().chain(header).enumerate();
            for (position, &token) in all.skip(caption.known) {
                self.batch
                    .add(
                        token,
                        position as i32,
                        &[sequence],
                        last.contains(&position),
                    )
                    .map_err(text)?;
                if position == last[0] {
                    decisions.push(self.batch.n_tokens() - 1);
                }
            }
        }
        self.context.decode(&mut self.batch).map_err(text)?;

        let mut running = Vec::new();
        for ((sequence, caption), decision) in (1..).zip(captions).zip(decisions) {
            let logits = self.context.get_logits_ith(decision);
            let wants = |token: LlamaToken| logits[token.0 as usize];
            if wants(self.unchanged) > wants(self.translation[0]) {
                on_answer(caption.index, Ok(caption.source.to_owned()))?;
                self.forget(sequence)?;
                continue;
            }
            let header = self.translation.len();
            running.push(Running {
                index: caption.index,
                sequence,
                position: (caption.tokens.len() + header) as i32,
                logits: decision + header as i32,
                sampler: make_sampler(self.model, self.blocked, false)?,
                bytes: Vec::new(),
                generated: 0,
            });
        }
        while !running.is_empty() {
            self.batch.clear();
            let mut going_on = Vec::new();
            for mut caption in running {
                // sample() also accepts the token.
                let token = caption.sampler.sample(&self.context, caption.logits);
                let ended = self.model.is_eog_token(token);
                if ended || caption.generated == MAX_NEW {
                    on_answer(caption.index, finished(caption.bytes, ended))?;
                    self.forget(caption.sequence)?;
                    continue;
                }
                caption
                    .bytes
                    .extend(crate::token_bytes(self.model, &[token]));
                caption.generated += 1;
                self.batch
                    .add(token, caption.position, &[caption.sequence], true)
                    .map_err(text)?;
                caption.position += 1;
                caption.logits = self.batch.n_tokens() - 1;
                going_on.push(caption);
            }
            running = going_on;
            if !running.is_empty() {
                self.context.decode(&mut self.batch).map_err(text)?;
            }
        }
        Ok(())
    }

    fn forget(&mut self, sequence: i32) -> Result<(), String> {
        self.context
            .clear_kv_cache_seq(Some(sequence as u32), None, None)
            .map(drop)
            .map_err(text)
    }
}

fn finished(bytes: Vec<u8>, ended: bool) -> Result<String, String> {
    if !ended {
        return Err("translation exceeded the output limit".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "translation returned invalid UTF-8")?;
    match text.trim() {
        "" => Err("translation returned no text".into()),
        text => Ok(text.to_owned()),
    }
}

/// Reads one JSON array of captions per line from stdin until it closes. Answers as
/// `--translate-lines` does and ends each turn with `{"done":true}`.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let (positional, no_think) = split_args(
        args,
        2,
        "usage: --translate-live <model.gguf> <ja|en> [--no-think]",
    )?;
    let target = positional[1].as_str();
    #[cfg(unix)]
    super::watch_parent()?;
    let started = Instant::now();
    let backend = LlamaBackend::init().map_err(text)?;
    let model = crate::load_model(&backend, positional[0], |_| context_params())?;
    let blocked = blocked_tokens(&model, target);
    let mut translator = Translator::new(&backend, &model, &blocked, target, no_think)?;
    eprintln!("translation: load_ms={}", started.elapsed().as_millis());
    let mut stdout = std::io::stdout().lock();
    for turn in std::io::stdin().lock().lines() {
        let started = Instant::now();
        let lines: Vec<String> = serde_json::from_str(&turn.map_err(text)?)
            .map_err(|_| "a turn must be a JSON array of captions")?;
        let mut write = |line: String| {
            writeln!(stdout, "{line}")
                .and_then(|()| stdout.flush())
                .map_err(text)
        };
        translator.turn(&lines, |index, result| write(answer(index, &result)))?;
        write(r#"{"done":true}"#.into())?;
        eprintln!(
            "translation: lines={} turn_ms={}",
            lines.len(),
            started.elapsed().as_millis()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_ends_where_two_prompts_differ() {
        let tokens = |ids: &[i32]| ids.iter().map(|&id| LlamaToken(id)).collect::<Vec<_>>();
        assert_eq!(common_start(&tokens(&[1, 2, 3, 4]), &tokens(&[1, 2, 5])), 2);
        assert_eq!(common_start(&tokens(&[1, 2]), &tokens(&[1, 2, 5])), 2);
    }

    #[test]
    fn only_a_finished_translation_with_text_counts() {
        assert_eq!(
            finished(" 議題です。\n".into(), true).unwrap(),
            "議題です。"
        );
        assert!(finished("議題".into(), false).is_err());
        assert!(finished(" \n".into(), true).is_err());
        assert!(finished("議".as_bytes()[..2].into(), true).is_err());
    }
}
