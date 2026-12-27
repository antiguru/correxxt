use std::io::Write;

unsafe extern "C" {
    fn _get_errno_from_oserr(number: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const u8, disposition: u32, flags: u32, template: isize) -> isize;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

fn raw(name: &str, disposition: u32) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated name and no template.
    unsafe {
        let handle = CreateFileW(wide.as_ptr(), 0x8000_0000 | 0x4000_0000, 3, std::ptr::null(), disposition, 0x80, 0);
        if handle == -1 { GetLastError() } else { CloseHandle(handle); 0 }
    }
}

fn main() {
    let long = "x".repeat(300);
    let cwd = std::env::current_dir().unwrap();
    let absolute = cwd.join(&long);
    for (label, path) in [("relative", std::path::PathBuf::from(&long)), ("absolute", absolute.clone())] {
        let read = std::fs::File::open(&path).err().and_then(|e| e.raw_os_error());
        let create = std::fs::OpenOptions::new().write(true).create(true).open(&path).err().and_then(|e| e.raw_os_error());
        println!("std {label}: open {read:?}, create {create:?}");
    }
    println!("CreateFileW relative: existing {}, create {}", raw(&long, 3), raw(&long, 4));
    println!("CreateFileW absolute: existing {}, create {}", raw(absolute.to_str().unwrap(), 3), raw(absolute.to_str().unwrap(), 4));
    let mut child = std::process::Command::new("cmd").args(["/c", "exit"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    child.wait().unwrap();
    let mut code = None;
    for _ in 0..100 {
        if let Err(e) = stdin.write_all(&[b'a'; 4096]) { code = e.raw_os_error(); break; }
    }
    println!("write to a closed pipe: {code:?}");
    for number in [0u32, 1, 2, 3, 4, 5, 6, 8, 15, 32, 33, 80, 87, 109, 112, 123, 145, 161, 183, 206, 232, 267, 1920] {
        // SAFETY: the C library's mapping takes any number.
        println!("errno of {number}: {}", unsafe { _get_errno_from_oserr(number) });
    }
}
