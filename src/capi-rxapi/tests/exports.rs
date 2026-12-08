//! `librexxapi`'s recorded name, dependency and exported names.

#[path = "support/cdylibs.rs"]
mod cdylibs;
#[path = "support/names.rs"]
mod names;

use correxxt_api::library_names::host_api_libraries;
use names::{
    LIBREXX, LIBREXXAPI, NOT_EXPORTED, exported_rexx_functions, needed, oracle_lib, own_name,
    search_path, set, symbol_table,
};

#[test]
fn the_library_names_itself_as_extensions_need_it() {
    let library = cdylibs::librexxapi();
    assert_eq!(own_name(&library), [host_api_libraries().librexxapi_id]);
}

/// Every export forwards to `librexx`, which the library needs and finds beside itself: by
/// SONAME and a `$ORIGIN` search path on ELF hosts, by an `@loader_path` load command on
/// Apple's.
#[test]
fn the_library_needs_librexx_beside_it() {
    let library = cdylibs::librexxapi();
    let names = host_api_libraries();
    let needed = needed(&library);
    assert!(
        needed.iter().any(|entry| entry == names.librexx_beside),
        "{needed:?}"
    );
    let expected_search: &[&str] = if cfg!(target_vendor = "apple") {
        &[]
    } else {
        &["$ORIGIN"]
    };
    assert_eq!(search_path(&library), expected_search);
}

/// The library holds no state of its own: no code of the interpreter or of its API client is
/// linked into it, so nothing here can register or queue apart from `librexx.so.4`.
#[test]
fn the_library_carries_no_interpreter_code() {
    let table = symbol_table(&cdylibs::librexxapi());
    for crate_name in ["correxxt", "correxxt_rxapi", "correxxt_core"] {
        let found: Vec<&str> = table
            .lines()
            .filter(|line| names_crate(line, crate_name))
            .take(3)
            .collect();
        assert!(found.is_empty(), "{crate_name}: {found:#?}");
    }
}

/// Whether a mangled symbol on `line` has `crate_name` as a path segment. Both manglings write a
/// segment as its length then its name (`8correxxt`), after a letter or `_` and never after a
/// digit, so a crate whose name only starts with `crate_name` (`correxxt_api`, a dependency the
/// library may keep local copies of generic code from) does not match.
fn names_crate(line: &str, crate_name: &str) -> bool {
    let segment = format!("{}{crate_name}", crate_name.len());
    line.match_indices(&segment).any(|(at, _)| {
        !line[..at]
            .chars()
            .next_back()
            .is_some_and(|before| before.is_ascii_digit())
    })
}

#[test]
fn a_crate_matches_by_its_whole_segment() {
    // Symbols of crates whose names start with a listed one: the first is of the kind that made
    // the substring match fail (#1380), a `core` generic instantiated in `correxxt_api` and kept
    // as a local copy.
    let api = "    90: 00000000000271f0   186 FUNC    LOCAL  DEFAULT   15 \
               _RINvNtNtCs8uuN1nrGffB_4core4sync6atomic11atomic_loadmKb0_ECs6wsDBqNfPks_12correxxt_api";
    let cast = "_RNvNtCs1a2b3c4d5e6_13correxxt_cast4cast7from_u8";
    // A longer name that starts with a listed one and whose length ends in the listed one's.
    let longer = "_RNvCsabc_18correxxt_rxapi_sys3foo";
    for crate_name in ["correxxt", "correxxt_rxapi", "correxxt_core"] {
        assert!(!names_crate(api, crate_name), "{crate_name}");
        assert!(!names_crate(longer, crate_name), "{crate_name}");
        assert!(!names_crate(cast, crate_name), "{crate_name}");
    }
    // The interpreter's own code, in each mangling.
    assert!(names_crate(
        "_RNvNtCs6wsDBqNfPks_8correxxt2ir7compile",
        "correxxt"
    ));
    assert!(names_crate(
        "_ZN8correxxt2ir7compile17h0123456789abcdefE",
        "correxxt"
    ));
    assert!(names_crate(
        "_RNvCsabc_13correxxt_core4body",
        "correxxt_core"
    ));
}

#[test]
fn the_library_exports_its_api_names_and_no_others() {
    let exported = exported_rexx_functions(&cdylibs::librexxapi());
    assert_eq!(exported, set(LIBREXXAPI));
    for name in LIBREXX.iter().chain(NOT_EXPORTED) {
        assert!(!exported.contains(*name), "{name} is exported");
    }
}

/// The list is the oracle's `librexxapi.so.4` exports without its internal resolvers, read where
/// the oracle is built. It fails loudly without the oracle build, and the `standalone` nextest
/// profile filters it out instead.
#[test]
fn the_list_is_the_oracles_public_names() {
    let lib = oracle_lib().expect("the oracle's lib directory is missing (REXX_ORACLE_ROOT)");
    let mut theirs = exported_rexx_functions(&lib.join("librexxapi.so.4"));
    for name in NOT_EXPORTED {
        assert!(theirs.remove(*name), "the oracle no longer exports {name}");
    }
    assert_eq!(theirs, set(LIBREXXAPI));
}
