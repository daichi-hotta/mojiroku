//! Read installed memory for model selection (Issue #30).
//!
//! Installed memory is stable. Free memory changes between launches.
//!
//! macOS and Windows. Elsewhere (CI) the memory is unknown.

/// Installed physical memory in bytes, or None on failure.
///
/// Read hw.memsize with sysctl on macOS.
#[cfg(target_os = "macos")]
pub fn total_memory_bytes() -> Option<u64> {
    let mut value: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: name is NUL-terminated. oldp points to writable u64 storage and oldlenp gives its
    // size. A null newp makes this a read-only query.
    let rc = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut value as *mut u64).cast::<libc::c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    // Treat both syscall failures and zero bytes as unknown.
    if rc != 0 || value == 0 {
        return None;
    }
    Some(value)
}

/// Read the installed memory on Windows. Some PCs and virtual machines do not know it. Then take
/// ullTotalPhys, which leaves out what the hardware reserves, rounded up to whole GiB.
#[cfg(windows)]
pub fn total_memory_bytes() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{
        GetPhysicallyInstalledSystemMemory, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    const GIB: u64 = 1024 * 1024 * 1024;
    let mut kib: u64 = 0;
    // SAFETY: kib is writable.
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut kib) } != 0 && kib != 0 {
        return Some(kib * 1024);
    }
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: status is writable and dwLength gives its size.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 || status.ullTotalPhys == 0 {
        return None;
    }
    Some(status.ullTotalPhys.div_ceil(GIB) * GIB)
}

/// Return None on other systems.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn total_memory_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Check real hardware with broad limits to avoid assuming a specific machine.
    #[test]
    #[cfg(any(target_os = "macos", windows))]
    fn reads_plausible_total_memory() {
        let mem = total_memory_bytes().expect("搭載メモリを取得できる");
        const GB: u64 = 1024 * 1024 * 1024;
        assert!(
            (2 * GB..=1024 * GB).contains(&mem),
            "搭載メモリが桁違い（単位の取り違えを疑う）: {mem} バイト"
        );
    }

    /// Let callers choose a fallback tier on unsupported platforms.
    #[test]
    #[cfg(not(any(target_os = "macos", windows)))]
    fn returns_none_elsewhere() {
        assert_eq!(total_memory_bytes(), None);
    }
}
