//! What a program's directives say before any of them is installed.

use crate::loaded::LoadedProgram;
use crate::{GeneratedKind, dispatch};
use correxxt_core::ObjRef;
use correxxt_parse::{
    AnnotationTarget, AttributeDirective, AttributeStyle, ClassDirective, ClassRef, Directive,
    DirectiveKind, MethodDirective, Program, SymbolId,
};
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::rc::Rc;

/// Every class this `::CLASS` names: its `SUBCLASS`/`MIXINCLASS` target (one
/// slot, `mixin` telling the two apart), its `METACLASS`, and each entry of
/// its `INHERIT` list.
fn class_references(class: &ClassDirective) -> impl Iterator<Item = &ClassRef> {
    class
        .subclass
        .iter()
        .chain(class.metaclass.iter())
        .chain(class.inherit.iter())
}

// Which stage answers when directives could each refuse a file,
// [`Interp::resolve_directive_library`] is the walk it describes.
// ```text
// ::routine/::method/::attribute EXTERNAL  vs a failing ::CLASS  98.903 rc 158, the EXTERNAL line
// ::routine/::method/::attribute EXTERNAL  vs a ::CLASS cycle    98.903 rc 158, the EXTERNAL line
// ::routine EXTERNAL                       vs ::requires         98.903 rc 158, the EXTERNAL line
// ::annotate routine nosuch                vs a failing ::CLASS  99.945 rc 157, the ::ANNOTATE line
// ::annotate routine nosuch                vs a ::CLASS cycle    99.945 rc 157, the ::ANNOTATE line
// ::annotate routine nosuch                vs ::routine EXTERNAL whichever is FIRST in the file
// ::requires 'nosuch.rex'                  vs a failing ::CLASS  43.901 rc 213, the ::REQUIRES line
// ::requires 'nosuch.rex'                  vs a ::CLASS cycle    98.911 rc 158, the cycle's root
// ::options digits 12                      vs a failing ::CLASS  98.909 rc 158, the ::CLASS line
// ::class q metaclass zzz                  vs a failing ::CLASS  98.908 or 98.909, whichever is first
// ```
// ```text
// ::class a / ::constant kk (1/0) / ::routine r external
//                              'LIBRARY REXX Filespec'                 42.3 rc 214
// ```
// ```text
// ::routine r / ::annotate routine r / ::class a subclass zzznotaclass  98.909 rc 158
// ::class a / ::constant kk (1/0) / ::routine r / ::annotate routine r  42.3 rc 214
// ::routine r / ::annotate routine r / a duplicate ::ROUTINE pair       99.903 rc 157
// ::routine r / ::annotate routine r / a class-less ::constant (1/0)    99.906 rc 157
// ```
/// The `LIBRARY REXX` entry point a directive's `EXTERNAL` names and the `REXX`
/// package does not export -- the one 90.998 is reported for -- or `None` for a
/// directive whose `EXTERNAL` resolves and for one carrying none.
pub(super) fn unresolved_external(kind: &DirectiveKind) -> Option<Vec<u8>> {
    let external = match kind {
        DirectiveKind::Method(method) => dispatch::native::method_external(method),
        DirectiveKind::Attribute(attribute) => dispatch::native::attribute_external(attribute),
        _ => None,
    };
    dispatch::native::unresolved_entry(external.as_ref()).map(<[u8]>::to_vec)
}

/// The classes of the file being installed that a `::CLASS`'s own reference
/// can resolve against: the index of every `::CLASS` the file declares, and
/// the object each of the ones installed so far became.
pub(super) struct FileClasses<'a> {
    pub(super) declared: &'a FxHashMap<Box<[u8]>, usize>,
    pub(super) installed: &'a FxHashMap<usize, ObjRef>,
}

/// `directive`'s own line number and clause text, as a traceback echoes them.
pub(super) fn directive_clause(
    program: &Rc<LoadedProgram>,
    directive: &Directive,
) -> (usize, Vec<u8>) {
    let line = program.source.line_of(directive.clause_span.start);
    let text = program
        .source
        .join_span(directive.clause_span.clone())
        .map_or_else(
            || b"<clause span outside the retained source>".to_vec(),
            |bytes| bytes.into_owned(),
        );
    (line, text)
}

/// The directives this one must be installed after: every class it names
/// that this file also declares, unqualified.
fn class_dependencies<'a>(
    class: &'a ClassDirective,
    declared: &'a FxHashMap<Box<[u8]>, usize>,
) -> impl Iterator<Item = usize> + 'a {
    #[cfg(test)]
    CLASS_DEPENDENCY_VISITS.with(|count| count.set(count.get() + 1));
    class_references(class)
        .filter(|target| target.namespace.is_none())
        .filter_map(|target| declared.get(target.name.as_ref()).copied())
}

/// The order a file's `::CLASS` directives install in: each round takes the
/// first class in source order whose targets declared in the same file are
/// all installed. `Err` is the first class left when no
/// class qualifies, which is the one a cycle blames.
/// ```text
/// blame the LAST ::CLASS directive in the file:
///     directive_constant_blames_the_last_installed_class.rex differs, 105 of 106
/// blame the FIRST ::CLASS directive in the file:
///     directive_constant_expression_blames_the_last_class.rex differs, 105 of 106
/// ```
pub(super) fn class_install_order(
    program: &Program,
    declared: &FxHashMap<Box<[u8]>, usize>,
) -> Result<Vec<usize>, usize> {
    let classes: Vec<usize> = program
        .directives
        .iter()
        .enumerate()
        .filter(|(_, directive)| matches!(directive.kind, DirectiveKind::Class(_)))
        .map(|(index, _)| index)
        .collect();
    // The usual case needs no graph and no heap: every class this file names
    // is already installed by the time its reference appears in source order.
    if classes.iter().all(|&index| {
        let DirectiveKind::Class(class) = &program.directives[index].kind else {
            unreachable!("only classes are in the class order");
        };
        class_dependencies(class, declared).all(|target| target < index)
    }) {
        return Ok(classes);
    }

    resolve_class_order(program, declared, &classes)
}

#[derive(Default)]
struct ClassNode {
    /// References whose target has not been credited as installed. Keep
    /// repeated references as separate edges, decrementing each in turn.
    unmet: usize,
    dependents: Vec<usize>,
    /// Whether this class index was installed (a duplicate of its name may
    /// already have credited it without installing it).
    installed: bool,
    credited: bool,
}

/// Stable topological order with source position as the ready-set priority.
/// The class list is sorted: a dense class ordinal can find a referenced
/// directive by binary search, without scratch space for non-class directives.
/// O((V + E) log V) work for V classes and E local references.
fn resolve_class_order(
    program: &Program,
    declared: &FxHashMap<Box<[u8]>, usize>,
    classes: &[usize],
) -> Result<Vec<usize>, usize> {
    let mut nodes: Vec<ClassNode> = (0..classes.len()).map(|_| ClassNode::default()).collect();
    let mut ready = BinaryHeap::new();
    for (ordinal, &index) in classes.iter().enumerate() {
        let DirectiveKind::Class(class) = &program.directives[index].kind else {
            unreachable!("only classes are in the class order");
        };
        for target in class_dependencies(class, declared) {
            let target = classes
                .binary_search(&target)
                .expect("the declared table contains class directive indexes");
            nodes[ordinal].unmet += 1;
            nodes[target].dependents.push(ordinal);
        }
        if nodes[ordinal].unmet == 0 {
            ready.push(Reverse(ordinal));
        }
    }

    let unique = declared.len() == classes.len();
    let mut order = Vec::with_capacity(classes.len());
    while let Some(Reverse(ordinal)) = ready.pop() {
        let index = classes[ordinal];
        nodes[ordinal].installed = true;
        order.push(index);

        // If a duplicate name were installed, the old resolver set the bit
        // of the *first* directive declaring that name. Preserve this even
        // when the first directive itself is waiting; credit each name only
        // once, to discharge the same dependency edges as before.
        let credited = if unique {
            ordinal
        } else {
            let DirectiveKind::Class(class) = &program.directives[index].kind else {
                unreachable!("only classes are in the class order");
            };
            let name = class.name.to_ascii_uppercase();
            let first = declared[name.as_slice()];
            classes
                .binary_search(&first)
                .expect("the declared table contains class directive indexes")
        };
        if !nodes[credited].credited {
            nodes[credited].credited = true;
            for dependent in std::mem::take(&mut nodes[credited].dependents) {
                let unmet = &mut nodes[dependent].unmet;
                *unmet -= 1;
                if *unmet == 0 {
                    ready.push(Reverse(dependent));
                }
            }
        }
    }

    // Removing each ready class from the old resolver left the other
    // classes in their original order. On a cycle, blame the first that is
    // still uninstalled, not necessarily a member of the cycle.
    match nodes.iter().position(|node| !node.installed) {
        Some(ordinal) => Err(classes[ordinal]),
        None => Ok(order),
    }
}

#[cfg(test)]
thread_local! {
    /// How often the resolver visits a class's references. In particular,
    /// this counts even a class whose first unsatisfied reference ends the scan.
    static CLASS_DEPENDENCY_VISITS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// The dictionary keys a `::METHOD` directive claims, each with what a send
/// reaching it runs.
pub(super) fn method_dictionary_keys(
    method: &MethodDirective,
) -> Vec<(Vec<u8>, Option<GeneratedKind>)> {
    let upper = method.name.to_ascii_uppercase();
    if method.delegate.is_some() {
        let delegate = Some(GeneratedKind::Delegate);
        if method.attribute {
            vec![(accessor_setter_name(&upper), delegate), (upper, delegate)]
        } else {
            vec![(upper, delegate)]
        }
    } else if method.attribute {
        let setter = accessor_setter_name(&upper);
        let (get, set) = if method.abstract_ {
            (Some(GeneratedKind::Abstract), Some(GeneratedKind::Abstract))
        } else if method.external.is_some() {
            (None, None)
        } else {
            (Some(GeneratedKind::Getter), Some(GeneratedKind::Setter))
        };
        vec![(upper, get), (setter, set)]
    } else if method.abstract_ {
        vec![(upper, Some(GeneratedKind::Abstract))]
    } else {
        vec![(upper, None)]
    }
}

/// The dictionary keys an `::ATTRIBUTE` directive claims -- the plain name
/// for a getter, the name with `=` appended for a setter, both for the
/// default (neither `GET` nor `SET`) style.
pub(super) fn attribute_dictionary_keys(
    attribute: &AttributeDirective,
) -> Vec<(Vec<u8>, Option<GeneratedKind>)> {
    let upper = attribute.name.to_ascii_uppercase();
    let setter_name = accessor_setter_name(&upper);
    let generated = if attribute.abstract_ {
        Some(GeneratedKind::Abstract)
    } else if attribute.delegate.is_some() {
        Some(GeneratedKind::Delegate)
    } else if attribute.external.is_some() || attribute.body.is_some() {
        None
    } else {
        // The one place what an accessor is depends on which half of the pair
        // it is.
        Some(GeneratedKind::Getter)
    };
    // The setter's half of that one place.
    let setter = match generated {
        Some(GeneratedKind::Getter) => Some(GeneratedKind::Setter),
        other => other,
    };
    match attribute.style {
        AttributeStyle::Both => vec![(upper, generated), (setter_name, setter)],
        AttributeStyle::Get => vec![(upper, generated)],
        AttributeStyle::Set => vec![(setter_name, setter)],
    }
}

/// The dictionary keys one member directive claims, each with the side it
/// claims them on -- `true` for the class dictionary.
pub(super) fn member_dictionary_keys(kind: &DirectiveKind) -> Vec<(Vec<u8>, bool)> {
    match kind {
        DirectiveKind::Method(method) => method_dictionary_keys(method)
            .into_iter()
            .map(|(name, _)| (name, method.class_method))
            .collect(),
        DirectiveKind::Attribute(attribute) => attribute_dictionary_keys(attribute)
            .into_iter()
            .map(|(name, _)| (name, attribute.class_method))
            .collect(),
        DirectiveKind::Constant(constant) => {
            let upper = constant.name.to_ascii_uppercase();
            vec![(upper.clone(), false), (upper, true)]
        }
        _ => Vec::new(),
    }
}

/// Which directives each `::CLASS` in `program` owns, keyed by that
/// `::CLASS`'s own index and in source order within a class.
pub(super) fn class_members(program: &Program) -> FxHashMap<usize, Vec<usize>> {
    let mut members: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
    let mut current: Option<usize> = None;
    for (index, directive) in program.directives.iter().enumerate() {
        // A synthetic directive belongs to no class -- see the skip in
        // `Interp::install_directives`, which carries why an empty clause
        // span is what tells one from a written directive. This one is what
        // keeps a loaded file's main section out of that file's last class.
        if directive.clause_span.is_empty() {
            continue;
        }
        match &directive.kind {
            DirectiveKind::Class(_) => current = Some(index),
            DirectiveKind::Method(_) | DirectiveKind::Attribute(_) | DirectiveKind::Constant(_) => {
                if let Some(class) = current {
                    members.entry(class).or_default().push(index);
                }
            }
            _ => {}
        }
    }
    members
}

/// What an `::ANNOTATE` names, as the first install walk can express it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(super) enum AnnotatedSite {
    /// `::ANNOTATE PACKAGE`, which names the running package and no
    /// directive.
    Package,
    /// The `::CLASS` or `::ROUTINE` directive named.
    Directive(usize),
    /// One dictionary entry of a method-shaped directive: the directive that
    /// declares it and the name it is filed under.
    Member(usize, Box<[u8]>),
}

/// An `::ANNOTATE` target the accumulated package does not hold: the
/// keyword's own spelling for the message, and the name that resolved to
/// nothing.
pub(super) struct MissingTarget<'a> {
    pub(super) kind: &'static str,
    pub(super) name: &'a [u8],
}

/// Whether a member directive's methods are the *attribute* methods
/// `::ANNOTATE ATTRIBUTE` will accept.
fn is_attribute_method(kind: &DirectiveKind) -> bool {
    match kind {
        DirectiveKind::Attribute(_) => true,
        DirectiveKind::Method(method) => method.attribute,
        _ => false,
    }
}

/// The target of an annotation: which directives an `::ANNOTATE`
/// annotates, or the target it could not find.
pub(super) fn annotation_target<'a>(
    program: &Program,
    target: &'a AnnotationTarget,
    current_class: Option<usize>,
    claimed: &FxHashMap<(Option<usize>, bool, Vec<u8>), usize>,
    declared_classes: &FxHashMap<Vec<u8>, usize>,
    declared_routines: &FxHashMap<Vec<u8>, usize>,
) -> Result<Vec<AnnotatedSite>, MissingTarget<'a>> {
    // The instance methods come before the class methods.
    let member = |name: &[u8]| -> Option<usize> {
        [false, true]
            .into_iter()
            .find_map(|side| claimed.get(&(current_class, side, name.to_vec())).copied())
    };
    // One half of an accessor pair, on the side asked and only where the
    // directive that claimed the name is an attribute directive.
    let accessor = |name: &[u8], side: bool| -> Option<usize> {
        let directive = claimed
            .get(&(current_class, side, name.to_vec()))
            .copied()?;
        is_attribute_method(&program.directives[directive].kind).then_some(directive)
    };
    match target {
        AnnotationTarget::Package => Ok(vec![AnnotatedSite::Package]),
        AnnotationTarget::Class(name) => declared_classes
            .get(&name.to_vec())
            .map(|index| vec![AnnotatedSite::Directive(*index)])
            .ok_or(MissingTarget {
                kind: "class",
                name,
            }),
        AnnotationTarget::Routine(name) => declared_routines
            .get(&name.to_vec())
            .map(|index| vec![AnnotatedSite::Directive(*index)])
            .ok_or(MissingTarget {
                kind: "routine",
                name,
            }),
        AnnotationTarget::Method(name) => member(name)
            .map(|index| vec![AnnotatedSite::Member(index, name.clone())])
            .ok_or(MissingTarget {
                kind: "method",
                name,
            }),
        AnnotationTarget::Constant(name) => member(name)
            .filter(|index| matches!(program.directives[*index].kind, DirectiveKind::Constant(_)))
            .map(|index| vec![AnnotatedSite::Member(index, name.clone())])
            .ok_or(MissingTarget {
                kind: "constant",
                name,
            }),
        AnnotationTarget::Attribute(name) => {
            let setter: Box<[u8]> = accessor_setter_name(name).into();
            let mut found = Vec::new();
            for side in [false, true] {
                for half in [name, &setter] {
                    if let Some(index) = accessor(half, side) {
                        found.push(AnnotatedSite::Member(index, half.clone()));
                    }
                }
                if !found.is_empty() {
                    break;
                }
            }
            if found.is_empty() {
                return Err(MissingTarget {
                    kind: "attribute",
                    name,
                });
            }
            Ok(found)
        }
    }
}

/// The dictionary key of a generated setter: the getter's key with `=`
/// appended.
pub(crate) fn accessor_setter_name(upper: &[u8]) -> Vec<u8> {
    let mut setter = upper.to_vec();
    setter.push(b'=');
    setter
}

/// The variable a generated accessor reads and writes: the directive's name
/// **as written**, which is not the accessor's own dictionary key.
pub(super) fn accessor_variable(kind: &DirectiveKind) -> Option<&[u8]> {
    match kind {
        DirectiveKind::Attribute(attribute) => Some(&attribute.name),
        DirectiveKind::Method(method) => Some(&method.name),
        _ => None,
    }
}

/// The variable a `DELEGATE` method reads to find its target: the directive's
/// `DELEGATE` symbol, **not** the directive's own name.
pub(super) fn delegate_variable(kind: &DirectiveKind) -> Option<SymbolId> {
    match kind {
        DirectiveKind::Attribute(attribute) => attribute.delegate,
        DirectiveKind::Method(method) => method.delegate,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustc_hash::FxHashSet;

    fn declared_classes(program: &Program) -> FxHashMap<Box<[u8]>, usize> {
        let mut declared = FxHashMap::default();
        for (index, directive) in program.directives.iter().enumerate() {
            if let DirectiveKind::Class(class) = &directive.kind {
                declared
                    .entry(class.name.to_ascii_uppercase().into_boxed_slice())
                    .or_insert(index);
            }
        }
        declared
    }

    /// Reference model of the previous algorithm: keep the remaining list
    /// in source order, and repeatedly remove its first ready class. This
    /// deliberately does not share the graph or ready-set implementation.
    fn scan_order(
        program: &Program,
        declared: &FxHashMap<Box<[u8]>, usize>,
    ) -> Result<Vec<usize>, usize> {
        let mut pending: Vec<_> = program
            .directives
            .iter()
            .enumerate()
            .filter_map(|(index, directive)| match &directive.kind {
                DirectiveKind::Class(class) => Some((index, class)),
                _ => None,
            })
            .collect();
        let mut installed = FxHashSet::default();
        let mut order = Vec::new();
        while !pending.is_empty() {
            let Some(next) = pending.iter().position(|(_, class)| {
                class_dependencies(class, declared).all(|target| installed.contains(&target))
            }) else {
                return Err(pending[0].0);
            };
            let (index, class) = pending.remove(next);
            order.push(index);
            let first = program
                .directives
                .iter()
                .position(|directive| match &directive.kind {
                    DirectiveKind::Class(first) => first.name.eq_ignore_ascii_case(&class.name),
                    _ => false,
                });
            installed.insert(first.expect("the class is in the directives"));
        }
        Ok(order)
    }

    #[test]
    fn class_order_matches_first_ready_scan_on_all_small_single_edge_graphs() {
        let mut program = correxxt_parse::parse_program(
            b"::class a\n::method m\n::class b\n::class c\n::routine r\n::class d\n".to_vec(),
        )
        .expect("class directives parse");
        let names = [b"A", b"B", b"C", b"D"];
        let declared = declared_classes(&program);
        // Each class can have no local parent, or any of four classes as
        // parent, itself included. Cover every such graph, including cycles
        // and cycles with a blocked class listed ahead of the cycle.
        for graph in 0usize..5usize.pow(4) {
            let mut digits = graph;
            for directive in &mut program.directives {
                if let DirectiveKind::Class(class) = &mut directive.kind {
                    let parent = digits % 5;
                    digits /= 5;
                    class.subclass = names.get(parent).map(|name| ClassRef {
                        namespace: None,
                        name: name.to_vec().into_boxed_slice(),
                    });
                }
            }
            assert_eq!(
                class_install_order(&program, &declared),
                scan_order(&program, &declared),
                "graph {graph}"
            );
        }
    }

    #[test]
    fn class_order_matches_scan_for_duplicates_and_multiple_references() {
        // The second A can make B ready and B can make the first A ready.
        // C references B more than once, so both edges must be discharged,
        // and names qualified by a namespace or absent locally do not
        // constrain this order.
        let mut program = correxxt_parse::parse_program(
            b"::class a subclass b\n::class b subclass a\n::class x\n\
              ::class c subclass b metaclass b inherit b external\n\
              ::class d subclass ns:b\n"
                .to_vec(),
        )
        .expect("class directives parse");
        // Normal translation refuses duplicate names before the order is
        // requested. Supply the duplicate here to test the resolver's
        // behavior rather than the parser's refusal.
        let DirectiveKind::Class(class) = &mut program.directives[2].kind else {
            panic!("the third directive is a class");
        };
        class.name = b"A".to_vec().into_boxed_slice();
        let declared = declared_classes(&program);
        assert_eq!(
            class_install_order(&program, &declared),
            scan_order(&program, &declared)
        );
    }

    #[test]
    fn class_order_does_not_rescan_waiting_classes() {
        use std::fmt::Write as _;
        for n in [32, 128] {
            let mut text = String::new();
            for i in 0..n {
                writeln!(&mut text, "::class leaf{i} subclass base{i}").unwrap();
            }
            for i in 0..n {
                writeln!(&mut text, "::class base{i}").unwrap();
            }
            let program = correxxt_parse::parse_program(text.into_bytes()).unwrap();
            let declared = declared_classes(&program);
            CLASS_DEPENDENCY_VISITS.with(|count| count.set(0));
            let order = class_install_order(&program, &declared).unwrap();
            let expected: Vec<_> = (0..n).flat_map(|i| [i + n, i]).collect();
            assert_eq!(order, expected);
            let visits = CLASS_DEPENDENCY_VISITS.with(std::cell::Cell::get);
            assert!(visits <= 4 * n, "{visits} visits for {} classes", 2 * n);
        }
    }
}
