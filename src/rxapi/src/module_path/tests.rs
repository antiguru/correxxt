use super::*;

/// A listing in the kernel's layout: the inode's column padded with blanks before the path, a path
/// that holds a blank, a mapping of no file, a named pseudo-mapping and a deleted file. The
/// addresses fit 32 bits, so that the listing reads alike on every target.
#[cfg(unix)]
const MAPS: &[u8] = b"\
56550000-56551000 r--p 00000000 08:01 1312                       /usr/bin/host\n\
f7000000-f7100000 r-xp 00010000 08:01 4242                       /opt/my lib/lib/librexx.so.4\n\
f7100000-f7200000 rw-p 00000000 00:00 0 \n\
f7200000-f7201000 r-xp 00000000 08:01 77                         /tmp/gone.so (deleted)\n\
ffd00000-ffd21000 rw-p 00000000 00:00 0                          [stack]\n";

#[cfg(unix)]
#[test]
fn the_mapping_that_holds_the_address_names_its_file() {
    assert_eq!(
        file_holding(MAPS, 0x5655_0800),
        Some(PathBuf::from("/usr/bin/host"))
    );
    assert_eq!(
        file_holding(MAPS, 0xf700_0000),
        Some(PathBuf::from("/opt/my lib/lib/librexx.so.4"))
    );
    assert_eq!(
        file_holding(MAPS, 0xf70f_ffff),
        Some(PathBuf::from("/opt/my lib/lib/librexx.so.4"))
    );
}

#[cfg(unix)]
#[test]
fn a_mapping_of_no_file_of_a_deleted_file_or_of_nothing_names_none() {
    // The end of a range is outside it.
    assert_eq!(file_holding(MAPS, 0x5655_1000), None);
    assert_eq!(file_holding(MAPS, 0xf710_0000), None);
    assert_eq!(file_holding(MAPS, 0xf720_0000), None);
    assert_eq!(file_holding(MAPS, 0xffd0_0000), None);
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
