//! Shared OAuth support for Notion, Slack and Google Calendar.
//!
//! ADR-0019 uses a temporary TcpListener on 127.0.0.1
//!   for one redirect, like gcloud and gh. It closes after consent.
//! Use S256 PKCE for public clients. Generate verifier and state from
//!   UUID v4 bytes to avoid a direct getrandom dependency.
//! Exchange tokens with blocking ureq as in core.
//!   Commands must use spawn_blocking to keep the UI responsive.
//!
//! Provider client IDs are public and can ship as constants.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use base64::Engine;
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

// Provider constants

/// Base URL of the OAuth broker Worker on mojiroku.com.
const WORKER_BASE: &str = "https://mojiroku.com";

/// Candidate ports for Worker redirects. Keep in sync with its allowlist.
const BROKER_REDIRECT_PORTS: &[u16] = &[8765, 8766, 8767];

/// Maximum wait for consent.
const REDIRECT_TIMEOUT: Duration = Duration::from_secs(300);

// PKCE and randomness

fn b64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// URL-safe PKCE verifier (43 to 128 characters).
fn gen_verifier() -> String {
    let mut bytes = Vec::with_capacity(32);
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    b64url(&bytes)
}

/// Base64url-encode the SHA-256 digest for S256.
fn challenge_of(verifier: &str) -> String {
    let mut h = Sha256::new();
    h.update(verifier.as_bytes());
    b64url(&h.finalize())
}

/// Opaque CSRF state.
fn gen_state() -> String {
    b64url(uuid::Uuid::new_v4().as_bytes())
}

// ── loopback listener ──────────────────────────────────────────────────────

/// Bind a loopback listener. An empty port list allows an ephemeral port.
fn bind_loopback(ports: &[u16]) -> Result<(TcpListener, u16), String> {
    if ports.is_empty() {
        let l = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("loopback bind: {e}"))?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        return Ok((l, port));
    }
    for &p in ports {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", p)) {
            return Ok((l, p));
        }
    }
    Err(format!(
        "loopback の固定ポート {ports:?} がすべて使用中です。一度閉じて再試行してください。"
    ))
}

/// Use identical redirect URIs for authorization and token exchange.
fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// Open the system browser from the blocking thread.
fn open_browser(app: &AppHandle, url: &str) -> Result<(), String> {
    if let Err(e) = app.opener().open_url(url.to_string(), None::<&str>) {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e2| format!("ブラウザを開けませんでした（opener: {e} / open: {e2}）"))?;
    }
    Ok(())
}

/// How to handle one loopback request.
#[derive(Debug, PartialEq)]
enum RedirectOutcome {
    /// Ignore unrelated requests such as favicons and mismatched state. Serve a neutral page.
    Ignore,
    /// Show the completion page and return the query parameters.
    Done,
}

/// Require matching state and a recognized result or error.
fn redirect_outcome(params: &HashMap<String, String>, expected_state: &str) -> RedirectOutcome {
    if params.get("state").map(String::as_str) != Some(expected_state) {
        return RedirectOutcome::Ignore;
    }
    if ["code", "webhook", "notion", "error"]
        .iter()
        .any(|key| params.contains_key(*key))
    {
        RedirectOutcome::Done
    } else {
        RedirectOutcome::Ignore
    }
}

/// Wait for one matching redirect and return its query parameters.
fn wait_for_redirect(
    listener: &TcpListener,
    expected_state: &str,
) -> Result<HashMap<String, String>, String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("loopback nonblocking: {e}"))?;
    let deadline = Instant::now() + REDIRECT_TIMEOUT;

    loop {
        // Check the deadline every iteration, even under continuous unrelated traffic.
        if Instant::now() >= deadline {
            return Err("error.oauth.timeout".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                // macOS passes nonblocking mode to accepted streams. Restore blocking reads
                // so the timeout works and WouldBlock cannot discard the redirect.
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                // Read the HTTP request line at the start of the first packet.
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let target = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("");
                let params = parse_query(target);

                let done = redirect_outcome(&params, expected_state) == RedirectOutcome::Done;
                let body = if done {
                    "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\">\
                     <title>mojiroku</title><body style=\"font-family:system-ui;text-align:center;padding:48px;color:#111\">\
                     <h2>連携が完了しました</h2><p>このタブを閉じて mojiroku に戻ってください。</p></body></html>"
                } else {
                    // Ignore unrelated requests and wait for the next connection.
                    "<!doctype html><title>mojiroku</title>"
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();

                if done {
                    return Ok(params);
                }
                // Continue on unrelated requests.
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("loopback accept: {e}")),
        }
    }
}

/// Parse and URL-decode the query string.
fn parse_query(target: &str) -> HashMap<String, String> {
    let query = target.split_once('?').map(|x| x.1).unwrap_or("");
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

// Authorization code flow with PKCE

/// Authorization code and PKCE configuration.
pub struct PkceFlow {
    pub client_id: String,
    /// Optional public client secret for Google Desktop.
    pub client_secret: Option<String>,
    pub auth_endpoint: String,
    pub token_endpoint: String,
    pub scope: String,
    /// Registered ports where required. Google allows ephemeral ports.
    pub redirect_ports: Vec<u16>,
    /// Extra authorization parameters such as Google's access_type=offline.
    pub extra_auth_params: Vec<(String, String)>,
}

/// Collect consent in the browser, receive the redirect and exchange the code for tokens.
pub fn authorize_and_exchange(
    app: &AppHandle,
    flow: &PkceFlow,
) -> Result<serde_json::Value, String> {
    let (listener, port) = bind_loopback(&flow.redirect_ports)?;
    eprintln!("[oauth] loopback 127.0.0.1:{port} で待機 → ブラウザを開きます");
    let redirect = redirect_uri(port);
    let verifier = gen_verifier();
    let challenge = challenge_of(&verifier);
    let state = gen_state();

    // Let the URL crate encode the parameters.
    let mut auth_url =
        url::Url::parse(&flow.auth_endpoint).map_err(|e| format!("authorize URL: {e}"))?;
    {
        let mut q = auth_url.query_pairs_mut();
        q.append_pair("client_id", &flow.client_id);
        q.append_pair("response_type", "code");
        q.append_pair("redirect_uri", &redirect);
        q.append_pair("scope", &flow.scope);
        q.append_pair("state", &state);
        q.append_pair("code_challenge", &challenge);
        q.append_pair("code_challenge_method", "S256");
        for (k, v) in &flow.extra_auth_params {
            q.append_pair(k, v);
        }
    }

    // Request consent in the default browser.
    open_browser(app, auth_url.as_str())?;

    // Wait for a matching state and authorization code.
    let params = wait_for_redirect(&listener, &state)?;
    eprintln!(
        "[oauth] リダイレクト受領: keys={:?}",
        params.keys().collect::<Vec<_>>()
    );
    if params.get("state").map(String::as_str) != Some(state.as_str()) {
        // Check CSRF state again after wait_for_redirect.
        return Err("error.oauth.state_mismatch".into());
    }
    if let Some(err) = params.get("error") {
        let desc = params
            .get("error_description")
            .map(String::as_str)
            .unwrap_or("");
        return Err(format!("error.oauth.denied: {err} {desc}")
            .trim_end()
            .to_string());
    }
    let code = params
        .get("code")
        .cloned()
        .ok_or("リダイレクトに認可コードがありません。")?;

    // Submit the verifier and any Google credentials as form data.
    exchange_code(
        &flow.token_endpoint,
        &flow.client_id,
        &code,
        &verifier,
        &redirect,
        flow.client_secret.as_deref(),
    )
}

/// Exchange the code with a form-encoded POST including the verifier.
fn exchange_code(
    token_endpoint: &str,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect: &str,
    client_secret: Option<&str>,
) -> Result<serde_json::Value, String> {
    let mut pairs: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect),
    ];
    if let Some(secret) = client_secret {
        pairs.push(("client_secret", secret));
    }
    match ureq::post(token_endpoint).send_form(&pairs) {
        Ok(resp) => resp
            .into_json::<serde_json::Value>()
            .map_err(|e| format!("token 応答の JSON 解析に失敗: {e}")),
        // HTTP 400 errors land here. Slack's HTTP 200 with ok=false goes through Ok above.
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(format!("token エンドポイント {code}: {body}"))
        }
        Err(e) => Err(format!("token 交換の通信に失敗: {e}")),
    }
}

// Slack webhook OAuth through the Worker

/// One brokered provider (Slack or Notion).
struct BrokerConfig {
    /// Slug for URLs and OAuth logs.
    slug: &'static str,
    /// Provider name in errors.
    display: &'static str,
    /// Result parameter in the Worker redirect.
    result_key: &'static str,
    /// Full error message for a missing value.
    missing_msg: &'static str,
    /// Destination Keychain key.
    secrets_key: &'static str,
    /// Full success log message.
    success_log: &'static str,
}

/// Start the listener, open the Worker and save the redirected value.
fn connect_via_broker(app: &AppHandle, cfg: &BrokerConfig) -> Result<(), String> {
    // Listen for the Worker redirect. Provider registration is unnecessary here.
    let (listener, port) = bind_loopback(BROKER_REDIRECT_PORTS)?;
    let state = gen_state();
    eprintln!(
        "[oauth/{}] loopback 127.0.0.1:{port} で待機 → ブラウザを開きます",
        cfg.slug
    );

    // Send the port and CSRF state to the Worker start URL.
    let mut start = url::Url::parse(&format!("{WORKER_BASE}/oauth/{}/start", cfg.slug))
        .map_err(|e| format!("start URL: {e}"))?;
    start
        .query_pairs_mut()
        .append_pair("port", &port.to_string())
        .append_pair("state", &state);
    open_browser(app, start.as_str())?;

    // The Worker redirects with a value or error and matching state.
    let params = wait_for_redirect(&listener, &state)?;
    eprintln!(
        "[oauth/{}] リダイレクト受領: keys={:?}",
        cfg.slug,
        params.keys().collect::<Vec<_>>()
    );
    if params.get("state").map(String::as_str) != Some(state.as_str()) {
        // Recheck CSRF state after wait_for_redirect.
        return Err("error.oauth.state_mismatch".into());
    }
    if let Some(err) = params.get("error") {
        return Err(format!("error.oauth.denied: {}: {err}", cfg.display));
    }
    let value = params
        .get(cfg.result_key)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(cfg.missing_msg)?;

    crate::secrets::set(cfg.secrets_key, value)?;
    eprintln!("{}", cfg.success_log);
    Ok(())
}

/// Save the Slack incoming webhook in its existing slot.
pub async fn connect_slack(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        connect_via_broker(
            &app,
            &BrokerConfig {
                slug: "slack",
                display: "Slack",
                result_key: "webhook",
                missing_msg: "Slack の応答に Webhook がありません。",
                secrets_key: crate::secrets::SLACK_WEBHOOK_KEY,
                success_log: "[oauth/slack] Webhook を受領しキーチェーンへ保存しました（連携完了）",
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

// Notion REST OAuth through the Worker

/// Store the Notion access token in the existing notion_token slot.
pub async fn connect_notion(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        connect_via_broker(
            &app,
            &BrokerConfig {
                slug: "notion",
                display: "Notion",
                result_key: "notion",
                missing_msg: "Notion の応答にトークンがありません。",
                secrets_key: crate::secrets::NOTION_TOKEN_KEY,
                success_log:
                    "[oauth/notion] トークンを受領しキーチェーンへ保存しました（連携完了）",
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

// Google Calendar uses direct loopback PKCE

/// Google treats desktop client IDs and secrets as public. Exchange tokens directly with Google.
/// Empty credentials trigger setup guidance.
///
/// To rotate, regenerate the OAuth client secret in Google Cloud Console under APIs & Services >
/// Credentials. Release the new GOOGLE_CLIENT_SECRET, then disable the old secret. Older builds
/// lose new connections but
///    can still use stored refresh tokens.
const GOOGLE_CLIENT_ID: &str =
    "346232126917-hr9l0f8cun26n8e9h53d97hcls2rmff3.apps.googleusercontent.com";
const GOOGLE_CLIENT_SECRET: &str = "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";
/// Request read-only event access.
const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.readonly";

/// Match the GOOGLE_* keys in frontend types.ts.
pub const GOOGLE_ACCESS_KEY: &str = "google_oauth_access";
pub const GOOGLE_REFRESH_KEY: &str = "google_oauth_refresh";
/// Access token expiry in epoch seconds as a string.
pub const GOOGLE_EXPIRY_KEY: &str = "google_token_expiry";

/// Authorize Google and store both tokens in Keychain.
pub async fn connect_google(app: AppHandle) -> Result<(), String> {
    if GOOGLE_CLIENT_ID.is_empty() {
        return Err(
            "Google の Client ID が未設定です（src-tauri/src/oauth.rs の GOOGLE_CLIENT_ID）。"
                .into(),
        );
    }
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let flow = PkceFlow {
            client_id: GOOGLE_CLIENT_ID.to_string(),
            client_secret: (!GOOGLE_CLIENT_SECRET.is_empty()).then(|| GOOGLE_CLIENT_SECRET.to_string()),
            auth_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_endpoint: "https://oauth2.googleapis.com/token".to_string(),
            scope: GOOGLE_SCOPE.to_string(),
            redirect_ports: Vec::new(), // Google accepts any loopback port
            extra_auth_params: vec![
                ("access_type".to_string(), "offline".to_string()),
                ("prompt".to_string(), "consent".to_string()),
            ],
        };
        let token = authorize_and_exchange(&app, &flow)?;
        let access = token
            .get("access_token")
            .and_then(|v| v.as_str())
            .ok_or("Google 応答に access_token がありません。")?;
        let refresh = token
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .ok_or("Google 応答に refresh_token がありません（access_type=offline / prompt=consent を確認）。")?;
        let expires_in = token.get("expires_in").and_then(|v| v.as_i64()).unwrap_or(3600);
        store_google_tokens(access, Some(refresh), expires_in)?;
        eprintln!("[oauth/google] トークンを保存しました（連携完了）");
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Return a valid Google token, refreshing 60 seconds before expiry.
pub fn valid_google_access_token() -> Result<String, String> {
    let refresh = crate::secrets::get(GOOGLE_REFRESH_KEY)?
        .filter(|s| !s.trim().is_empty())
        .ok_or("error.calendar.not_connected")?;
    let access = crate::secrets::get(GOOGLE_ACCESS_KEY)?.unwrap_or_default();
    let expiry: i64 = crate::secrets::get(GOOGLE_EXPIRY_KEY)?
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    if !access.is_empty() && chrono::Utc::now().timestamp() < expiry - 60 {
        return Ok(access);
    }
    refresh_google(&refresh)
}

/// Refresh, store and return the access token.
fn refresh_google(refresh_token: &str) -> Result<String, String> {
    let mut pairs: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("client_id", GOOGLE_CLIENT_ID),
        ("refresh_token", refresh_token),
    ];
    if !GOOGLE_CLIENT_SECRET.is_empty() {
        pairs.push(("client_secret", GOOGLE_CLIENT_SECRET));
    }
    let json = match ureq::post("https://oauth2.googleapis.com/token").send_form(&pairs) {
        Ok(r) => r
            .into_json::<serde_json::Value>()
            .map_err(|e| format!("Google refresh 応答の JSON 解析に失敗: {e}"))?,
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            // Includes revoked refresh tokens that require new consent.
            return Err(format!("error.calendar.google_refresh: {code}: {body}"));
        }
        Err(e) => return Err(format!("error.calendar.google_refresh: {e}")),
    };
    let access = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or("Google refresh 応答に access_token がありません。")?;
    let expires_in = json
        .get("expires_in")
        .and_then(|v| v.as_i64())
        .unwrap_or(3600);
    // Usually only the access token and expiry change.
    store_google_tokens(access, None, expires_in)?;
    Ok(access.to_string())
}

/// Save access, optional refresh token and expiry in Keychain.
fn store_google_tokens(access: &str, refresh: Option<&str>, expires_in: i64) -> Result<(), String> {
    crate::secrets::set(GOOGLE_ACCESS_KEY, access)?;
    if let Some(r) = refresh {
        crate::secrets::set(GOOGLE_REFRESH_KEY, r)?;
    }
    let expiry = chrono::Utc::now().timestamp() + expires_in;
    crate::secrets::set(GOOGLE_EXPIRY_KEY, &expiry.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_b64url_sha256_of_verifier() {
        // RFC 7636 Appendix B challenge vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = challenge_of(verifier);
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn verifier_len_is_valid_pkce_range() {
        let v = gen_verifier();
        assert!(
            v.len() >= 43 && v.len() <= 128,
            "verifier len = {}",
            v.len()
        );
    }

    #[test]
    fn parse_query_decodes_pairs() {
        let p = parse_query("/?code=abc%20123&state=xyz");
        assert_eq!(p.get("code").map(String::as_str), Some("abc 123"));
        assert_eq!(p.get("state").map(String::as_str), Some("xyz"));
    }

    #[test]
    fn parse_query_empty_when_no_query() {
        assert!(parse_query("/").is_empty());
    }

    fn outcome(target: &str) -> RedirectOutcome {
        redirect_outcome(&parse_query(target), "expected")
    }

    #[test]
    fn redirect_without_matching_state_keeps_waiting() {
        // Keep waiting if state is absent or wrong, even with a result or error.
        assert_eq!(outcome("/?error=access_denied"), RedirectOutcome::Ignore);
        assert_eq!(
            outcome("/?error=access_denied&state=other"),
            RedirectOutcome::Ignore
        );
        assert_eq!(outcome("/?code=abc&state=other"), RedirectOutcome::Ignore);
        assert_eq!(outcome("/?webhook=x&state="), RedirectOutcome::Ignore);
        assert_eq!(outcome("/favicon.ico"), RedirectOutcome::Ignore);
    }

    #[test]
    fn redirect_with_matching_state_completes() {
        assert_eq!(outcome("/?code=abc&state=expected"), RedirectOutcome::Done);
        assert_eq!(outcome("/?webhook=x&state=expected"), RedirectOutcome::Done);
        assert_eq!(outcome("/?notion=t&state=expected"), RedirectOutcome::Done);
        // A refusal with matching state completes the flow. The caller handles denial.
        assert_eq!(
            outcome("/?error=access_denied&state=expected"),
            RedirectOutcome::Done
        );
    }

    #[test]
    fn matching_state_without_result_keeps_waiting() {
        assert_eq!(outcome("/?state=expected"), RedirectOutcome::Ignore);
    }
}
