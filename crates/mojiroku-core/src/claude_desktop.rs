//! Claude Desktop に、アプリ同梱の `mojiroku-mcp` を MCP サーバーとして登録する（Issue #199）。
//!
//! Claude Desktop は `~/Library/Application Support/Claude/claude_desktop_config.json` の
//! `mcpServers` を起動時に読む。ここではその 1 項目（`mojiroku`）だけを足し・外し・確かめ、
//! ほかの項目や設定は値をそのまま残す（キーの並びは保たない）。
//!
//! `.mcpb`（Desktop Extension）にしない理由: 拡張は中身を Claude 側にコピーして動かすので、
//! アプリを更新しても古い `mojiroku-mcp` が残り、新しいスキーマの DB を開けなくなる。
//! 設定ファイルが同梱版のパスを指していれば、アプリの更新と常に揃う。

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value};

/// `mcpServers` の中で使う名前。
pub const SERVER_NAME: &str = "mojiroku";

/// Claude Desktop の設定ファイル（macOS）。
pub fn config_path(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Claude/claude_desktop_config.json")
}

/// 実行ファイルが、あとで消える場所にあるか（Issue #284）。マウントした .dmg や
/// App Translocation のフォルダから起動したアプリのパスを登録すると、取り出したあと
/// Claude Desktop がサーバーを起動できなくなる。`/Volumes/` の下でも外付けディスクに置いた
/// アプリは消えないので、読み取り専用でマウントされたボリューム（.dmg）だけを一時とみなす。
/// .dmg 以外の読み取り専用ボリューム（macOS が読み取り専用でマウントする NTFS ディスク、
/// 読み取り専用のネットワーク共有、ISO など）も一時とみなす。そこにアプリを置く人はまれで、
/// ディスクイメージかどうかを見分けるコードに見合わないため（Issue #284）。
/// `read_only` は [`is_read_only_volume`] の結果。
pub fn is_temporary_location(exe: &Path, read_only: bool) -> bool {
    (read_only && exe.starts_with("/Volumes"))
        || exe
            .parent()
            .into_iter()
            .flat_map(Path::components)
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// `path` のあるボリュームが読み取り専用でマウントされているか（`statfs` の `MNT_RDONLY`）。
/// macOS 以外と、調べられなかったときは false。
#[cfg(target_os = "macos")]
pub fn is_read_only_volume(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut fs = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: c_path は NUL 終端の文字列で、fs は statfs が書き込む領域。
    if unsafe { libc::statfs(c_path.as_ptr(), fs.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: statfs が成功したので fs は初期化済み。
    let flags = unsafe { fs.assume_init() }.f_flags;
    flags & (libc::MNT_RDONLY as u32) != 0
}

#[cfg(not(target_os = "macos"))]
pub fn is_read_only_volume(_path: &Path) -> bool {
    false
}

/// 登録の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopStatus {
    /// Claude Desktop の設定フォルダが無い（入っていないか、一度も起動していない）。
    NotInstalled,
    NotConnected,
    /// `mojiroku` が、渡したコマンド（同梱版）を指している。
    Connected,
    /// `mojiroku` はあるが、別の `mojiroku-mcp`（手元ビルドなど）を指している。
    OtherCommand,
}

#[derive(Debug)]
pub enum ConfigError {
    NotInstalled,
    /// 設定ファイルが JSON のオブジェクトとして読めない。壊さないよう書き換えない。
    Invalid,
    Io(std::io::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => f.write_str("Claude Desktop is not installed"),
            Self::Invalid => f.write_str("claude_desktop_config.json is not a JSON object"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// 設定を読む。フォルダが無ければ NotInstalled、ファイルが無いか空なら空のオブジェクト。
fn read(path: &Path) -> Result<Map<String, Value>, ConfigError> {
    let dir_exists = path.parent().is_some_and(Path::is_dir);
    if !dir_exists {
        return Err(ConfigError::NotInstalled);
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(ConfigError::Io(e)),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(ConfigError::Invalid),
    }
}

/// 一時ファイルに書いてから rename する（途中で落ちても元の設定を壊さない）。
///
/// 設定にはほかの MCP サーバーの API キー（`env`）が入っていることがあるので、一時ファイルは
/// 本人だけが読める権限で作り、元のファイルがあればその権限に合わせてから置き換える。
fn write(path: &Path, config: &Map<String, Value>) -> Result<(), ConfigError> {
    let mut text = serde_json::to_string_pretty(config).map_err(|_| ConfigError::Invalid)?;
    text.push('\n');
    let tmp = path.with_extension("json.mojiroku-tmp");
    let result = write_private(&tmp, text.as_bytes())
        .and_then(|()| match std::fs::metadata(path) {
            Ok(meta) => std::fs::set_permissions(&tmp, meta.permissions()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(ConfigError::Io)
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn servers(config: &Map<String, Value>) -> Option<&Map<String, Value>> {
    config.get("mcpServers").and_then(Value::as_object)
}

/// `command` は同梱の `mojiroku-mcp` の絶対パス。
pub fn status(path: &Path, command: &str) -> Result<DesktopStatus, ConfigError> {
    let config = match read(path) {
        Err(ConfigError::NotInstalled) => return Ok(DesktopStatus::NotInstalled),
        other => other?,
    };
    Ok(match servers(&config).and_then(|s| s.get(SERVER_NAME)) {
        None => DesktopStatus::NotConnected,
        Some(entry) if entry.get("command").and_then(Value::as_str) == Some(command) => {
            DesktopStatus::Connected
        }
        Some(_) => DesktopStatus::OtherCommand,
    })
}

/// `mojiroku` を `command` に向ける。既にある項目の `args` / `env` などは残す
/// （`--db` で別の DB を見ている人の設定を消さない）。
pub fn connect(path: &Path, command: &str) -> Result<(), ConfigError> {
    let mut config = read(path)?;
    let servers = config
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or(ConfigError::Invalid)?;
    let entry = servers
        .entry(SERVER_NAME)
        .or_insert_with(|| Value::Object(Map::new()));
    if !entry.is_object() {
        *entry = Value::Object(Map::new());
    }
    entry
        .as_object_mut()
        .expect("just made an object")
        .insert("command".into(), Value::String(command.to_string()));
    write(path, &config)
}

/// `mojiroku` の項目 `entry` を外してよいか。`only` が `Some(command)` なら、その項目が
/// `command` を指すときだけ外す。.dmg などから開いたアプリは、/Applications の版が登録した
/// 項目を消してはいけない（Issue #304）。項目が無ければ外すものが無いので true。
pub fn may_remove(entry: Option<&Value>, only: Option<&str>) -> bool {
    match (entry, only) {
        (Some(entry), Some(command)) => {
            entry.get("command").and_then(Value::as_str) == Some(command)
        }
        _ => true,
    }
}

/// `mojiroku` を外す。無ければ何もしない（ファイルにも触らない）。`only` は [`may_remove`] と同じで、
/// 外してはいけない項目ならファイルに触らず `Ok(false)` を返す。
pub fn disconnect(path: &Path, only: Option<&str>) -> Result<bool, ConfigError> {
    let mut config = match read(path) {
        Err(ConfigError::NotInstalled) => return Ok(true),
        other => other?,
    };
    let Some(servers) = config.get_mut("mcpServers").and_then(Value::as_object_mut) else {
        return Ok(true);
    };
    if !may_remove(servers.get(SERVER_NAME), only) {
        return Ok(false);
    }
    if servers.remove(SERVER_NAME).is_some() {
        write(path, &config)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CMD: &str = "/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp";

    #[test]
    fn temporary_location_is_a_dmg_or_app_translocation() {
        let dmg = "/Volumes/mojiroku/mojiroku.app/Contents/MacOS/mojiroku-mcp";
        assert!(is_temporary_location(Path::new(dmg), true));
        let translocated = "/private/var/folders/ab/xyz/T/AppTranslocation/1234-ABCD/d/mojiroku.app/Contents/MacOS/mojiroku-mcp";
        assert!(is_temporary_location(Path::new(translocated), false));
        // 読み書きできる外付けディスクに置いたアプリは消えない。
        let external = "/Volumes/External/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp";
        assert!(!is_temporary_location(Path::new(external), false));
        let lasting = [
            CMD,
            "/Users/me/Applications/mojiroku.app/Contents/MacOS/mojiroku-mcp",
            "/Applications/Volumes/mojiroku.app/Contents/MacOS/mojiroku-mcp",
            "/VolumesX/mojiroku.app/Contents/MacOS/mojiroku-mcp",
            "/Users/me/MyAppTranslocation/mojiroku.app/Contents/MacOS/mojiroku-mcp",
            "/Users/me/AppTranslocationOld/mojiroku.app/Contents/MacOS/mojiroku-mcp",
        ];
        for p in lasting {
            // 読み取り専用のボリュームにあっても、/Volumes の外なら一時ではない。
            assert!(!is_temporary_location(Path::new(p), true), "{p}");
            assert!(!is_temporary_location(Path::new(p), false), "{p}");
        }
    }

    /// テストごとの一時 HOME。drop で消す（core は tempfile に依存していない）。
    struct TempHome(PathBuf);

    impl TempHome {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!(
                "mojiroku_claude_desktop_{}_{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Claude の設定フォルダを持つ一時 HOME。
    fn home() -> (TempHome, PathBuf) {
        let dir = TempHome::new();
        let path = config_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        (dir, path)
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn no_claude_folder_is_not_installed_and_connect_refuses() {
        let dir = TempHome::new();
        let path = config_path(dir.path());
        assert_eq!(status(&path, CMD).unwrap(), DesktopStatus::NotInstalled);
        assert!(matches!(
            connect(&path, CMD),
            Err(ConfigError::NotInstalled)
        ));
        assert!(disconnect(&path, None).unwrap());
        assert!(
            !path.parent().unwrap().exists(),
            "must not create Claude's folder"
        );
    }

    #[test]
    fn connect_creates_the_file_and_status_follows() {
        let (_dir, path) = home();
        assert_eq!(status(&path, CMD).unwrap(), DesktopStatus::NotConnected);
        connect(&path, CMD).unwrap();
        assert_eq!(
            read_json(&path),
            json!({ "mcpServers": { "mojiroku": { "command": CMD } } })
        );
        assert_eq!(status(&path, CMD).unwrap(), DesktopStatus::Connected);
        assert!(disconnect(&path, None).unwrap());
        assert_eq!(read_json(&path), json!({ "mcpServers": {} }));
        assert_eq!(status(&path, CMD).unwrap(), DesktopStatus::NotConnected);
    }

    #[test]
    fn other_servers_and_settings_are_kept() {
        let (_dir, path) = home();
        let before = json!({
            "globalShortcut": "Alt+Space",
            "mcpServers": {
                "filesystem": { "command": "npx", "args": ["-y", "server-filesystem", "/tmp"] },
                "mojiroku": {
                    "command": "/Users/me/dev/mojiroku/target/release/mojiroku-mcp",
                    "args": ["--db", "/Users/me/other.db"]
                }
            }
        });
        std::fs::write(&path, before.to_string()).unwrap();
        assert_eq!(status(&path, CMD).unwrap(), DesktopStatus::OtherCommand);

        connect(&path, CMD).unwrap();
        let after = read_json(&path);
        assert_eq!(after["globalShortcut"], "Alt+Space");
        assert_eq!(
            after["mcpServers"]["filesystem"],
            before["mcpServers"]["filesystem"]
        );
        assert_eq!(
            after["mcpServers"]["mojiroku"],
            json!({ "command": CMD, "args": ["--db", "/Users/me/other.db"] })
        );
        assert!(!path.with_extension("json.mojiroku-tmp").exists());

        assert!(disconnect(&path, None).unwrap());
        let after = read_json(&path);
        assert_eq!(
            after["mcpServers"],
            json!({ "filesystem": before["mcpServers"]["filesystem"] })
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_file_keeps_its_permissions_and_a_new_one_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;

        let (_dir, path) = home();
        connect(&path, CMD).unwrap();
        assert_eq!(
            mode(&path),
            0o600,
            "a new file holds other servers' keys later"
        );

        for kept in [0o600, 0o644] {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(kept)).unwrap();
            assert!(disconnect(&path, None).unwrap());
            connect(&path, CMD).unwrap();
            assert_eq!(mode(&path), kept);
        }
    }

    #[test]
    fn a_broken_file_is_never_overwritten() {
        let (_dir, path) = home();
        for broken in ["{ not json", "[]", r#"{"mcpServers": []}"#] {
            std::fs::write(&path, broken).unwrap();
            assert!(connect(&path, CMD).is_err(), "{broken}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        }
        std::fs::write(&path, "{ not json").unwrap();
        assert!(matches!(status(&path, CMD), Err(ConfigError::Invalid)));
        assert!(matches!(disconnect(&path, None), Err(ConfigError::Invalid)));
    }

    #[test]
    fn disconnect_without_an_entry_leaves_the_file_alone() {
        let (_dir, path) = home();
        let text = "{\"a\":1}";
        std::fs::write(&path, text).unwrap();
        assert!(disconnect(&path, None).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn a_temporary_copy_removes_only_its_own_entry() {
        const TMP: &str = "/Volumes/mojiroku/mojiroku.app/Contents/MacOS/mojiroku-mcp";
        let own = json!({ "command": TMP });
        let other = json!({ "command": CMD });
        assert!(may_remove(Some(&own), Some(TMP)));
        assert!(!may_remove(Some(&other), Some(TMP)));
        assert!(may_remove(None, Some(TMP)));
        // ほかの場所からなら、どこを指していても外せる。
        assert!(may_remove(Some(&other), None));

        let (_dir, path) = home();
        let text = json!({ "mcpServers": { "mojiroku": { "command": CMD } } }).to_string();
        std::fs::write(&path, &text).unwrap();
        assert!(!disconnect(&path, Some(TMP)).unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

        connect(&path, TMP).unwrap();
        assert!(disconnect(&path, Some(TMP)).unwrap());
        assert_eq!(read_json(&path), json!({ "mcpServers": {} }));
        assert!(disconnect(&path, Some(TMP)).unwrap());
    }
}
