//! The separate `mojiroku-stt` program: start it, ask it and stop it (ADR-0066).
//!
//! It runs the models that need their own ggml, which would collide with Whisper's in one binary
//! (ADR-0007). `stt::helper` transcribes with it and `diarization::nemotron` separates speakers.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::error::{CoreError, Result};

/// The running program. It is stopped when this is dropped, and when the job is cancelled.
pub(crate) struct Program {
    child: Arc<Mutex<Child>>,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// The `error.*` key the user sees when the program fails.
    error_key: &'static str,
    /// Dropping it ends the thread that watches for a cancellation.
    _watch: Option<Sender<()>>,
}

impl Program {
    /// Start the program and wait until it has loaded the model.
    pub fn start(exe: &Path, model_path: &Path, error_key: &'static str) -> Result<Self> {
        let cpu_only = std::env::var("MOJIROKU_WHISPER_CPU_ONLY").as_deref() == Ok("1");
        match Self::launch(exe, model_path, error_key, cpu_only) {
            // The graphics card of a PC can be too small for the model.
            Err(e) if !cpu_only && cfg!(feature = "vulkan") => {
                crate::cancel::check()?;
                eprintln!("mojiroku-stt: not on the graphics card: {e}");
                Self::launch(exe, model_path, error_key, true)
            }
            started => started,
        }
    }

    fn launch(
        exe: &Path,
        model_path: &Path,
        error_key: &'static str,
        cpu_only: bool,
    ) -> Result<Self> {
        let mut command = Command::new(exe);
        command.arg(model_path);
        if cpu_only {
            command.arg("--cpu");
        }
        // The app has no console, so Windows would open one for the program.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| failed(error_key, e))?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        let child = Arc::new(Mutex::new(child));
        // Loading and decoding block this thread, so another one waits for the cancel flag.
        let watch = crate::cancel::current().map(|flag| {
            let (sender, receiver) = channel::<()>();
            let child = Arc::clone(&child);
            std::thread::spawn(move || {
                while receiver.recv_timeout(Duration::from_millis(100))
                    == Err(RecvTimeoutError::Timeout)
                {
                    if flag.load(Ordering::Relaxed) {
                        stop(&child);
                        break;
                    }
                }
            });
            sender
        });
        let mut program = Self {
            child,
            stdin,
            stdout,
            error_key,
            _watch: watch,
        };
        program.reply::<serde_json::Value>()?; // The model is loaded.
        Ok(program)
    }

    /// Send one request, `header` and its audio, and wait for the answer.
    pub fn ask<T: DeserializeOwned>(
        &mut self,
        header: &serde_json::Value,
        audio: &[f32],
    ) -> Result<T> {
        let mut request = format!("{header}\n").into_bytes();
        request.extend(audio.iter().flat_map(|sample| sample.to_le_bytes()));
        let sent = self
            .stdin
            .write_all(&request)
            .and_then(|()| self.stdin.flush());
        // When the program has stopped, its last line says why better than a broken pipe.
        let reply = self.reply()?;
        sent.map_err(|e| self.failed(e))?;
        Ok(reply)
    }

    fn reply<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line);
        crate::cancel::check()?;
        if read.map_err(|e| self.failed(e))? == 0 {
            return Err(self.failed("mojiroku-stt stopped"));
        }
        let reply: serde_json::Value = serde_json::from_str(&line).map_err(|e| self.failed(e))?;
        if let Some(error) = reply.get("error").and_then(|e| e.as_str()) {
            return Err(self.failed(error));
        }
        serde_json::from_value(reply).map_err(|e| self.failed(e))
    }

    fn failed(&self, detail: impl std::fmt::Display) -> CoreError {
        failed(self.error_key, detail)
    }
}

fn failed(key: &str, detail: impl std::fmt::Display) -> CoreError {
    CoreError::Model(format!("{key}: {detail}"))
}

impl Drop for Program {
    fn drop(&mut self) {
        stop(&self.child);
    }
}

fn stop(child: &Mutex<Child>) {
    let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
    // Both fail only when the program has ended already.
    let _ = child.kill();
    let _ = child.wait();
}
