//! mojiroku ローカル MCP サーバー（stdio / streamable HTTP）。ADR-0010 / ADR-0025。
//!
//! 履歴 DB（`mojiroku.db`）を**読み取り専用**で開き、Claude Desktop / Claude Code 等の
//! MCP クライアントから自分の議事録を検索・参照できるようにする。ローカル完結・$0。
//!
//! 既定は従来通り stdio。`--http <port>` を渡すと streamable HTTP サーバーとして
//! `127.0.0.1:<port>/mcp` で待ち受ける（Cloudflare Tunnel 経由で claude.ai から使う経路。
//! Bearer トークン必須・loopback bind のみ）。`--relay <wss URL> --device <ID>` は待ち受けをせず、
//! こちらから中継へつないで claude.ai の要求に答える（relay.rs、ADR-0053 part 2）。
//!
//! **stdio モードでは stdout は JSON-RPC 専用**（rmcp の stdio transport が使う）。ログ・
//! panic・診断はすべて **stderr** へ出す。stdout に 1 行でも混ざると JSON-RPC ストリームが
//! 壊れる（HTTP モードでも同じ規約に揃える）。
//!
//! DB は `SqliteStore::open_readonly`（migrate しない・スキーマを触らない）で開く。
//! アプリ本体（writer）と並行可能（WAL）で、アプリ非起動でも履歴を読める。
//!
//! HTTP モードと中継モードは launchd で常駐する前提なので、次の 2 点で「古いバイナリのまま動き続ける」
//! 事故を防ぐ（Issue #198）。
//! - DB が開けなくても（本バイナリより新しいスキーマなど）待ち受けは続け、ツール呼び出しに
//!   理由を返す。呼び出しのたびに開き直すので、DB 側が直れば再起動なしで戻る。
//! - 自分の実行ファイルが置き換わったら（アプリ更新・再ビルド）終了コード 75 で抜け、
//!   launchd の KeepAlive に新しいビルドを起動させる。

mod relay;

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

use mojiroku_core::store::SqliteStore;
use mojiroku_core::summarize::transcript_with_speaker_names;

// ============================ ツール入力 ============================

// 引数 doc（schemars 経由でツールスキーマに載る）とツール description の読者は LLM クライアント
// なので**英語に一本化**する（アプリ設定の言語では切り替えない。会議データ自体は日英どちらでも
// 検索・参照できる）。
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
    /// When true, also return the verbatim full transcript. Defaults to false because it can
    /// be very long.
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

// ============================ ツール出力（LLM 向け・可読フィールド）============================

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
    /// マッチ箇所のスニペット（全文ではない）。
    snippet: String,
}

#[derive(Serialize)]
struct SpeakerOut {
    id: String,
    /// 表示名（ユーザー改名があればそれ、無ければ既定ラベル「話者N」）。
    name: String,
}

#[derive(Serialize)]
struct ActionItemOut {
    text: String,
    assignee: Option<String>,
    due: Option<String>,
    /// アプリで済みにしたか。`done_at` の無い古い DB では常に false。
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
    /// `limit` で切る前の件数。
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
    /// 読む件数の上限で切る前の、シリーズの録音数。シリーズが無ければ 0。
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
    /// include_transcript=true のときだけ含む話者ラベル付き逐語全文。
    #[serde(skip_serializing_if = "Option::is_none")]
    transcript: Option<String>,
}

// ============================ サーバ ============================

/// 履歴 DB の読み取り専用ハンドル。開けた接続だけを保持し、開けなければ次の呼び出しで開き直す。
struct StoreSlot {
    path: PathBuf,
    // SqliteStore は Mutex<Connection> を内包し非 Clone なので Arc で配る。
    store: Mutex<Option<Arc<SqliteStore>>>,
}

impl StoreSlot {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            store: Mutex::new(None),
        }
    }

    /// 開いた接続を返す。失敗の理由は MCP クライアント（claude.ai など）にそのまま見せる。
    /// DB のパスはユーザー名を含むので載せない（ログには main が出す）。
    ///
    /// 開いた後も呼び出しのたびにスキーマを確かめる。手元ビルドのように実行ファイルが置き換わらない
    /// 常駐プロセスでも、アプリが DB を新しいスキーマへ進めた時点で理由を返せるように。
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

fn open_failed(e: mojiroku_core::CoreError) -> ErrorData {
    ErrorData::internal_error(
        format!(
            "mojiroku-mcp could not open the meeting database: {e}. If the mojiroku app was \
             updated, run the mojiroku-mcp bundled with it \
             (/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp), which always matches the \
             app's database."
        ),
        None,
    )
}

#[derive(Clone)]
struct MojirokuMcp {
    // サーバは rmcp によりセッションごとに clone され得るので Arc 共有。
    store: Arc<StoreSlot>,
    // #[tool_handler] が生成するコードから参照されるが、lint はマクロ生成の read を見られず誤検知する。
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
        description = "Full-text search over locally stored meeting notes (matches transcript \
                       body and title; works for Japanese and English content). Pass **short \
                       keywords** that identify the meeting, not a natural-language question. \
                       Multiple space-separated terms are OR-searched. Pass a hit's \
                       recording_id to get_meeting for details."
    )]
    fn search_meetings(
        &self,
        Parameters(SearchArgs { query }): Parameters<SearchArgs>,
    ) -> Result<String, ErrorData> {
        // LLM クライアントは自然文を渡しがちだが、store の全文検索は「クエリ全体＝1 フレーズの
        // 連続部分文字列一致」（UI 検索ボックス向けの意味論）。ここ（MCP 層）だけ寛容化し、
        // 空白区切りの各語を OR 検索して recording_id で union する（UI の search_recordings は無変更）。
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
            // core は「シリーズが無い」も「その id の録音が無い」も None で返す。後者は間違いとして返す。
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
        // 各行は話者の表示名（無ければ保存ラベル）で始める（Issue #291）。speakers に無い id の
        // フォールバック（生の "S1" → 「話者N」/ "Speaker N"）は、その録音の文字起こし言語に合わせる
        // （DB 内容の表示であり、アプリ設定には依存させない）。
        let lang = mojiroku_core::lang::Lang::from_code(
            detail.transcript.language.as_deref().unwrap_or("ja"),
        );
        let transcript = include_transcript
            .then(|| transcript_with_speaker_names(&detail.transcript, lang, &detail.speakers));

        to_json(&MeetingOut {
            recording_id: detail.recording.id.clone(),
            title: title_of(&detail.recording),
            created_at: detail.recording.created_at.clone(),
            duration_minutes: detail.recording.duration_ms / 60_000,
            language: detail.transcript.language.clone(),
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

/// `--http` 時の設定。
struct HttpConfig {
    /// bind は常に 127.0.0.1（LAN へは露出しない。外部公開は Cloudflare Tunnel の仕事）。
    port: u16,
    /// rmcp の Host ヘッダ検証（DNS rebinding 対策）に追加で許可するホスト名。
    /// 既定は loopback のみなので、Tunnel 経由（Host: mcp-origin.example.com）は
    /// `--allowed-host` で明示しないと弾かれる。
    extra_allowed_hosts: Vec<String>,
    /// 置き換えを見張る自分の実行ファイル。起動時に解決しておく（Linux の `current_exe` は
    /// 差し替え後に `… (deleted)` を返すので、後から引くと比べられない）。
    exe_path: PathBuf,
}

enum Mode {
    /// 既定。MCP クライアントが spawn する。
    Stdio,
    Http(HttpConfig),
    Relay(relay::RelayConfig),
}

struct Cli {
    db_path: PathBuf,
    mode: Mode,
}

/// 受け付ける引数: `--db <path>` / `--http <port>` / `--allowed-host <host>`（繰り返し可）/
/// `--relay <wss URL>` と `--device <ID>`（`--http` とは同時に使えない）。いずれも `--flag=value`
/// 形式も可。未知の引数はエラー（タイポで意図せず stdio モードに落ちて launchd がハングする事故を防ぐ）。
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

    // DB パスの優先順: `--db` 引数 → 環境変数 `MOJIROKU_DB` → 既定 app_data パス。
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

/// macOS の既定: `~/Library/Application Support/com.daichi0812.mojiroku/mojiroku.db`。
fn default_db_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Application Support/com.daichi0812.mojiroku/mojiroku.db")
}

// ============================ HTTP モード（ADR-0025） ============================

/// `Authorization: Bearer <token>` が期待値と一致するか。
fn bearer_token_matches(headers: &axum::http::HeaderMap, expected: &str) -> bool {
    headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|got| constant_time_eq(got.as_bytes(), expected.as_bytes()))
}

/// タイミング攻撃でトークンを先頭から 1 文字ずつ確定されないよう、長さ一致時は
/// 全バイトを必ず比較する（早期 return しない）。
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
    // トークンは `ps` に映る CLI 引数ではなく環境変数で受ける。未設定・短すぎは起動拒否
    // （fail-closed。認証なしで議事録が公開される事故を構成ミスの段階で止める）。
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
                            // 失敗理由（ヘッダ欠落/形式不正/不一致）は区別せず一律 401。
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
        // 開いたままの SSE ストリームがあると graceful shutdown は終わらないので、待つのは少しだけ。
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            std::process::exit(EXIT_EXE_REPLACED);
        });
    };
    axum::serve(listener, app)
        .with_graceful_shutdown(restart)
        .await?;
    // ここに来るのは置き換え検知で止めたときだけ（serve 自体は止まらない）。
    std::process::exit(EXIT_EXE_REPLACED);
}

/// 自分の実行ファイルが置き換わったら戻る（確認しない設定なら戻らない）。呼び出し側は
/// `EXIT_EXE_REPLACED` で抜ける。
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

/// 実行ファイルの置き換えで抜けるときの終了コード（EX_TEMPFAIL）。0 以外なので、launchd の
/// KeepAlive が `true` でも `{SuccessfulExit: false}` でも再起動される。
const EXIT_EXE_REPLACED: i32 = 75;

/// 置き換えの確認間隔。`MOJIROKU_MCP_EXE_CHECK_SECS` で変えられ、`0` で確認しない。
fn exe_check_interval() -> Option<Duration> {
    let secs = std::env::var("MOJIROKU_MCP_EXE_CHECK_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(30);
    (secs > 0).then(|| Duration::from_secs(secs))
}

/// 実行ファイルの同一性。アプリ更新（.app の差し替え）でも `cargo build` の上書きでも変わる。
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

/// 起動時と違うファイルが同じパスに現れたら戻る。差し替えの途中でファイルが無い間は待つ。
/// 起動時に読めなかったときは戻らない（比べる相手が無いので、誤って再起動させない）。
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
    // ログは必ず stderr（stdio モードの stdout は JSON-RPC 専用）。ANSI 無効でログファイル可読に。
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();
    // panic も stderr へ（既定でも stderr だが、stdout 汚染を確実に避けるため明示）。
    std::panic::set_hook(Box::new(|info| {
        eprintln!("[mojiroku-mcp] panic: {info}");
    }));

    let cli = parse_cli()?;
    tracing::info!("opening db (read-only): {}", cli.db_path.display());
    // open_readonly は本バイナリの `SCHEMA_VERSION` より**新しい** DB を拒否する（未来スキーマガード）。
    // **MCP は本体と同じ core からビルドして同時に配布する**（リリース順序が load-bearing）。
    // core の `get_recording_detail` は `stale`（column_exists）/`active_job`（table_exists）を
    // ガード付きで読むので、新しい core は未 migrate の旧 DB も安全に読める。
    let store = Arc::new(StoreSlot::new(cli.db_path.clone()));
    if let Err(e) = store.get() {
        // stdio はクライアントが起動のたびに spawn するので、従来通り起動失敗として見せる。
        // HTTP と中継は launchd 常駐なので落とさない（落とすと再起動を繰り返し、claude.ai には
        // 理由の無い 502 しか見えない）。ツール呼び出しが同じ理由を返す。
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
