//! The table of symbols.

use correxxt_parse::SymbolTable;

#[test]
fn ids_are_dense_and_the_case_of_a_spelling_does_not_count() {
    let mut symbols = SymbolTable::default();
    let names = ["ALPHA", "beta", "Gamma", "DELTA", "epsilon"];
    let ids: Vec<_> = names.iter().map(|name| symbols.intern(name)).collect();
    for (index, (id, name)) in ids.iter().zip(names).enumerate() {
        assert_eq!(id.index(), index);
        assert_eq!(symbols.name(*id), name.to_ascii_uppercase());
    }
    assert_eq!(symbols.intern("BETA"), ids[1]);
    assert_eq!(symbols.len(), names.len());
}
