//! Transcribe audio windows with Cohere Transcribe (ADR-0066).
//!
//! `mojiroku-stt MODEL.gguf [--cpu]`
//!
//! The parent (`mojiroku_core::stt::helper`) writes one request after another to stdin: a JSON line
//! `{"language":"ja","samples":N}` and then N samples of mono 16 kHz f32 in little-endian order.
//! Each answer is one JSON line on stdout. The first line is `{"ready":true}` once the model is
//! loaded. The program ends when stdin closes.

use std::io::{BufRead, Write};

use transcribe_cpp::{Backend, Error, Model, ModelOptions, RunOptions, TimestampKind, Transcript};

/// The longest window one request may carry (10 minutes), so a broken header cannot ask for all
/// the memory.
const MAX_SAMPLES: usize = 10 * 60 * 16_000;

#[derive(serde::Deserialize)]
struct Request {
    language: String,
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

/// The next request, or `None` when the parent has closed stdin.
fn read_request(input: &mut impl BufRead) -> Result<Option<(String, Vec<f32>)>, String> {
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
    let pcm = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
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
    let mut session = model.session().map_err(|e| e.to_string())?;
    write_line(&serde_json::json!({ "ready": true }))?;

    let mut input = std::io::stdin().lock();
    while let Some((language, pcm)) = read_request(&mut input)? {
        let options = RunOptions {
            language: Some(language),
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
        stream.extend(b"{\"language\":\"en\",\"samples\":0}\n");
        let mut input = stream.as_slice();
        assert_eq!(
            read_request(&mut input).unwrap(),
            Some(("ja".into(), vec![0.5, -0.25]))
        );
        assert_eq!(
            read_request(&mut input).unwrap(),
            Some(("en".into(), vec![]))
        );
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
