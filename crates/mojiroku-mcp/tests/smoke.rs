//! 実バイナリを起動して stdio / streamable HTTP / 中継の各経路を通すスモークテスト。
//!
//! rmcp を上げたときに、MCP クライアント（Claude Desktop / Claude Code / claude.ai）から
//! 見た振る舞い（initialize → tools/list → tools/call、HTTP の Bearer 検証と Host 検証）が
//! 変わっていないことを確かめる。DB は一時ディレクトリに作るので実データには触れない。

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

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
/// `--http` の起動条件（32 文字以上）を満たす固定トークン。
const TOKEN: &str = "smoke-test-token-0123456789abcdef";
/// Claude Desktop / Claude Code が送ってくる版。サーバーはこれをそのまま返すべき。
const PROTOCOL: &str = "2025-06-18";
const REC_ID: &str = "rec-smoke";
const TIMEOUT: Duration = Duration::from_secs(30);

/// テスト終了時（panic 含む）に子プロセスを必ず止める。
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
            // speakers に行の無い id。既定ラベルのまま出る。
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

/// 読み取りを別スレッドに逃がし、応答が来ないときにテストが固まらないようにする。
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

/// tools/call の結果（JSON 文字列のテキストコンテンツ 1 個）を取り出す。
fn tool_json(resp: &Value) -> Value {
    assert_ne!(resp["result"]["isError"], json!(true), "tool error: {resp}");
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("no text content: {resp}"));
    serde_json::from_str(text).expect("tool output is JSON")
}

/// initialize 済みのセッションで、5 ツールの一覧と呼び出し結果を確かめる。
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

    // 空白区切りは OR 検索（片方がヒットしなくても結果は出る）。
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

    // 済みの「会議室を予約」は出ない。limit で切っても total は全部の件数。
    let open = tool_json(&call(
        "tools/call",
        json!({ "name": "list_open_todos", "arguments": { "limit": 1 } }),
    ));
    assert_eq!(open["total"], 2, "{open}");
    assert_eq!(open["todos"].as_array().unwrap().len(), 1);
    assert_eq!(open["todos"][0]["text"], "見積もりを更新");
    assert_eq!(open["todos"][0]["recording_id"], REC_ID);
    assert_eq!(open["todos"][0]["title"], "予算会議");

    // 存在しない id は JSON-RPC エラーとして返る（ツール結果の isError ではない）。
    let missing = call(
        "tools/call",
        json!({ "name": "get_meeting", "arguments": { "recording_id": "nope" } }),
    );
    let message = missing["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("not found"), "{missing}");
}

/// stdio で起動して initialize まで済ませ、子プロセスと 1 リクエストずつ送る関数を返す。
fn stdio_session(db: &Path) -> (ChildGuard, impl FnMut(&str, Value) -> Value) {
    let mut child = ChildGuard(
        Command::new(BIN)
            .arg("--db")
            .arg(db)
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
            // stdout は JSON-RPC 専用。ログが 1 行でも混ざればここで落ちる。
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

/// 1 行の話者を訂正すると、MCP クライアントが読む文字起こしのその行だけが新しい話者の名前になる。
/// 名前は表示名、無ければ保存ラベル。speakers に無い id は既定ラベル（Issue #291）。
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

/// 題名が日付や回数だけ違う会議は 1 つのシリーズ。どの 1 件を渡しても、決まったことと残りの
/// やることが会議ごとに返る（#38）。仲間のいない会議は total 0、無い id はエラー。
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

/// SSE 応答（`data: {...}` 行）か素の JSON 応答から、指定 id の JSON-RPC 応答を取り出す。
fn rpc_body(body: &str, id: u64) -> Value {
    body.lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .chain(std::iter::once(body))
        .filter_map(|s| serde_json::from_str::<Value>(s.trim()).ok())
        .find(|m| m["id"] == json!(id))
        .unwrap_or_else(|| panic!("no response for id {id}: {body}"))
}

/// `--http 0` で起動し、待ち受けログから実際の URL を拾う。stderr は最後まで読み続ける。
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
            // 直前にコピーした実行ファイルは、並行するテストが fork した子にまだ書き込み用の
            // 記述子を握られていることがあり、exec が ETXTBSY（Linux の 26）で失敗する。少し待てば消える。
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
    // 残りのログも読み続ける（パイプが詰まってサーバーが止まらないように）。
    std::thread::spawn(move || while stderr.recv().is_ok() {});
    (child, url)
}

/// 1 回の POST。戻り値は (status, Mcp-Session-Id, body)。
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

/// initialize と initialized を通し、セッション ID を返す。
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
    // トークン不一致は rmcp に届く前に一律 401。
    let (status, _, _) = post(
        &url,
        tunnel_host,
        "wrong-token-0123456789abcdef0123",
        None,
        &init,
    );
    assert_eq!(status, 401);
    // --allowed-host に無い Host は rmcp の DNS rebinding 対策で弾かれる。
    let (status, _, _) = post(&url, "attacker.example.com", TOKEN, None, &init);
    assert_eq!(status, 403);

    // Tunnel 経由と同じ Host で 1 セッションを通す。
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

/// アプリが新しいスキーマへ進んだ DB でも HTTP サーバーは落ちずに待ち受け、ツールが理由を返す。
/// DB 側が読める版に戻れば、再起動なしで次の呼び出しから使える（Issue #198）。
#[test]
fn http_explains_a_newer_database_and_recovers() {
    check_newer_database(true);
}

/// 一度開けた後でアプリが DB を進めた場合も、同じ理由を返す（古いコードで新しいスキーマを読まない）。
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
        // 開けて使えた後で、アプリが DB を進める。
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

/// 同じパスの実行ファイルが置き換わると（アプリ更新・再ビルド）、launchd が新しいビルドを
/// 起動できるよう終了コード 75 で抜ける。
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
    // 置き換え前は動き続ける。
    std::thread::sleep(Duration::from_millis(2_500));
    assert!(
        child.0.try_wait().unwrap().is_none(),
        "exited before the replacement"
    );

    // アプリ更新と同じく、別ファイルを書いてから rename で差し替える。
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

/// 中継（workers/mcp-gateway）の代わり。Mac からの接続を 1 本受け、接続時のヘッダも返す。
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

/// 次の応答を読む（ping は読み飛ばす）。
fn relay_response(socket: &mut WebSocket<std::net::TcpStream>) -> Value {
    loop {
        if let Message::Text(text) = socket.read().expect("answer from the Mac") {
            if text.as_str() != "ping" {
                return serde_json::from_str(&text).expect("the answer is JSON");
            }
        }
    }
}

/// 中継モードは待ち受けをせずに自分からつなぎ、1 要求に 1 つの JSON で答え、切られたらつなぎ直す。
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

    // 要求でないものを受けても切れない。
    socket.send(Message::text("pong")).unwrap();
    socket.send(Message::text("not json")).unwrap();

    let init = request(1, "initialize", initialize_params());
    socket.send(relay_request("r1", json!({}), &init)).unwrap();
    let response = relay_response(&mut socket);
    assert_eq!(response["type"], "response");
    assert_eq!(response["id"], "r1");
    assert_eq!(response["status"], 200, "{response}");
    assert_eq!(response["headers"]["content-type"], "application/json");
    // セッションは作らない（中継の先で Mac が再起動しても、続きの呼び出しがそのまま通る）。
    assert!(
        response["headers"]["mcp-session-id"].is_null(),
        "{response}"
    );
    let body: Value = serde_json::from_str(response["body"].as_str().unwrap()).unwrap();
    assert_eq!(body["result"]["protocolVersion"], PROTOCOL, "{body}");

    // サーバー側から切る。Mac はつなぎ直し、initialize なしで続きに答える。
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

    // Claude が会議名や人名を ID として渡しても、ログには残らない。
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

    // 会議の中身も秘密もログに出さない。
    drop(child);
    // DB のパスは除く。一時フォルダの名前は乱数なので、たまたま「MVP」を含むことがある。
    let log = log.join().unwrap().replace(db.to_str().unwrap(), "");
    assert!(log.contains("connected to the relay"), "{log}");
    for private in ["予算", "MVP", "田中", TOKEN] {
        assert!(!log.contains(private), "{private} is in the log: {log}");
    }
}

/// 設定の間違いは、つなぎに行く前に起動失敗として見せる。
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
