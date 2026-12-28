//! Pasting on the keyboard layouts that macOS ships. Other systems have nothing to test here.

#[cfg(target_os = "macos")]
#[path = "keyboard_layouts/macos.rs"]
mod macos;

fn main() {
    #[cfg(target_os = "macos")]
    macos::main();
}
