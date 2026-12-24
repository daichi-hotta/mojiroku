//! Transcribe audio with Cohere Transcribe (ADR-0066), or tell its speakers apart with Nemotron 3
//! Diarization (ADR-0067). The model file decides which.
//!
//! `mojiroku-stt MODEL.gguf [--cpu]`
//!
//! The parent (`mojiroku_core::helper`) writes one request after another to stdin: a JSON line
//! `{"language":"ja","samples":N}` and then N samples of mono 16 kHz f32 in little-endian order.
//! Each answer is one JSON line on stdout. The first line is `{"ready":true}` once the model is
//! loaded. The program ends when stdin closes.
//!
//! A transcription model answers each request with its text. The speaker model takes one recording
//! in pieces, without a language, and answers `{}` to each. A request without samples ends the
//! recording, and its answer has the turns of the whole recording.

use std::io::{BufRead, Write};

use transcribe_cpp::{
    Backend, DiarizeOptions, Error, Model, ModelOptions, Role, RunOptions, TimestampKind,
    Transcript,
};

/// The most audio one request may carry (10 minutes), so a broken header cannot ask for all the
/// memory.
const MAX_SAMPLES: usize = 10 * 60 * 16_000;

#[derive(serde::Deserialize)]
struct Request {
    #[serde(default)]
    language: Option<String>,
    samples: usize,
}

/// Times are in milliseconds from the start of the window.
#[derive(serde::Serialize)]
struct Answer {
    text: String,
    words: Vec<(String, i64, i64)>,
    /// The model stopped before the end of the speech; `text` is what it had until then.
    incomplete: bool,
}

fn answer(transcript: &Transcript, incomplete: bool) -> Answer {
    Answer {
        text: transcript.text.clone(),
        words: transcript
            .words
            .iter()
            .map(|w| (w.text.clone(), w.t0_ms, w.t1_ms))
            .collect(),
        incomplete,
    }
}

/// The language and the audio of one request.
type Piece = (Option<String>, Vec<f32>);

/// The next request, or `None` when the parent has closed stdin.
fn read_request(input: &mut impl BufRead) -> Result<Option<Piece>, String> {
    let mut header = String::new();
    if input.read_line(&mut header).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    let request: Request = serde_json::from_str(&header).map_err(|e| e.to_string())?;
    if request.samples > MAX_SAMPLES {
        return Err(format!("{} samples are too many", request.samples));
    }
    let mut bytes = vec![0_u8; request.samples * 4];
    input.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    let (samples, _) = bytes.as_chunks::<4>();
    let pcm = samples.iter().map(|b| f32::from_le_bytes(*b)).collect();
    Ok(Some((request.language, pcm)))
}

fn write_line(line: &impl serde::Serialize) -> Result<(), String> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, line).map_err(|e| e.to_string())?;
    out.write_all(b"\n")
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .ok_or("usage: mojiroku-stt MODEL.gguf [--cpu]")?;
    // Hosted macOS CI has a virtual GPU, like Whisper's MOJIROKU_WHISPER_CPU_ONLY.
    let cpu_only = args.next().as_deref() == Some("--cpu");
    transcribe_cpp::disable_logging();
    let options = ModelOptions {
        backend: if cpu_only {
            Backend::Cpu
        } else {
            Backend::Auto
        },
        ..Default::default()
    };
    let model = Model::load_with(&path, &options).map_err(|e| e.to_string())?;
    let mut input = std::io::stdin().lock();
    if model.roles().contains(Role::Diarize) {
        diarize(&model, &mut input)
    } else {
        transcribe(&model, &mut input)
    }
}

/// Answer each request with the text of its audio.
fn transcribe(model: &Model, input: &mut impl BufRead) -> Result<(), String> {
    let mut session = model.session().map_err(|e| e.to_string())?;
    write_line(&serde_json::json!({ "ready": true }))?;
    while let Some((language, pcm)) = read_request(input)? {
        let options = RunOptions {
            language,
            timestamps: TimestampKind::Word,
            ..Default::default()
        };
        let line = match session.run(&pcm, &options) {
            Ok(transcript) => answer(&transcript, false),
            Err(
                Error::OutputTruncated { partial, .. } | Error::OutputRepetition { partial, .. },
            ) => answer(&partial.unwrap_or_default(), true),
            Err(e) => return Err(e.to_string()),
        };
        write_line(&line)?;
    }
    Ok(())
}

/// Take one recording piece by piece and answer its end with `[start_ms, end_ms, speaker]` for each
/// turn. In pieces the result is the same as at once, and the parent can show progress.
fn diarize(model: &Model, input: &mut impl BufRead) -> Result<(), String> {
    let mut session = model.diarize_session().map_err(|e| e.to_string())?;
    let mut stream = session
        .stream(&DiarizeOptions::default())
        .map_err(|e| e.to_string())?;
    write_line(&serde_json::json!({ "ready": true }))?;
    while let Some((_, pcm)) = read_request(input)? {
        if !pcm.is_empty() {
            stream.feed(&pcm).map_err(|e| e.to_string())?;
            write_line(&serde_json::json!({}))?;
            continue;
        }
        let turns: Vec<(i64, i64, i32)> = stream
            .flush()
            .map_err(|e| e.to_string())?
            .segments
            .iter()
            .map(|s| (s.t0_ms, s.t1_ms, s.speaker_id))
            .collect();
        return write_line(&serde_json::json!({ "turns": turns }));
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        // The parent shows this line; stderr is for a developer who runs the program by hand.
        let _ = write_line(&serde_json::json!({ "error": error }));
        eprintln!("[mojiroku-stt] {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_read_one_after_another_until_stdin_closes() {
        let mut stream = b"{\"language\":\"ja\",\"samples\":2}\n".to_vec();
        for sample in [0.5_f32, -0.25] {
            stream.extend(sample.to_le_bytes());
        }
        stream.extend(b"{\"samples\":0}\n");
        let mut input = stream.as_slice();
        assert_eq!(
            read_request(&mut input).unwrap(),
            Some((Some("ja".into()), vec![0.5, -0.25]))
        );
        assert_eq!(read_request(&mut input).unwrap(), Some((None, vec![])));
        assert_eq!(read_request(&mut input).unwrap(), None);
    }

    #[test]
    fn a_broken_or_cut_request_is_an_error() {
        for stream in [
            &b"nonsense\n"[..],
            b"{\"language\":\"ja\",\"samples\":99999999999}\n",
            b"{\"language\":\"ja\",\"samples\":4}\nabc",
        ] {
            assert!(read_request(&mut &stream[..]).is_err());
        }
    }
}
