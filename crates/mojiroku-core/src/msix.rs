//! The package from the Microsoft Store (ADR-0087).

use std::path::PathBuf;

/// Whether this program runs from an installed MSIX package.
pub fn is_packaged() -> bool {
    use windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut length = 0;
    // SAFETY: with a length of 0 Windows only writes the length that it needs.
    let answer = unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) };
    answer == ERROR_INSUFFICIENT_BUFFER
}

/// Where other programs start `program` of this package. The folder of the package itself changes its
/// name with every version. `None` if the user turned the alias off in the settings of Windows.
pub fn alias(program: &str) -> Option<PathBuf> {
    let alias = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Microsoft")
        .join("WindowsApps")
        .join(program);
    // It is a link that only Windows can follow, so `is_file` says no.
    alias.symlink_metadata().is_ok().then_some(alias)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_run_outside_of_a_package() {
        assert!(!is_packaged());
        assert_eq!(alias("mojiroku-no-such-program.exe"), None);
    }
}
