//! Local mojiroku MCP server over stdio or HTTP.
//!
//! Read meeting history from mojiroku.db in read-only mode.
//!
//! Use stdio by default or select a port with --http.
//!
//! Reserve stdout for JSON-RPC in stdio mode.
//!
//! Use SqliteStore::open_readonly.
//!
//! HTTP and relay run under launchd. If opening the database fails, report the
//!   reason and retry on the next call so recovery needs no restart.
//! Exit when an update or rebuild replaces the executable.
//!   Let launchd KeepAlive start the new build.

mod relay;
mod turns;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use axum::response::IntoResponse;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
    transport::{
        stdio,
        streamable_http_server::{
            session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
        },
    },
    ErrorData, ServerHandler, ServiceExt,
};
use serde::Serialize;

use mojiroku_core::app_data;
use mojiroku_core::store::SqliteStore;
use mojiroku_core::summarize::transcript_with_speaker_names;

// Tool arguments

// Keep schemars argument docs and tool descriptions in English for LLM clients. Meeting data
// supports Japanese and English regardless of app settings.
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct SearchArgs {
    /// Search keywords. Pass **short terms** that identify the meeting (e.g. "MVP", "budget",
    /// "kickoff"). Full-text search matches contiguous substrings, so a natural-language
    /// question (e.g. "what was decided in last week's MVP meeting") tends to miss.
    /// **Separate multiple terms with spaces** to OR-search them and merge the results.
    query: String,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct GetMeetingArgs {
    /// recording_id of the target meeting (an id returned by search_meetings /
    /// list_recent_meetings).
    recording_id: String,
    /// When true, also return the verbatim full transcript, one line per speaker turn (a very
    /// long turn takes several lines). Defaults to false because it can be very long.
    #[serde(default)]
    include_transcript: bool,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct ListRecentArgs {
    /// Maximum number of meetings to return (default 20).
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct ListOpenTodosArgs {
    /// Maximum number of to-dos to return (default 50). `total` in the result counts all of them.
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct GetSeriesDigestArgs {
    /// recording_id of any one meeting of the series (an id returned by search_meetings /
    /// list_recent_meetings).
    recording_id: String,
}

// Tool results

#[derive(Serialize)]
struct MeetingRef {
    recording_id: String,
    title: String,
    created_at: String,
    duration_minutes: u64,
}

#[derive(Serialize)]
struct SearchHitOut {
    recording_id: String,
    title: String,
    created_at: String,
    /// Excerpt around the match.
    snippet: String,
}

#[derive(Serialize)]
struct SpeakerOut {
    id: String,
    /// User-assigned name or default numbered label.
    name: String,
}

#[derive(Serialize)]
struct ActionItemOut {
    text: String,
    assignee: Option<String>,
    due: Option<String>,
    /// Completion status. Older databases lack done_at.
    done: bool,
}

#[derive(Serialize)]
struct OpenTodoOut {
    recording_id: String,
    title: String,
    created_at: String,
    text: String,
    assignee: Option<String>,
    due: Option<String>,
}

#[derive(Serialize)]
struct OpenTodosOut {
    /// Count before applying limit.
    total: usize,
    todos: Vec<OpenTodoOut>,
}

#[derive(Serialize)]
struct SeriesTodoOut {
    text: String,
    assignee: Option<String>,
    due: Option<String>,
}

#[derive(Serialize)]
struct SeriesMeetingOut {
    recording_id: String,
    title: String,
    created_at: String,
    decisions: Vec<String>,
    open_todos: Vec<SeriesTodoOut>,
}

#[derive(Serialize)]
struct SeriesDigestOut {
    /// Series recording count before truncation.
    total: usize,
    meetings: Vec<SeriesMeetingOut>,
}

#[derive(Serialize)]
struct SummaryOut {
    template_id: String,
    content: String,
    action_items: Vec<ActionItemOut>,
}

#[derive(Serialize)]
struct MeetingOut {
    recording_id: String,
    title: String,
    created_at: String,
    duration_minutes: u64,
    language: Option<String>,
    speakers: Vec<SpeakerOut>,
    summaries: Vec<SummaryOut>,
    /// Include speaker turns only when include_transcript=true.
    #[serde(skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
}

// Server

/// Cache only successful read-only connections so failures can recover.
struct StoreSlot {
    path: PathBuf,
    // SqliteStore protects its connection with a mutex.
    store: Mutex<Option<Arc<SqliteStore>>>,
}

impl StoreSlot {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            store: Mutex::new(None),
        }
    }

    /// Return a connection or explain the failure to the MCP client.
    ///
    /// Recheck the schema on each call, even after opening.
    fn get(&self) -> Result<Arc<SqliteStore>, ErrorData> {
        let mut slot = self.store.lock().expect("store slot poisoned");
        if let Some(store) = slot.as_ref() {
            match store.ensure_supported_schema() {
                Ok(()) => return Ok(store.clone()),
                Err(e) => {
                    *slot = None;
                    return Err(open_failed(e));
                }
            }
        }
        let store = Arc::new(SqliteStore::open_readonly(&self.path).map_err(open_failed)?);
        *slot = Some(store.clone());
        Ok(store)
    }
}

/// Where the installed app has its own copy of this program.
const BUNDLED_MCP: &str = if cfg!(windows) {
    "%LOCALAPPDATA%\\Microsoft\\WindowsApps\\mojiroku-mcp.exe for the app from the Microsoft Store, \
     otherwise mojiroku-mcp.exe in the folder of the app, usually %LOCALAPPDATA%\\mojiroku"
} else {
    "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp"
};

fn open_failed(e: mojiroku_core::CoreError) -> ErrorData {
    ErrorData::internal_error(
        format!(
            "mojiroku-mcp could not open the meeting database: {e}. If the mojiroku app was \
             updated, run the mojiroku-mcp bundled with it ({BUNDLED_MCP}), which always matches \
             the app's database."
        ),
        None,
    )
}

#[derive(Clone)]
struct MojirokuMcp {
    // rmcp may clone the server per session.
    store: Arc<StoreSlot>,
    // Referenced by code generated by tool_handler.
    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

impl MojirokuMcp {
    fn new(store: Arc<StoreSlot>) -> Self {
        Self {
            store,
            tool_router: Self::tool_router(),
        }
    }
}

fn title_or_untitled(title: Option<String>) -> String {
    title.unwrap_or_else(|| "(untitled)".to_string())
}

fn title_of(r: &mojiroku_core::Recording) -> String {
    title_or_untitled(r.title.clone())
}

fn db_err(ctx: &str, e: impl std::fmt::Display) -> ErrorData {
    ErrorData::internal_error(format!("{ctx}: {e}"), None)
}

/// rmcp logs this error, so it must not repeat what the client sent.
fn recording_not_found() -> ErrorData {
    ErrorData::resource_not_found("recording_id not found", None)
}

fn to_json(v: &impl Serialize) -> Result<String, ErrorData> {
    serde_json::to_string_pretty(v).map_err(|e| db_err("serialize", e))
}

#[tool_router]
impl MojirokuMcp {
    #[tool(
        description = "Full-text search over locally stored meeting notes (matches title, \
                       transcript, minutes and other summaries; works for Japanese and English \
                       content). Pass **short keywords** that identify the meeting, not a \
                       natural-language question. Multiple space-separated terms are \
                       OR-searched. Pass a hit's recording_id to get_meeting for details."
    )]
    fn search_meetings(
        &self,
        Parameters(SearchArgs { query }): Parameters<SearchArgs>,
    ) -> Result<String, ErrorData> {
        // LLMs often send natural language. Search whitespace-separated terms independently and
        // union recording IDs here. UI searches still match one contiguous phrase.
        let store = self.store.get()?;
        let terms: Vec<&str> = query.split_whitespace().collect();
        let hits = if terms.len() <= 1 {
            store
                .search_recordings(query.trim())
                .map_err(|e| db_err("search", e))?
        } else {
            let mut seen = std::collections::HashSet::new();
            let mut merged = Vec::new();
            for term in terms {
                let part = store
                    .search_recordings(term)
                    .map_err(|e| db_err("search", e))?;
                for h in part {
                    if seen.insert(h.recording.id.clone()) {
                        merged.push(h);
                    }
                }
            }
            merged
        };
        let out: Vec<SearchHitOut> = hits
            .into_iter()
            .map(|h| SearchHitOut {
                recording_id: h.recording.id.clone(),
                title: title_of(&h.recording),
                created_at: h.recording.created_at,
                snippet: h.snippet,
            })
            .collect();
        to_json(&out)
    }

    #[tool(
        description = "List recent locally stored meetings, newest first. Pass a recording_id \
                       to get_meeting for details."
    )]
    fn list_recent_meetings(
        &self,
        Parameters(ListRecentArgs { limit }): Parameters<ListRecentArgs>,
    ) -> Result<String, ErrorData> {
        let limit = limit.unwrap_or(20);
        let recs = self
            .store
            .get()?
            .list_recordings()
            .map_err(|e| db_err("list", e))?;
        let out: Vec<MeetingRef> = recs
            .into_iter()
            .take(limit)
            .map(|r| MeetingRef {
                recording_id: r.id.clone(),
                title: title_of(&r),
                created_at: r.created_at,
                duration_minutes: r.duration_ms / 60_000,
            })
            .collect();
        to_json(&out)
    }

    #[tool(
        description = "List the to-dos that are still open in all locally stored meetings, \
                       newest meeting first. The user ticks a to-do in the app when it is done. \
                       `due` is free text from the minutes, not a parsed date. Pass a \
                       recording_id to get_meeting for the meeting behind a to-do."
    )]
    fn list_open_todos(
        &self,
        Parameters(ListOpenTodosArgs { limit }): Parameters<ListOpenTodosArgs>,
    ) -> Result<String, ErrorData> {
        let items = self
            .store
            .get()?
            .list_open_action_items()
            .map_err(|e| db_err("list_open_todos", e))?;
        to_json(&OpenTodosOut {
            total: items.len(),
            todos: items
                .into_iter()
                .take(limit.unwrap_or(50))
                .map(|a| OpenTodoOut {
                    recording_id: a.recording_id,
                    title: title_or_untitled(a.recording_title),
                    created_at: a.recording_created_at,
                    text: a.text,
                    assignee: a.assignee,
                    due: a.due,
                })
                .collect(),
        })
    }

    #[tool(
        description = "Get what a recurring meeting decided over time and which of its to-dos \
                       are still open, newest meeting first. Meetings belong to one series when \
                       their titles are the same apart from a number or date at the start or \
                       end. `total` counts the whole series, `meetings` holds the newest 12. \
                       `total` is 0 when the meeting belongs to no series: no other meeting \
                       has the same title, or the title is only a default such as \"Meeting\" or \
                       a recorder's file name such as \"Zoom\", which never forms a series. \
                       `decisions` come from the saved minutes, so an empty list can also mean \
                       that a meeting has no minutes."
    )]
    fn get_series_digest(
        &self,
        Parameters(GetSeriesDigestArgs { recording_id }): Parameters<GetSeriesDigestArgs>,
    ) -> Result<String, ErrorData> {
        let store = self.store.get()?;
        let digest = store
            .series_digest(&recording_id)
            .map_err(|e| db_err("get_series_digest", e))?;
        let Some(digest) = digest else {
            // Core returns None for missing series and missing recordings. Treat a missing
            // recording as an error.
            let known = store
                .list_recordings()
                .map_err(|e| db_err("get_series_digest", e))?
                .iter()
                .any(|r| r.id == recording_id);
            if !known {
                return Err(recording_not_found());
            }
            return to_json(&SeriesDigestOut {
                total: 0,
                meetings: Vec::new(),
            });
        };
        let meetings = digest
            .sessions
            .into_iter()
            .map(|s| SeriesMeetingOut {
                decisions: digest
                    .decisions
                    .iter()
                    .filter(|d| d.recording_id == s.recording_id)
                    .map(|d| d.text.clone())
                    .collect(),
                open_todos: digest
                    .open_items
                    .iter()
                    .filter(|a| a.recording_id == s.recording_id)
                    .map(|a| SeriesTodoOut {
                        text: a.text.clone(),
                        assignee: a.assignee.clone(),
                        due: a.due.clone(),
                    })
                    .collect(),
                recording_id: s.recording_id,
                title: s.title,
                created_at: s.created_at,
            })
            .collect();
        to_json(&SeriesDigestOut {
            total: digest.total,
            meetings,
        })
    }

    #[tool(
        description = "Get the details of a meeting (summaries, metadata, speakers). The \
                       verbatim transcript is omitted by default; set include_transcript=true \
                       to also return the full speaker-labeled transcript (can be very long)."
    )]
    fn get_meeting(
        &self,
        Parameters(GetMeetingArgs {
            recording_id,
            include_transcript,
        }): Parameters<GetMeetingArgs>,
    ) -> Result<String, ErrorData> {
        let detail = self
            .store
            .get()?
            .get_recording_detail(&recording_id)
            .map_err(|e| db_err("get_meeting", e))?
            .ok_or_else(recording_not_found)?;

        let speakers = detail
            .speakers
            .iter()
            .map(|s| SpeakerOut {
                id: s.id.clone(),
                name: s.display_name.clone().unwrap_or_else(|| s.label.clone()),
            })
            .collect();
        let summaries = detail
            .summaries
            .iter()
            .map(|s| SummaryOut {
                template_id: s.template_id.clone(),
                content: s.content.clone(),
                action_items: s
                    .action_items
                    .iter()
                    .map(|a| ActionItemOut {
                        text: a.text.clone(),
                        assignee: a.assignee.clone(),
                        due: a.due.clone(),
                        done: a.done,
                    })
                    .collect(),
            })
            .collect();
        // Prefix each turn with the speaker's display name or saved label.
        let language = detail.transcript.language.clone();
        let lang = mojiroku_core::lang::Lang::from_code(language.as_deref().unwrap_or("ja"));
        let transcript = include_transcript.then(|| {
            let turns = turns::join_turns(detail.transcript);
            transcript_with_speaker_names(&turns, lang, &detail.speakers)
        });

        to_json(&MeetingOut {
            recording_id: detail.recording.id.clone(),
            title: title_of(&detail.recording),
            created_at: detail.recording.created_at.clone(),
            duration_minutes: detail.recording.duration_ms / 60_000,
            language,
            speakers,
            summaries,
            transcript,
        })
    }
}

#[tool_handler]
impl ServerHandler for MojirokuMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Search and read the user's local mojiroku meeting notes (recording -> transcript \
             -> summaries, with speaker separation). Start with search_meetings to find a \
             meeting, or list_recent_meetings for the latest ones, then pass the recording_id \
             to get_meeting for summaries, speakers, and (optionally) the full transcript. \
             Give search_meetings short identifying keywords (e.g. \"MVP\", \"budget\"), not a \
             natural-language question. If a search misses, try shorter or different terms, or \
             list recent meetings and narrow down with get_meeting. For what is left to do \
             across meetings, call list_open_todos. For what a recurring meeting decided over \
             time, pass one of its meetings to get_series_digest.",
        )
    }
}

// ============================ CLI ============================

/// HTTP mode configuration.
struct HttpConfig {
    /// Bind only to 127.0.0.1 to prevent LAN access.
    port: u16,
    /// Use rmcp Host checks to prevent DNS rebinding.
    extra_allowed_hosts: Vec<String>,
    /// Resolve the executable path at startup to monitor replacement.
    exe_path: PathBuf,
}

enum Mode {
    /// Default transport launched by the MCP client.
    Stdio,
    Http(HttpConfig),
    Relay(relay::RelayConfig),
}

struct Cli {
    db_path: PathBuf,
    mode: Mode,
}

/// Accept --db, --http, repeated --allowed-host, or --relay with --device instead of HTTP. Allow
/// --flag=value. Reject typos to prevent launchd from hanging in unintended stdio mode.
fn parse_cli() -> Result<Cli, String> {
    let mut db: Option<PathBuf> = None;
    let mut http_port: Option<u16> = None;
    let mut extra_allowed_hosts: Vec<String> = Vec::new();
    let mut relay_url: Option<String> = None;
    let mut device_id: Option<String> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let (flag, inline_value) = match arg.split_once('=') {
            Some((f, v)) => (f.to_owned(), Some(v.to_owned())),
            None => (arg, None),
        };
        let mut take_value = || -> Result<String, String> {
            inline_value
                .clone()
                .or_else(|| args.next())
                .ok_or_else(|| format!("{flag} requires a value"))
        };
        match flag.as_str() {
            "--db" => db = Some(PathBuf::from(take_value()?)),
            "--http" => {
                let v = take_value()?;
                http_port = Some(v.parse().map_err(|_| format!("invalid --http port: {v}"))?);
            }
            "--allowed-host" => extra_allowed_hosts.push(take_value()?),
            "--relay" => relay_url = Some(take_value()?),
            "--device" => device_id = Some(take_value()?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    // Prefer --db, then MOJIROKU_DB, then the default app data path.
    let db_path = db
        .or_else(|| std::env::var_os("MOJIROKU_DB").map(PathBuf::from))
        .unwrap_or_else(default_db_path);
    let exe_path = || {
        std::env::current_exe()
            .map_err(|e| format!("cannot resolve the mojiroku-mcp executable path: {e}"))
    };
    let mode = match (http_port, relay_url, device_id) {
        (None, None, None) => Mode::Stdio,
        (Some(port), None, None) => Mode::Http(HttpConfig {
            port,
            extra_allowed_hosts,
            exe_path: exe_path()?,
        }),
        (None, Some(url), Some(id)) => Mode::Relay(relay::RelayConfig::new(&url, id, exe_path()?)?),
        (None, ..) => return Err("--relay and --device must be used together".into()),
        (Some(_), ..) => return Err("--http and --relay cannot be used together".into()),
    };
    Ok(Cli { db_path, mode })
}

/// The app's database. An update can restart this server before the app has moved the data of the
/// old bundle ID (ADR-0079), so look where it is now.
fn default_db_path() -> PathBuf {
    let base = app_data::base_dir().unwrap_or_default();
    app_data::data_dir(&base).join(app_data::DB_FILE)
}

// HTTP authentication

/// Check the Authorization bearer token.
fn bearer_token_matches(headers: &axum::http::HeaderMap, expected: &str) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|got| constant_time_eq(got.as_bytes(), expected.as_bytes()))
}

/// Avoid leaking matching token prefixes through timing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn run_http(
    handler: MojirokuMcp,
    http: HttpConfig,
) -> Result<std::convert::Infallible, Box<dyn std::error::Error>> {
    // Read the token from the environment so it stays out of process arguments.
    let token = std::env::var("MOJIROKU_MCP_TOKEN").unwrap_or_default();
    if token.len() < 32 {
        return Err(
            "--http requires env MOJIROKU_MCP_TOKEN (>= 32 chars, e.g. `openssl rand -hex 32`)"
                .into(),
        );
    }
    let token: Arc<str> = token.into();

    let mut config = StreamableHttpServerConfig::default();
    config
        .allowed_hosts
        .extend(http.extra_allowed_hosts.iter().cloned());

    let mcp_service = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Arc::new(LocalSessionManager::default()),
        config,
    );

    let app =
        axum::Router::new()
            .nest_service("/mcp", mcp_service)
            .layer(axum::middleware::from_fn({
                let token = token.clone();
                move |req: axum::extract::Request, next: axum::middleware::Next| {
                    let token = token.clone();
                    async move {
                        if bearer_token_matches(req.headers(), &token) {
                            next.run(req).await
                        } else {
                            // Return 401 for missing, malformed and incorrect credentials alike.
                            (
                                axum::http::StatusCode::UNAUTHORIZED,
                                [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
                            )
                                .into_response()
                        }
                    }
                }
            }));

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], http.port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(
        "serving MCP (streamable HTTP, bearer auth) at http://{}/mcp",
        listener.local_addr()?
    );
    let restart = async move {
        exe_replaced(&http.exe_path).await;
        // Open SSE connections can delay graceful shutdown.
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            std::process::exit(EXIT_EXE_REPLACED);
        });
    };
    axum::serve(listener, app)
        .with_graceful_shutdown(restart)
        .await?;
    // Only executable replacement stops the server here.
    std::process::exit(EXIT_EXE_REPLACED);
}

/// Wait for executable replacement indefinitely if checks are disabled.
async fn exe_replaced(exe_path: &Path) {
    match exe_check_interval() {
        Some(interval) => wait_for_exe_change(exe_path, interval).await,
        None => std::future::pending().await,
    }
    tracing::info!(
        "the mojiroku-mcp executable was replaced (app update or rebuild); exiting with \
         code {EXIT_EXE_REPLACED} so launchd starts the new build"
    );
}

/// Exit code for executable replacement (EX_TEMPFAIL).
const EXIT_EXE_REPLACED: i32 = 75;

/// Interval between executable checks.
fn exe_check_interval() -> Option<Duration> {
    let secs = std::env::var("MOJIROKU_MCP_EXE_CHECK_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);
    (secs > 0).then(|| Duration::from_secs(secs))
}

/// Identify replacements after app updates or rebuilds.
#[derive(Debug, PartialEq, Eq)]
struct ExeStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
}

fn exe_stamp(path: &Path) -> Option<ExeStamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(ExeStamp {
        len: meta.len(),
        modified: meta.modified().ok(),
        #[cfg(unix)]
        inode: std::os::unix::fs::MetadataExt::ino(&meta),
    })
}

/// Wait for a different file at the original path. Ignore temporary absence during replacement.
async fn wait_for_exe_change(path: &Path, interval: Duration) {
    let Some(started) = exe_stamp(path) else {
        tracing::warn!(
            "cannot read {}; restarting on executable replacement is off",
            path.display()
        );
        return std::future::pending().await;
    };
    loop {
        tokio::time::sleep(interval).await;
        if exe_stamp(path).is_some_and(|now| now != started) {
            return;
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Always log to stderr. Stdio reserves stdout for JSON-RPC.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    // Keep panic diagnostics on stderr too.
    std::panic::set_hook(Box::new(|info| {
        eprintln!("[mojiroku-mcp] panic: {info}");
    }));

    let cli = parse_cli()?;
    tracing::info!("opening db (read-only): {}", cli.db_path.display());
    // open_readonly rejects schemas newer than this build.
    let store = Arc::new(StoreSlot::new(cli.db_path.clone()));
    if let Err(e) = store.get() {
        // The client launches a fresh stdio server on each start.
        if matches!(cli.mode, Mode::Stdio) {
            return Err(
                format!("DB open failed ({}): {}", cli.db_path.display(), e.message).into(),
            );
        }
        tracing::warn!(
            "DB open failed ({}): {}; serving anyway and retrying on each tool call",
            cli.db_path.display(),
            e.message
        );
    }
    let handler = MojirokuMcp::new(store);

    match cli.mode {
        Mode::Http(http) => match run_http(handler, http).await? {},
        Mode::Relay(config) => {
            let exe_path = config.exe_path.clone();
            let router = relay::router(move || Ok(handler.clone()));
            tokio::select! {
                never = relay::run(router, config) => match never {},
                () = exe_replaced(&exe_path) => std::process::exit(EXIT_EXE_REPLACED),
            }
        }
        Mode::Stdio => {
            let service = handler
                .serve(stdio())
                .await
                .inspect_err(|e| tracing::error!("serve error: {e:?}"))?;
            service.waiting().await?;
        }
    }
    Ok(())
}
