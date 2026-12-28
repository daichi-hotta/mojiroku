//! Claude integration settings (Issue #199).
//! Delegate configuration to `mojiroku_core::claude_desktop`.

use std::path::{Path, PathBuf};

use mojiroku_core::claude_desktop::{self, ConfigError, DesktopStatus};
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct ClaudeMcpStatus {
    desktop: DesktopStatus,
    /// Absolute path to the bundled mojiroku-mcp command for the UI.
    command: String,
    /// Detect temporary paths on disk images and under App Translocation.
    temporary: bool,
    /// The user turned the alias of the Store app off, so Claude cannot start the command.
    alias_off: bool,
}

/// Look beside the executable in Contents/MacOS for app bundles. The app from the Microsoft Store has
/// an alias, because its own folder changes with every version.
fn bundled_mcp() -> Result<String, String> {
    let name = format!("mojiroku-mcp{}", std::env::consts::EXE_SUFFIX);
    #[cfg(windows)]
    if mojiroku_core::msix::is_packaged() {
        let alias = mojiroku_core::msix::alias(&name)
            .ok_or_else(|| "error.mcp.binary_missing: no folder of the user".to_string())?;
        return as_text(alias);
    }
    let exe = std::env::current_exe().map_err(|e| format!("error.mcp.binary_missing: {e}"))?;
    let mcp = exe.with_file_name(name);
    if !mcp.is_file() {
        return Err(format!("error.mcp.binary_missing: {}", mcp.display()));
    }
    as_text(mcp)
}

fn as_text(path: PathBuf) -> Result<String, String> {
    path.into_os_string()
        .into_string()
        .map_err(|_| "error.mcp.binary_missing".to_string())
}

fn is_temporary(command: &str) -> bool {
    let path = Path::new(command);
    claude_desktop::is_temporary_location(path, claude_desktop::is_read_only_volume(path))
}

#[cfg(windows)]
fn is_alias_off(command: &str) -> bool {
    use mojiroku_core::msix;
    msix::is_packaged() && !msix::is_alias_on(Path::new(command))
}

#[cfg(not(windows))]
fn is_alias_off(_command: &str) -> bool {
    false
}

fn config_path() -> Result<PathBuf, String> {
    claude_desktop::user_config_path()
        .ok_or_else(|| "error.mcp.config_io: no folder for settings".into())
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
    let temporary = is_temporary(&command);
    // Prompt to move the app from a temporary location before checking the settings file.
    let desktop = claude_desktop::status(&config_path()?, &command).map_err(|e| {
        if temporary {
            format!("error.mcp.temporary_location: {command}")
        } else {
            map_err(e)
        }
    })?;
    Ok(ClaudeMcpStatus {
        desktop,
        alias_off: is_alias_off(&command),
        command,
        temporary,
    })
}

/// Register mojiroku in Claude Desktop settings.
#[tauri::command(async)]
pub(crate) fn connect_claude_desktop() -> Result<(), String> {
    let command = bundled_mcp()?;
    if is_temporary(&command) {
        return Err(format!("error.mcp.temporary_location: {command}"));
    }
    if is_alias_off(&command) {
        return Err(format!("error.mcp.alias_off: {command}"));
    }
    claude_desktop::connect(&config_path()?, &command).map_err(map_err)
}

/// From a temporary location, remove only an entry pointing there.
#[tauri::command(async)]
pub(crate) fn disconnect_claude_desktop() -> Result<(), String> {
    let command = bundled_mcp()?;
    let only = is_temporary(&command).then_some(command.as_str());
    if claude_desktop::disconnect(&config_path()?, only).map_err(map_err)? {
        Ok(())
    } else {
        Err(format!("error.mcp.temporary_location: {command}"))
    }
}
