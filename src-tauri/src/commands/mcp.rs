//! 設定 › 連携 の「Claude」区分（Issue #199）。同梱の `mojiroku-mcp` を Claude Desktop に
//! 登録・解除し、Claude Code 用のコマンドを出すためのパスを返す。設定ファイルの扱いは
//! `mojiroku_core::claude_desktop`。

use std::path::PathBuf;

use mojiroku_core::claude_desktop::{self, ConfigError, DesktopStatus};
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct ClaudeMcpStatus {
    desktop: DesktopStatus,
    /// 同梱の `mojiroku-mcp` の絶対パス。UI は Claude Code 用のコマンドに埋め込む。
    command: String,
}

/// アプリ本体と同じフォルダ（.app なら Contents/MacOS）にある `mojiroku-mcp`。
/// Tauri の externalBin は triple を外した名前でここに置かれる。
/// .dmg や App Translocation から起動しているときは、あとで消えるパスなので返さない（Issue #284）。
fn bundled_mcp() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("error.mcp.binary_missing: {e}"))?;
    let mcp = exe.with_file_name("mojiroku-mcp");
    if claude_desktop::is_temporary_location(&mcp) {
        return Err(format!("error.mcp.temporary_location: {}", mcp.display()));
    }
    if !mcp.is_file() {
        return Err(format!("error.mcp.binary_missing: {}", mcp.display()));
    }
    mcp.into_os_string()
        .into_string()
        .map_err(|_| "error.mcp.binary_missing".to_string())
}

fn config_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("error.mcp.config_io: HOME is not set")?;
    Ok(claude_desktop::config_path(&PathBuf::from(home)))
}

fn map_err(e: ConfigError) -> String {
    match e {
        ConfigError::NotInstalled => "error.mcp.claude_not_installed".to_string(),
        ConfigError::Invalid => "error.mcp.config_invalid".to_string(),
        ConfigError::Io(e) => format!("error.mcp.config_io: {e}"),
    }
}

#[tauri::command(async)]
pub(crate) fn claude_mcp_status() -> Result<ClaudeMcpStatus, String> {
    let command = bundled_mcp()?;
    let desktop = claude_desktop::status(&config_path()?, &command).map_err(map_err)?;
    Ok(ClaudeMcpStatus { desktop, command })
}

/// Claude Desktop の設定に `mojiroku` を足す（または同梱版に向け直す）。反映は Claude Desktop の再起動後。
#[tauri::command(async)]
pub(crate) fn connect_claude_desktop() -> Result<(), String> {
    let command = bundled_mcp()?;
    claude_desktop::connect(&config_path()?, &command).map_err(map_err)
}

#[tauri::command(async)]
pub(crate) fn disconnect_claude_desktop() -> Result<(), String> {
    claude_desktop::disconnect(&config_path()?).map_err(map_err)
}
