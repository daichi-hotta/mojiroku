//! Launch the real server and exercise stdio and streamable HTTP.
//!
//! Catch client protocol regressions when upgrading rmcp.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[cfg(unix)]
use mojiroku_core::app_data;
use mojiroku_core::store::SqliteStore;
use mojiroku_core::{ActionItem, Recording, Segment, SourceType, Speaker, Summary, Transcript};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::{
    self,
    handshake::server::{ErrorResponse, Request, Response},
    protocol::{frame::coding::CloseCode, CloseFrame},
    Message, WebSocket,
};

const BIN: &str = env!("CARGO_BIN_EXE_mojiroku-mcp");
/// Meet the HTTP minimum token length of 32 characters.
const TOKEN: &str = "smoke-test-token-0123456789abcdef";
/// Simulate Claude Desktop and Claude Code.
const PROTOCOL: &str = "2025-06-18";
const REC_ID: &str = "rec-smoke";
const TIMEOUT: Duration = Duration::from_secs(30);

/// Stop child processes even on panic.
struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn fixture_db(dir: &Path) -> PathBuf {
    let path = dir.join("mojiroku.db");
    let store = SqliteStore::open(&path).expect("open fixture db");
    let rec = Recording {
        id: REC_ID.into(),
        source_type: SourceType::File,
        title: Some("予算会議".into()),
        duration_ms: 180_000,
        sample_rate: 16_000,
        created_at: "2026-10-01T10:00:00Z".into(),
    };
    let segment = |idx: u32, text: &str, speaker: &str| Segment {
        idx,
        start_ms: u64::from(idx) * 4_000,
        end_ms: u64::from(idx + 1) * 4_000,
        text: text.into(),
        speaker_id: Some(speaker.into()),
    };
    let transcript = Transcript {
        language: Some("ja".into()),
        segments: vec![
            segment(0, "来期の予算を確認します", "S1"),
            segment(1, "MVP の範囲は据え置きです", "S2"),
            segment(2, "承知しました", "S2"),
            // An ID absent from speakers keeps its default label.
            segment(3, "次回は来週です", "S9"),
        ],
    };
    let speakers = [
        Speaker {
            id: "S1".into(),
            label: "S1".into(),
            display_name: Some("田中".into()),
        },
        Speaker {
            id: "S2".into(),
            label: "鈴木さん（仮）".into(),
            display_name: None,
        },
    ];
    store
        .save_recording(&rec, &transcript, &speakers)
        .expect("save recording");
    store
        .save_summary(
            REC_ID,
            &Summary {
                template_id: "standard".into(),
                content: "予算は据え置き。".into(),
                action_items: ["見積もりを更新", "会議室を予約", "議事録を送る"]
                    .map(|text| ActionItem {
                        text: text.into(),
                        assignee: Some("田中".into()),
                        due: None,
                        done: false,
                    })
                    .to_vec(),
                stale: false,
            },
        )
        .expect("save summary");
    store
        .set_action_item_done(REC_ID, "standard", 1, "会議室を予約", true)
        .expect("tick a to-do");
    path
}

/// Read on a separate thread so missing responses can time out.
fn line_reader(r: impl Read + Send + 'static) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(r).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL,
        "capabilities": {},
        "clientInfo": { "name": "mojiroku-mcp-smoke", "version": "0" },
    })
}

/// Decode the JSON text from tools/call.
fn tool_json(resp: &Value) -> Value {
    assert_ne!(resp["result"]["isError"], json!(true), "tool error: {resp}");
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text content: {resp}"));
    serde_json::from_str(text).expect("tool output is JSON")
}

/// Exercise tools on an initialized session.
fn exercise_tools(call: &mut dyn FnMut(&str, Value) -> Value) {
    let list = call("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools array");
    let mut names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "get_meeting",
            "get_series_digest",
            "list_open_todos",
            "list_recent_meetings",
            "search_meetings"
        ]
    );
    let search = tools
        .iter()
        .find(|t| t["name"] == "search_meetings")
        .unwrap();
    assert_eq!(search["inputSchema"]["required"], json!(["query"]));

    // Whitespace separates OR terms so one match suffices.
    let hits = tool_json(&call(
        "tools/call",
        json!({ "name": "search_meetings", "arguments": { "query": "来期の予算 存在しない語" } }),
    ));
    assert_eq!(hits[0]["recording_id"], REC_ID, "{hits}");

    let recent = tool_json(&call(
        "tools/call",
        json!({ "name": "list_recent_meetings", "arguments": {} }),
    ));
    assert_eq!(recent[0]["recording_id"], REC_ID, "{recent}");
    assert_eq!(recent[0]["duration_minutes"], 3);

    let meeting = tool_json(&call(
        "tools/call",
        json!({
            "name": "get_meeting",
            "arguments": { "recording_id": REC_ID, "include_transcript": true },
        }),
    ));
    assert_eq!(meeting["speakers"][0]["name"], "田中", "{meeting}");
    let items = &meeting["summaries"][0]["action_items"];
    assert_eq!(items[0]["text"], "見積もりを更新");
    assert_eq!(items[0]["done"], false);
    assert_eq!(items[1]["done"], true, "{meeting}");
    let transcript = meeting["transcript"].as_str().expect("transcript");
    assert!(
        transcript.contains("MVP の範囲は据え置きです"),
        "{transcript}"
    );

    // Omit completed room bookings, even with a limit.
    let open = tool_json(&call(
        "tools/call",
        json!({ "name": "list_open_todos", "arguments": { "limit": 1 } }),
    ));
    assert_eq!(open["total"], 2, "{open}");
    assert_eq!(open["todos"].as_array().unwrap().len(), 1);
    assert_eq!(open["todos"][0]["text"], "見積もりを更新");
    assert_eq!(open["todos"][0]["recording_id"], REC_ID);
    assert_eq!(open["todos"][0]["title"], "予算会議");

    // Return a JSON-RPC error for missing IDs.
    let missing = call(
        "tools/call",
        json!({ "name": "get_meeting", "arguments": { "recording_id": "nope" } }),
    );
    let message = missing["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("not found"), "{missing}");
}

/// Without --db the server finds the history under the old bundle ID, and keeps answering when the
/// app moves the folder in the meantime (ADR-0079).
// Nothing moves on Windows: no version there had the old bundle ID.
#[cfg(unix)]
#[test]
fn default_database_before_and_after_the_move() {
    let home = tempfile::tempdir().unwrap();
    let support = app_data::application_support(home.path());
    let old = support.join(app_data::OLD_BUNDLE_ID);
    std::fs::create_dir_all(&old).unwrap();
    fixture_db(&old);
    let total = |call: &mut dyn FnMut(&str, Value) -> Value| {
        tool_json(&call(
            "tools/call",
            json!({ "name": "list_open_todos", "arguments": {} }),
        ))["total"]
            .clone()
    };
    let start = || {
        stdio_session_of(
            Command::new(BIN)
                .env("HOME", home.path())
                .env_remove("MOJIROKU_DB"),
        )
    };

    let (_before, mut call) = start();
    assert_eq!(total(&mut call), 2);
    app_data::move_old_data(&support).unwrap();
    assert_eq!(total(&mut call), 2);

    std::fs::remove_file(&old).expect("the link");
    let (_after, mut call) = start();
    assert_eq!(total(&mut call), 2);
}

/// Launch over stdio and initialize.
fn stdio_session(db: &Path) -> (ChildGuard, impl FnMut(&str, Value) -> Value) {
    stdio_session_of(Command::new(BIN).arg("--db").arg(db))
}

fn stdio_session_of(command: &mut Command) -> (ChildGuard, impl FnMut(&str, Value) -> Value) {
    let mut child = ChildGuard(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn mojiroku-mcp"),
    );
    let mut stdin = child.0.stdin.take().unwrap();
    let stdout = line_reader(child.0.stdout.take().unwrap());

    let mut next_id = 0;
    let mut call = move |method: &str, params: Value| -> Value {
        if method.starts_with("notifications/") {
            writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "method": method })).unwrap();
            stdin.flush().unwrap();
            return Value::Null;
        }
        next_id += 1;
        writeln!(stdin, "{}", request(next_id, method, params)).unwrap();
        stdin.flush().unwrap();
        loop {
            let line = stdout
                .recv_timeout(TIMEOUT)
                .unwrap_or_else(|_| panic!("no response to {method}"));
            // Reserve stdout for JSON-RPC. A single log line breaks framing.
            let msg: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("non JSON-RPC line on stdout ({e}): {line}"));
            if msg["id"] == json!(next_id) {
                return msg;
            }
        }
    };

    let init = call("initialize", initialize_params());
    assert_eq!(init["result"]["protocolVersion"], PROTOCOL, "{init}");
    assert!(
        init["result"]["capabilities"]["tools"].is_object(),
        "{init}"
    );
    assert!(init["result"]["instructions"]
        .as_str()
        .is_some_and(|s| s.contains("search_meetings")));
    call("notifications/initialized", Value::Null);
    (child, call)
}

#[test]
fn stdio_serves_tools() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let (_child, mut call) = stdio_session(&db);
    exercise_tools(&mut call);
}

fn meeting_transcript(call: &mut impl FnMut(&str, Value) -> Value) -> String {
    let meeting = tool_json(&call(
        "tools/call",
        json!({
            "name": "get_meeting",
            "arguments": { "recording_id": REC_ID, "include_transcript": true },
        }),
    ));
    meeting["transcript"]
        .as_str()
        .expect("transcript")
        .to_string()
}

/// Speaker corrections must reach MCP clients.
#[test]
fn get_meeting_transcript_shows_corrected_speaker_names() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let (_child, mut call) = stdio_session(&db);

    assert_eq!(
        meeting_transcript(&mut call),
        "田中: 来期の予算を確認します\n\
         鈴木さん（仮）: MVP の範囲は据え置きです\n\
         鈴木さん（仮）: 承知しました\n\
         話者9: 次回は来週です\n"
    );

    let store = SqliteStore::open(&db).expect("open db");
    let change = store
        .set_segment_speaker(REC_ID, 1, Some("S1"))
        .expect("move line");
    assert!(change.changed);

    assert_eq!(
        meeting_transcript(&mut call),
        "田中: 来期の予算を確認します\n\
         田中: MVP の範囲は据え置きです\n\
         鈴木さん（仮）: 承知しました\n\
         話者9: 次回は来週です\n"
    );
}

/// Group meetings whose titles differ only by date or occurrence number.
#[test]
fn a_series_is_read_from_any_of_its_meetings() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let store = SqliteStore::open(&db).expect("open db");
    for (id, title, created_at, decision) in [
        (
            "week-1",
            "週次定例 12/3(水)",
            "2026-12-03T10:00:00Z",
            "色は青",
        ),
        (
            "week-2",
            "週次定例 12/10(水)",
            "2026-12-10T10:00:00Z",
            "色は緑",
        ),
    ] {
        let rec = Recording {
            id: id.into(),
            source_type: SourceType::File,
            title: Some(title.into()),
            duration_ms: 60_000,
            sample_rate: 16_000,
            created_at: created_at.into(),
        };
        store
            .save_recording(&rec, &Transcript::default(), &[])
            .expect("save recording");
        let todo = |text: &str| ActionItem {
            text: format!("{text} {id}"),
            assignee: None,
            due: Some("金曜".into()),
            done: false,
        };
        store
            .save_summary(
                id,
                &Summary {
                    template_id: "minutes".into(),
                    content: format!("# 決まったこと\n- {decision}\n"),
                    action_items: vec![todo("連絡する"), todo("片づける")],
                    stale: false,
                },
            )
            .expect("save minutes");
        store
            .set_action_item_done(id, "minutes", 1, &format!("片づける {id}"), true)
            .expect("tick a to-do");
    }

    let (_child, mut call) = stdio_session(&db);
    let mut digest = |id: &str| {
        call(
            "tools/call",
            json!({ "name": "get_series_digest", "arguments": { "recording_id": id } }),
        )
    };
    let series = tool_json(&digest("week-1"));
    let meeting = |id: &str, title: &str, created_at: &str, decision: &str| {
        json!({
            "recording_id": id,
            "title": title,
            "created_at": created_at,
            "decisions": [decision],
            "open_todos": [{ "text": format!("連絡する {id}"), "assignee": null, "due": "金曜" }],
        })
    };
    assert_eq!(
        series,
        json!({
            "total": 2,
            "meetings": [
                meeting("week-2", "週次定例 12/10(水)", "2026-12-10T10:00:00Z", "色は緑"),
                meeting("week-1", "週次定例 12/3(水)", "2026-12-03T10:00:00Z", "色は青"),
            ],
        })
    );
    assert_eq!(tool_json(&digest("week-2")), series);
    assert_eq!(
        tool_json(&digest(REC_ID)),
        json!({ "total": 0, "meetings": [] })
    );
    let missing = digest("nope");
    let message = missing["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("not found"), "{missing}");
}

/// Handle SSE data lines and plain JSON.
fn rpc_body(body: &str, id: u64) -> Value {
    body.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .chain(std::iter::once(body))
        .filter_map(|s| serde_json::from_str::<Value>(s.trim()).ok())
        .find(|m| m["id"] == json!(id))
        .unwrap_or_else(|| panic!("no response for id {id}: {body}"))
}

/// Start with --http 0 and read the assigned port from logs.
fn spawn_http(
    bin: &Path,
    db: &Path,
    allowed_host: &str,
    envs: &[(&str, &str)],
) -> (ChildGuard, String) {
    let mut attempts = 0;
    let mut child = loop {
        let spawned = Command::new(bin)
            .arg("--db")
            .arg(db)
            .args(["--http", "0", "--allowed-host", allowed_host])
            .env("MOJIROKU_MCP_TOKEN", TOKEN)
            .envs(envs.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        match spawned {
            Ok(child) => break ChildGuard(child),
            // A concurrent fork may briefly retain a writable descriptor for a copied executable.
            // Retry Linux ETXTBSY (26).
            Err(e) if e.raw_os_error() == Some(26) && attempts < 50 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => panic!("spawn mojiroku-mcp --http: {e}"),
        }
    };
    let stderr = line_reader(child.0.stderr.take().unwrap());
    let url = loop {
        let line = stderr.recv_timeout(TIMEOUT).expect("server did not start");
        if let Some(i) = line.find("http://127.0.0.1:") {
            break line[i..].trim().to_string();
        }
    };
    // Drain remaining logs so a full pipe cannot stall the server.
    std::thread::spawn(move || while stderr.recv().is_ok() {});
    (child, url)
}

/// Send one POST and return its status, session header and body.
fn post(
    url: &str,
    host: &str,
    token: &str,
    session: Option<&str>,
    body: &Value,
) -> (u16, Option<String>, String) {
    let agent = ureq::AgentBuilder::new().timeout(TIMEOUT).build();
    let mut req = agent
        .post(url)
        .set("Host", host)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", "application/json")
        .set("Accept", "application/json, text/event-stream");
    if let Some(session) = session {
        req = req
            .set("Mcp-Session-Id", session)
            .set("MCP-Protocol-Version", PROTOCOL);
    }
    match req.send_string(&body.to_string()) {
        Ok(r) | Err(ureq::Error::Status(_, r)) => (
            r.status(),
            r.header("Mcp-Session-Id").map(str::to_owned),
            r.into_string().unwrap_or_default(),
        ),
        Err(e) => panic!("transport error: {e}"),
    }
}

/// Send initialize and initialized.
fn open_session(url: &str, host: &str) -> String {
    let (status, session, body) = post(
        url,
        host,
        TOKEN,
        None,
        &request(1, "initialize", initialize_params()),
    );
    assert_eq!(status, 200, "{body}");
    assert_eq!(rpc_body(&body, 1)["result"]["protocolVersion"], PROTOCOL);
    let session = session.expect("Mcp-Session-Id header");
    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let (status, _, body) = post(url, host, TOKEN, Some(&session), &initialized);
    assert_eq!(status, 202, "{body}");
    session
}

#[test]
fn http_checks_bearer_and_host_then_serves_tools() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let tunnel_host = "mcp-origin.example.com";
    let (_child, url) = spawn_http(Path::new(BIN), &db, tunnel_host, &[]);

    let init = request(1, "initialize", initialize_params());
    // Reject invalid tokens with 401 before rmcp.
    let (status, _, _) = post(
        &url,
        tunnel_host,
        "wrong-token-0123456789abcdef0123",
        None,
        &init,
    );
    assert_eq!(status, 401);
    // Reject hosts outside --allowed-host.
    let (status, _, _) = post(&url, "attacker.example.com", TOKEN, None, &init);
    assert_eq!(status, 403);

    // Run a session with the same Host as the tunnel.
    let session = open_session(&url, tunnel_host);
    let mut next_id = 1;
    exercise_tools(&mut |method, params| {
        next_id += 1;
        let req = request(next_id, method, params);
        let (status, _, body) = post(&url, tunnel_host, TOKEN, Some(&session), &req);
        assert_eq!(status, 200, "{body}");
        rpc_body(&body, next_id)
    });
}

fn set_user_version(db: &Path, version: i64) {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.pragma_update(None, "user_version", version).unwrap();
}

fn user_version(db: &Path) -> i64 {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

/// Keep HTTP available to explain newer database schemas.
#[test]
fn http_explains_a_newer_database_and_recovers() {
    check_newer_database(true);
}

/// Report the same error after an upgrade on an open connection.
#[test]
fn http_explains_a_database_that_moved_on_while_running() {
    check_newer_database(false);
}

fn check_newer_database(newer_at_start: bool) {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let supported = user_version(&db);
    if newer_at_start {
        set_user_version(&db, supported + 1);
    }

    let host = "mcp-origin.example.com";
    let (_child, url) = spawn_http(Path::new(BIN), &db, host, &[]);
    let session = open_session(&url, host);
    let list = |id: u64| {
        let req = request(
            id,
            "tools/call",
            json!({ "name": "list_recent_meetings", "arguments": {} }),
        );
        let (status, _, body) = post(&url, host, TOKEN, Some(&session), &req);
        assert_eq!(status, 200, "{body}");
        rpc_body(&body, id)
    };

    if !newer_at_start {
        // Simulate a database upgrade after a successful read.
        let recent = tool_json(&list(10));
        assert_eq!(recent[0]["recording_id"], REC_ID, "{recent}");
        set_user_version(&db, supported + 1);
    }

    let failed = list(2);
    let message = failed["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("newer than supported"), "{failed}");
    assert!(message.contains("bundled"), "{failed}");
    assert!(
        !message.contains(&*dir.path().to_string_lossy()),
        "path leaked: {failed}"
    );

    set_user_version(&db, supported);
    let recent = tool_json(&list(3));
    assert_eq!(recent[0]["recording_id"], REC_ID, "{recent}");
}

/// Detect executable replacement during app updates or rebuilds.
// Windows does not let anyone replace a program that runs.
#[cfg(unix)]
#[test]
fn http_exits_when_its_executable_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let exe = dir.path().join("mojiroku-mcp");
    std::fs::copy(BIN, &exe).unwrap();

    let (mut child, _url) = spawn_http(
        &exe,
        &db,
        "localhost",
        &[("MOJIROKU_MCP_EXE_CHECK_SECS", "1")],
    );
    // Stay running until replacement.
    std::thread::sleep(Duration::from_millis(2_500));
    assert!(
        child.0.try_wait().unwrap().is_none(),
        "exited before the replacement"
    );

    // Write another file and rename it like an app update.
    let staged = dir.path().join("mojiroku-mcp.new");
    std::fs::copy(BIN, &staged).unwrap();
    std::fs::rename(&staged, &exe).unwrap();

    let deadline = std::time::Instant::now() + TIMEOUT;
    let status = loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "did not exit after the replacement"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(status.code(), Some(75), "{status:?}");
}

/// Stand in for workers/mcp-gateway.
fn accept_mac(
    listener: &std::net::TcpListener,
) -> (WebSocket<std::net::TcpStream>, Vec<(String, String)>) {
    listener.set_nonblocking(true).unwrap();
    let deadline = std::time::Instant::now() + TIMEOUT;
    let stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("the Mac did not connect: {e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut headers = Vec::new();
    #[allow(clippy::result_large_err)] // the signature is tungstenite's
    let check = |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
        assert_eq!(req.uri().path(), "/relay/connect");
        for (name, value) in req.headers() {
            headers.push((name.to_string(), value.to_str().unwrap().to_owned()));
        }
        Ok(res)
    };
    let socket = tungstenite::accept_hdr(stream, check).expect("WebSocket handshake");
    (socket, headers)
}

fn relay_request(id: &str, headers: Value, body: &Value) -> Message {
    let mut all = json!({
        "accept": "application/json, text/event-stream",
        "content-type": "application/json",
    });
    all.as_object_mut()
        .unwrap()
        .extend(headers.as_object().unwrap().clone());
    Message::text(
        json!({
            "type": "request", "id": id, "method": "POST", "path": "/mcp",
            "headers": all, "body": body.to_string(),
        })
        .to_string(),
    )
}

/// Read the next response, skipping pings.
fn relay_response(socket: &mut WebSocket<std::net::TcpStream>) -> Value {
    loop {
        if let Message::Text(text) = socket.read().expect("answer from the Mac") {
            if text.as_str() != "ping" {
                return serde_json::from_str(&text).expect("the answer is JSON");
            }
        }
    }
}

/// Relay mode connects outbound and responds per request.
#[test]
fn relay_dials_out_serves_tools_and_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("ws://{}/relay/connect", listener.local_addr().unwrap());
    let mut child = ChildGuard(
        Command::new(BIN)
            .arg("--db")
            .arg(&db)
            .args(["--relay", &url, "--device", "test-mac"])
            .env("MOJIROKU_RELAY_SECRET", TOKEN)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mojiroku-mcp --relay"),
    );
    let mut stderr = child.0.stderr.take().unwrap();
    let log = std::thread::spawn(move || {
        let mut log = String::new();
        let _ = stderr.read_to_string(&mut log);
        log
    });

    let (mut socket, headers) = accept_mac(&listener);
    let has = |name: &str, value: &str| headers.iter().any(|(n, v)| n == name && v == value);
    assert!(has("authorization", &format!("Bearer {TOKEN}")));
    assert!(has("mojiroku-device", "test-mac"));
    assert!(has("mojiroku-relay-version", "1"));

    // Ignore non-request messages without disconnecting.
    socket.send(Message::text("pong")).unwrap();
    socket.send(Message::text("not json")).unwrap();

    let init = request(1, "initialize", initialize_params());
    socket.send(relay_request("r1", json!({}), &init)).unwrap();
    let response = relay_response(&mut socket);
    assert_eq!(response["type"], "response");
    assert_eq!(response["id"], "r1");
    assert_eq!(response["status"], 200, "{response}");
    assert_eq!(response["headers"]["content-type"], "application/json");
    // Avoid session state across Mac restarts.
    assert!(
        response["headers"]["mcp-session-id"].is_null(),
        "{response}"
    );
    let body: Value = serde_json::from_str(response["body"].as_str().unwrap()).unwrap();
    assert_eq!(body["result"]["protocolVersion"], PROTOCOL, "{body}");

    // Disconnect server-side and let the Mac reconnect.
    socket
        .close(Some(CloseFrame {
            code: CloseCode::Restart,
            reason: "".into(),
        }))
        .unwrap();
    while socket.read().is_ok() {}
    let (mut socket, _) = accept_mac(&listener);
    let mut next_id = 1;
    exercise_tools(&mut |method, params| {
        next_id += 1;
        let req = request(next_id, method, params);
        let headers = json!({ "mcp-protocol-version": PROTOCOL });
        socket
            .send(relay_request(&next_id.to_string(), headers, &req))
            .unwrap();
        let response = relay_response(&mut socket);
        assert_eq!(response["id"], next_id.to_string());
        assert_eq!(response["status"], 200, "{response}");
        serde_json::from_str(response["body"].as_str().unwrap()).unwrap()
    });

    // Handle meeting titles or people supplied as IDs.
    let unknown = request(
        99,
        "tools/call",
        json!({ "name": "get_meeting", "arguments": { "recording_id": "田中さんとの面談" } }),
    );
    socket
        .send(relay_request("99", json!({}), &unknown))
        .unwrap();
    let response = relay_response(&mut socket);
    assert!(
        response["body"].as_str().unwrap().contains("not found"),
        "{response}"
    );

    // Keep meeting data and secrets out of logs.
    drop(child);
    // Exclude the database path. Random temporary names can contain MVP.
    let log = log.join().unwrap().replace(db.to_str().unwrap(), "");
    assert!(log.contains("connected to the relay"), "{log}");
    for private in ["予算", "MVP", "田中", TOKEN] {
        assert!(!log.contains(private), "{private} is in the log: {log}");
    }
}

/// Report configuration errors before connecting.
#[test]
fn relay_refuses_a_bad_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let db = fixture_db(dir.path());
    let url = "wss://relay.example.com/relay/connect";
    let cases: [(&[&str], &str, &str); 8] = [
        (&["--relay", url, "--device", "a"], "short", ">= 32 chars"),
        (
            &["--relay", url, "--device", "a"],
            &format!("{TOKEN}\n"),
            "line break",
        ),
        (&["--relay", url, "--device", ""], TOKEN, "printable ASCII"),
        (
            &["--relay", url, "--device", "机のMac"],
            TOKEN,
            "printable ASCII",
        ),
        (&["--relay", url], TOKEN, "used together"),
        (&["--device", "a"], TOKEN, "used together"),
        (
            &["--relay", "ws://relay.example.com/", "--device", "a"],
            TOKEN,
            "wss://",
        ),
        (
            &["--relay", url, "--device", "a", "--http", "0"],
            TOKEN,
            "cannot be used together",
        ),
    ];
    for (args, secret, message) in cases {
        let out = Command::new(BIN)
            .arg("--db")
            .arg(&db)
            .args(args)
            .env("MOJIROKU_RELAY_SECRET", secret)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?}");
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
}
