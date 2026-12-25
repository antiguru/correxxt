//! Experimental reference bodies, selected after normal method resolution
//! and clearance. The native dictionary and executable identities do not
//! change. This is a *differential-testing* mode, not transparent substitution
//! for programs running under tracing, security managers or concurrency.

use super::{Failure, Interp, MethodId, ObjRef, Primitive, Resolution};
use crate::{InstalledMethodBody, Loud, Package};
use correxxt_parse::{DirectiveKind, parse_known_program};
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Receiver {
    String,
    Array,
}

struct Reference {
    method: MethodId,
    body: InstalledMethodBody,
    receiver: Receiver,
}

/// The MethodIds, not message spellings, of the original primitives.
/// The program is rooted as part of the library, but no reference directive
/// is installed in a class dictionary or exposed as a public method.
pub(crate) struct ReferenceMethods {
    rows: Vec<Reference>,
    #[cfg(test)]
    hits: usize,
}

const ROWS: &[(&str, &str, &[u8], Receiver)] = &[
    ("String", "REVERSE", b"STRINGREVERSE", Receiver::String),
    ("String", "WORDS", b"STRINGWORDS", Receiver::String),
    ("Array", "ISEMPTY", b"ARRAYISEMPTY", Receiver::Array),
];

impl Interp {
    pub(crate) fn install_reference_methods(&mut self) -> Result<(), Failure> {
        let parsed = parse_known_program(correxxt_lib::REFERENCE_METHODS.to_vec())
            .map_err(|error| Loud::library_source(&format!("reference-methods.rex: {error:?}")))?;
        let parsed = Rc::new(parsed);
        let program = self.programs.insert(Rc::clone(&parsed));
        self.library_programs.push(program);
        // A library program's package is kept by the same GC root walk.
        self.held_package_object(Package::Program(program));
        let mut rows = Vec::new();
        for &(class, name, reference, receiver) in ROWS {
            let class = self
                .classes()
                .lookup(class)
                .expect("reference: native class");
            let (owner, method) = self
                .classes()
                .lookup_instance_method(class, name)
                .expect("reference: native method");
            assert_eq!(owner, class);
            assert!(self.object_model().natives.get(method).is_some());
            let directive = parsed
                .directives
                .iter()
                .position(|directive| {
                    matches!(&directive.kind, DirectiveKind::Method(m)
                        if m.name.eq_ignore_ascii_case(reference) && m.body.is_some())
                })
                .expect("reference: Rexx body");
            rows.push(Reference {
                method,
                body: InstalledMethodBody { program, directive },
                receiver,
            });
        }
        self.reference_methods = Some(ReferenceMethods {
            rows,
            #[cfg(test)]
            hits: 0,
        });
        Ok(())
    }

    pub(super) fn reference_body(
        &mut self,
        resolution: Resolution,
        receiver: ObjRef,
        args: &[Option<ObjRef>],
    ) -> Option<InstalledMethodBody> {
        let row = self
            .reference_methods
            .as_ref()?
            .rows
            .iter()
            .find(|row| row.method == resolution.method)?;
        let body = row.body;
        // Leave native argument checks and borrowed/wrong receiver failures
        // in the native method. Limit the spike to ordinary primitive
        // receivers: subclass hooks, custom methods and mutable external
        // effects are not valid premises for these equations.
        if !args.is_empty()
            || self.library_bootstrap
            || self.running_activation().is_none()
            || self.security_armed
            || !self.method_flag_writes.is_empty()
            || self.trace_switchable
            || self.clause_exits
            || self.external_trace_enabled()
            || self.switch.is_some()
            || self.others_live()
            || !matches!(
                self.trace_mode(),
                crate::trace::TraceMode::NORMAL | crate::trace::TraceMode::OFF
            )
            || !matches!(
                (row.receiver, self.receiver_kind(receiver)),
                (
                    Receiver::String,
                    Ok(Primitive::String | Primitive::SmallInt)
                ) | (Receiver::Array, Ok(Primitive::Array))
            )
        {
            return None;
        }
        #[cfg(test)]
        {
            self.reference_methods.as_mut()?.hits += 1;
        }
        Some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, references: bool, stress: bool) -> (Vec<u8>, Vec<u8>, usize) {
        let source = source.to_owned();
        std::thread::Builder::new()
            .stack_size(crate::INTERPRETER_STACK_BYTES)
            .spawn(move || {
                let mut interp = Interp::new();
                if stress {
                    interp.enable_stress_collect();
                }
                interp.bootstrap_library().expect("library bootstrap");
                if references {
                    interp
                        .install_reference_methods()
                        .expect("reference bodies");
                }
                let parsed = parse_known_program(source.into_bytes()).expect("test program");
                let outcome = interp.run(parsed).expect("run test program");
                assert_eq!(interp.exit_code_for(outcome), 0);
                let hits = interp
                    .reference_methods
                    .as_ref()
                    .map_or(0, |table| table.hits);
                (interp.out, interp.trace, hits)
            })
            .expect("interpreter thread")
            .join()
            .expect("reference run did not panic")
    }

    #[test]
    fn reference_bodies_agree_with_primitives_and_are_actually_entered() {
        let source = r#"
trace off
do i = 0 to 255
  s = 'left' || d2c(i) || 'right'
  say c2x(s~reverse) s~words
  if s~reverse \== reverse(s) | s~words \== words(s) then exit 9
end
say c2x(''~reverse) 'a'~reverse '123'~reverse 123~reverse
long = copies('a ', 200)
numeric digits 2
say long~words words(long)
a = .array~new(8)
say a~isEmpty
a[8] = .nil
say a~isEmpty
a~remove(8)
say a~isEmpty
b = .array~new(2, 3)
say b~isEmpty
b[2,3] = ''
say b~isEmpty
"#;
        let (native, native_trace, off) = run(source, false, false);
        let (written, written_trace, on) = run(source, true, false);
        assert_eq!(native, written);
        assert_eq!(native_trace, written_trace);
        // An independent elementary byte expectation, not a second value from
        // the same native implementation. Neither words nor reverse may
        // treat a multibyte encoding specially.
        for (i, line) in native.split(|byte| *byte == b'\n').take(256).enumerate() {
            let words = if matches!(i, 9 | 32) { 2 } else { 1 };
            assert_eq!(
                line,
                format!("7468676972{i:02X}7466656C {words}").as_bytes()
            );
        }
        assert!(native.ends_with(b"200 200\n1\n0\n1\n1\n0\n"));
        assert_eq!(off, 0);
        // Four calls per byte, four reversals, one count and five emptiness
        // calls. A bypass of the dispatch seam must not pass the comparison.
        assert_eq!(on, 256 * 4 + 4 + 1 + 5);
    }

    #[test]
    fn reference_dispatch_declines_observable_native_paths() {
        let source = r#"
trace off
say 'abc'~reverse
say .loudString~new('abc')~reverse
say .loudArray~new~isEmpty
say .overrideArray~new~isEmpty
say .String~method('REVERSE')~source~items
signal on syntax name bad
say 'abc'~reverse(1)
bad:
say condition('o')~code
signal on syntax name borrowed
c = .Object~subclass('Foreign')
c~define('X', .String~method('REVERSE'))
say c~new~x
borrowed:
say condition('o')~code
trace r
say 'abc'~reverse
trace off
::class loudString subclass String
::method length
  say 'length hook'
  return 0
::class loudArray subclass Array
::method items
  say 'items hook'
  return 3
::class overrideArray subclass Array
::method isEmpty
  return 'override'
"#;
        let (native, native_trace, _) = run(source, false, false);
        let (written, written_trace, on) = run(source, true, false);
        assert_eq!(native, written);
        assert_eq!(native_trace, written_trace);
        assert_eq!(on, 1, "only the first primitive send may substitute");
    }

    #[test]
    fn reference_package_and_temporaries_survive_collection() {
        let source = r#"
trace off
do i = 1 to 3
  s = 'a b' || copies('z', 32) || i
  say s~reverse s~words
  a = .Array~new(8)
  say a~isEmpty
  a[8] = s
  say a~isEmpty
end
"#;
        let (native, native_trace, _) = run(source, false, true);
        let (written, written_trace, on) = run(source, true, true);
        assert_eq!(native, written);
        assert_eq!(native_trace, written_trace);
        assert_eq!(on, 12);
    }
}
