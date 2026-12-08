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
    let found: Vec<(String, &str)> = table
        .lines()
        .flat_map(|line| {
            refused_crates(line)
                .into_iter()
                .map(move |name| (name, line))
        })
        .take(3)
        .collect();
    assert!(found.is_empty(), "{found:#?}");
}

/// The workspace crates whose code the library may hold: the API structs it forwards and the
/// conversions they use. Every other crate whose name starts with `correxxt` is the interpreter
/// or its API client.
const LINKED_CRATES: [&str; 2] = ["correxxt_api", "correxxt_cast"];

/// The crates a symbol on `line` names that the library must not hold: those whose name starts
/// with `correxxt` and that are not in [`LINKED_CRATES`].
fn refused_crates(line: &str) -> Vec<String> {
    correxxt_crates(line)
        .into_iter()
        .filter(|name| !LINKED_CRATES.contains(&name.as_str()))
        .collect()
}

/// The names of the crates whose name starts with `correxxt` that a symbol on `line` names. A
/// crate root is written as its length then its name (`8correxxt`): in v0 mangling after the
/// `C` of a crate root or the `_` that ends its disambiguator, in legacy mangling after the `N`
/// that opens the path. A type in a legacy symbol's generic arguments or trait impl is written
/// out instead, with `..` between its segments and after a `$`-escape such as `$LT$`
/// (`_$LT$correxxt_api..Foo$u20$as$u20$...`).
fn correxxt_crates(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut names = Vec::new();
    for (at, _) in line.match_indices("correxxt") {
        let digits = bytes[..at]
            .iter()
            .rev()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let before = at.checked_sub(digits + 1).map(|index| bytes[index]);
        if digits > 0 && matches!(before, Some(b'C' | b'_' | b'N')) {
            let length: usize = line[at - digits..at].parse().unwrap_or(0);
            if let Some(name) = line.get(at..at + length)
                && name.bytes().all(ident)
            {
                names.push(name.to_owned());
            }
        } else if digits == 0 && before == Some(b'$') {
            let length = bytes[at..].iter().take_while(|&&b| ident(b)).count();
            if line[at + length..].starts_with("..") {
                names.push(line[at..at + length].to_owned());
            }
        }
    }
    names
}

#[test]
fn every_correxxt_crate_a_symbol_names_is_found() {
    // A `core` generic instantiated in `correxxt_api` and kept as a local copy, the kind of
    // symbol that a match on the name `correxxt` alone refused.
    let api = "    90: 00000000000271f0   186 FUNC    LOCAL  DEFAULT   15 \
               _RINvNtNtCs8uuN1nrGffB_4core4sync6atomic11atomic_loadmKb0_ECs6wsDBqNfPks_12correxxt_api";
    assert_eq!(correxxt_crates(api), ["correxxt_api"]);
    assert_eq!(
        correxxt_crates("_RNvNtCs1a2b3c4d5e6_13correxxt_cast4cast7from_u8"),
        ["correxxt_cast"]
    );
    // The interpreter and its dependencies, in each mangling.
    assert_eq!(
        correxxt_crates("_RNvNtCs6wsDBqNfPks_8correxxt2ir7compile"),
        ["correxxt"]
    );
    assert_eq!(
        correxxt_crates("_ZN8correxxt2ir7compile17h0123456789abcdefE"),
        ["correxxt"]
    );
    assert_eq!(
        correxxt_crates("_RNvCsabc_13correxxt_core4body"),
        ["correxxt_core"]
    );
    assert_eq!(
        correxxt_crates("_RNvCsabc_12correxxt_num3add"),
        ["correxxt_num"]
    );
    assert_eq!(
        correxxt_crates("_RNvCsabc_18correxxt_rxapi_sys3foo"),
        ["correxxt_rxapi_sys"]
    );
    // A legacy trait impl and generic argument, whose types are not length-prefixed.
    assert_eq!(
        correxxt_crates(
            "_ZN79_$LT$correxxt_parse..Token$u20$as$u20$core..fmt..Debug$GT$3fmt17h0123E"
        ),
        ["correxxt_parse"]
    );
    assert_eq!(
        correxxt_crates("_ZN4core3ptr45drop_in_place$LT$correxxt_lib..Thing$GT$17h0123E"),
        ["correxxt_lib"]
    );
    // A crate root with no disambiguator, right after its `C`.
    assert_eq!(
        correxxt_crates("_RNvC13correxxt_core4body"),
        ["correxxt_core"]
    );
    // A name that only contains `correxxt` inside another identifier is no crate.
    assert!(correxxt_crates("_RNvCsabc_3foo14notcorrexxt_ab").is_empty());
    // A module named `correxxt_num`, whose length follows the previous segment's name, is no
    // crate.
    assert!(correxxt_crates("_RNvNtCsabc_3foo12correxxt_num3bar").is_empty());
    // A length that runs past the identifier into a `$`-escape names no crate.
    assert!(correxxt_crates("_ZN12correxxt$u20$x3barE").is_empty());
    // A legacy written-out name with no `..` after it is no path, so no crate.
    assert!(correxxt_crates("_ZN3foo$LT$correxxt_word$GT$17h0123E").is_empty());
}

/// The library may hold the crates of [`LINKED_CRATES`] and no other crate whose name starts
/// with `correxxt`.
#[test]
fn only_the_linked_crates_are_allowed() {
    assert!(refused_crates("_RNvNtCs1a2b3c4d5e6_12correxxt_api4load4open").is_empty());
    assert!(refused_crates("_RNvNtCs1a2b3c4d5e6_13correxxt_cast4cast7from_u8").is_empty());
    assert_eq!(
        refused_crates("_RNvCsabc_12correxxt_num3add"),
        ["correxxt_num"]
    );
    assert_eq!(
        refused_crates("_ZN8correxxt2ir7compile17h0123456789abcdefE"),
        ["correxxt"]
    );
    assert_eq!(
        refused_crates("_RNvCsabc_15correxxt_apix_x3foo"),
        ["correxxt_apix_x"]
    );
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
