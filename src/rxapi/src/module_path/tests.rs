use super::*;

/// A listing in the kernel's layout: the inode's column padded with blanks before the path, a path
/// that holds a blank, a mapping of no file, a named pseudo-mapping and a deleted file.
#[cfg(unix)]
const MAPS: &[u8] = b"\
55d0a0000000-55d0a0001000 r--p 00000000 08:01 1312                       /usr/bin/host\n\
7f0000000000-7f0000100000 r-xp 00010000 08:01 4242                       /opt/my lib/lib/librexx.so.4\n\
7f0000100000-7f0000200000 rw-p 00000000 00:00 0 \n\
7f0000200000-7f0000201000 r-xp 00000000 08:01 77                         /tmp/gone.so (deleted)\n\
7ffc00000000-7ffc00021000 rw-p 00000000 00:00 0                          [stack]\n";

#[cfg(unix)]
#[test]
fn the_mapping_that_holds_the_address_names_its_file() {
    assert_eq!(
        file_holding(MAPS, 0x55d0_a000_0800),
        Some(PathBuf::from("/usr/bin/host"))
    );
    assert_eq!(
        file_holding(MAPS, 0x7f00_0000_0000),
        Some(PathBuf::from("/opt/my lib/lib/librexx.so.4"))
    );
    assert_eq!(
        file_holding(MAPS, 0x7f00_000f_ffff),
        Some(PathBuf::from("/opt/my lib/lib/librexx.so.4"))
    );
}

#[cfg(unix)]
#[test]
fn a_mapping_of_no_file_of_a_deleted_file_or_of_nothing_names_none() {
    // The end of a range is outside it.
    assert_eq!(file_holding(MAPS, 0x55d0_a000_1000), None);
    assert_eq!(file_holding(MAPS, 0x7f00_0010_0000), None);
    assert_eq!(file_holding(MAPS, 0x7f00_0020_0000), None);
    assert_eq!(file_holding(MAPS, 0x7ffc_0000_0000), None);
    assert_eq!(file_holding(MAPS, 0x1000), None);
}

/// Where this crate is linked into the test program, the module is that program.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    windows
))]
#[test]
fn the_module_of_a_program_linked_with_the_crate_is_the_program() {
    let own = own_file().expect("the system names the module");
    let program = std::env::current_exe().expect("the test program");
    assert_eq!(
        std::fs::canonicalize(own).expect("the module's file"),
        std::fs::canonicalize(program).expect("the program's file")
    );
}
