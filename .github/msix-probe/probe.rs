use std::{env, fs, io::Write, path::PathBuf, process::Command};
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentPackageFullName(len: *mut u32, name: *mut u16) -> i32;
}
fn package() -> String {
    let mut len = 256u32;
    let mut buf = [0u16; 256];
    let rc = unsafe { GetCurrentPackageFullName(&mut len, buf.as_mut_ptr()) };
    if rc == 0 { String::from_utf16_lossy(&buf[..len as usize - 1]) } else { format!("none ({rc})") }
}
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("all");
    println!("[{mode}] exe={:?} package={}", env::current_exe(), package());
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    let claude = PathBuf::from(env::var_os("APPDATA").unwrap()).join("Claude");
    match mode {
        "echo" => {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            println!("got: {}", line.trim());
        }
        "child" => println!("child sees new.txt: {:?}", fs::read_to_string(local.join("probe.data/new.txt"))),
        _ => {
            println!("data folder: {:?}", fs::create_dir_all(local.join("probe.data")));
            println!("new file: {:?}", fs::write(local.join("probe.data/new.txt"), "packaged"));
            println!("old folder, new file: {:?}", fs::write(local.join("probe.old/new.txt"), "packaged"));
            println!("old folder, append: {:?}", fs::OpenOptions::new().append(true).open(local.join("probe.old/old.txt")).and_then(|mut f| f.write_all(b"+packaged")));
            println!("old folder, delete: {:?}", fs::remove_file(local.join("probe.old/delete.txt")));
            println!("old folder, new folder: {:?}", fs::create_dir_all(local.join("probe.old/sub")).and_then(|()| fs::write(local.join("probe.old/sub/new.txt"), "packaged")));
            println!("rename old folder: {:?}", fs::rename(local.join("probe.ren"), local.join("probe.ren2")));
            let tmp = claude.join("replace.json.tmp");
            println!("tmp: {:?}", fs::write(&tmp, "packaged"));
            println!("replace: {:?}", fs::rename(&tmp, claude.join("replace.json")));
            println!("replace reads: {:?}", fs::read_to_string(claude.join("replace.json")));
            println!("in place: {:?}", fs::write(claude.join("inplace.json"), "packaged"));
            println!("created: {:?}", fs::write(claude.join("created.json"), "packaged"));
            let out = Command::new(env::current_exe().unwrap()).arg("child").output().unwrap();
            println!("{}", String::from_utf8_lossy(&out.stdout));
        }
    }
}
