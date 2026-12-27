use std::os::windows::io::IntoRawHandle;

unsafe extern "C" {
    fn _open_osfhandle(handle: isize, flags: i32) -> i32;
    fn _write(fd: i32, buffer: *const u8, count: u32) -> i32;
    fn _wopen(name: *const u16, flags: i32, mode: i32) -> i32;
    fn _errno() -> *mut i32;
}

fn errno() -> i32 {
    // SAFETY: the calling thread's errno.
    unsafe { *_errno() }
}

fn wopen(name: &str) -> (i32, i32) {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-terminated name; _O_WRONLY | _O_CREAT, _S_IWRITE.
    let fd = unsafe { _wopen(wide.as_ptr(), 0x0001 | 0x0100, 0x0080) };
    (fd, errno())
}

fn main() {
    std::fs::create_dir_all("d").unwrap();
    for (label, name) in [("long", format!("d/{}.txt", "n".repeat(300))), ("odd", "d/a<b>c|d.txt".to_string()), ("missing dir", "d/nodir/x.txt".to_string())] {
        println!("_wopen {label}: {:?}", wopen(&name));
    }
    for (label, args) in [("exited", vec!["/c", "exit"])] {
        let mut child = std::process::Command::new("cmd").args(&args).stdin(std::process::Stdio::piped()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        child.wait().unwrap();
        // SAFETY: the handle is given to the C library, which owns it from here.
        let fd = unsafe { _open_osfhandle(stdin.into_raw_handle() as isize, 0) };
        let buffer = [b'a'; 4096];
        let mut answer = (0, 0);
        for _ in 0..100 {
            // SAFETY: a buffer of 4096 bytes.
            let written = unsafe { _write(fd, buffer.as_ptr(), 4096) };
            if written < 0 { answer = (written, errno()); break; }
        }
        println!("_write to a closed pipe ({label}): {answer:?}");
    }
}
