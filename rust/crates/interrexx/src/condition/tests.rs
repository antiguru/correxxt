/// **A SYNTAX condition object's entries survive the allocations that
/// build it.** Under a collection at every allocation, `MESSAGE`,
/// `ERRORTEXT` and `PROGRAM` read back as under none; the oracle prints
/// the same line. Each of those is long enough to live in the arena, where
/// `CODE` is not, which is why reading `CODE` alone could not see a
/// missing root.
use interrexx_inventory::errors::expand;
#[test]
fn a_syntax_condition_objects_entries_survive_a_collection_at_every_allocation() {
    let text = b"signal on syntax\n\
        y = 1/0\n\
        exit\n\
        syntax:\n\
        c = condition('O')\n\
        say c~code '|' c~message '|' c~errortext '|' (c~program == .context~package~name)\n"
        .to_vec();
    let name = "/tmp/condition_entries.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        expand("42.3 | ⟨42.3⟩ | ⟨42⟩ | 1\n")
    );
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// **A `CALL ON` handler's condition object is a root for as long as the
/// handler runs**, a routine it calls included, once the trap queue has
/// handed it to the handler's activation. The stdout is the oracle's; the
/// output before the nested call is what gives a collection somewhere to
/// fall between the handover and the read.
#[test]
fn a_call_on_handlers_condition_object_survives_a_collection_at_every_allocation() {
    let text = b"call on error name onerror\n\
        \"sh -c 'exit 3'\"\n\
        exit\n\
        onerror:\n\
        say 'a command condition'\n\
        call report\n\
        return\n\
        report:\n\
        o = condition('O')\n\
        say o~class~id\n\
        return\n"
        .to_vec();
    let name = "/tmp/handler_condition.rex";
    let plain = crate::run_program(name, text.clone(), crate::Invocation::none());
    assert_eq!(
        plain.exit_code,
        0,
        "{}",
        String::from_utf8_lossy(&plain.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&plain.stdout),
        "a command condition\nDirectory\n"
    );
    let swept = crate::run_program_collect_every_alloc(name, text, crate::Invocation::none());
    assert_eq!(swept.exit_code, plain.exit_code);
    assert_eq!(swept.stdout, plain.stdout);
    assert_eq!(swept.stderr, plain.stderr);
    assert!(swept.collections > 0, "the stress mode did not collect");
}

/// A fresh loop condition remains readable after its trace line allocates.
#[test]
fn a_traced_loop_condition_keeps_its_fresh_concatenation() {
    let text = b"signal on syntax\ntrace r\ndo while ('badvalue' || 'badvalue')\n  nop\nend\nexit\nsyntax:\ntrace off\nsay condition('O')~code condition('O')~additional[1]\n".to_vec();
    let plain = crate::run_program(
        "/tmp/rooted-loop.rex",
        text.clone(),
        crate::Invocation::none(),
    );
    assert_eq!(plain.exit_code, 0);
    assert_eq!(plain.stdout, b"34.3 badvaluebadvalue\n");
    let stressed = crate::run_program_collect_every_alloc(
        "/tmp/rooted-loop.rex",
        text,
        crate::Invocation::none(),
    );
    assert!(stressed.collections > 0);
    assert_eq!(stressed.stdout, plain.stdout);
    assert_eq!(stressed.stderr, plain.stderr);
    assert_eq!(stressed.exit_code, plain.exit_code);
}

/// The two-element control can retain its next element as the current receiver.
#[test]
fn a_truth_conversion_keeps_the_fresh_array_answer() {
    truth_array_conversion(2);
}

/// A later element remains live after an earlier return replaces the exit-value root.
#[test]
fn a_truth_conversion_keeps_the_third_fresh_array_element() {
    truth_array_conversion(3);
}

fn truth_array_conversion(parts: usize) {
    // Each OBJECTNAME return replaces the global exit-value root. Three elements
    // leave one future receiver across the second element's allocation.
    let elements = vec![".part~new"; parts].join(", ");
    let text = format!("signal on syntax\na = .array~of(.comp~new)\nsay a~hasItem(.comp~new)\nexit\nsyntax:\nsay condition('O')~code condition('O')~additional[1]\n::class comp\n::method '=='\nreturn .array~of({elements})\n::class part\n::method objectName\nx = copies('x', 100)\nreturn 'A'\n").into_bytes();
    let plain = crate::run_program(
        "/tmp/rooted-truth.rex",
        text.clone(),
        crate::Invocation::none(),
    );
    assert_eq!(plain.exit_code, 0);
    assert_eq!(
        plain.stdout,
        format!("34.901 {}\n", vec!["A"; parts].join("\n")).as_bytes()
    );
    let stressed = crate::run_program_collect_every_alloc(
        "/tmp/rooted-truth.rex",
        text,
        crate::Invocation::none(),
    );
    assert!(stressed.collections > 0);
    assert_eq!(stressed.stdout, plain.stdout);
    assert_eq!(stressed.stderr, plain.stderr);
    assert_eq!(stressed.exit_code, plain.exit_code);
}

/// **A send made again leaves the activity's failed-send lists consistent.**
/// Each case runs a program on an interpreter thread of its own and prints
/// its rc and stdout, then what that thread's lists held where a send made
/// again joined or left them: a message in both the pause line's list and
/// the paused code's list would be settled, and its targets notified, twice,
/// and a waiting entry left for a dropped send would keep its object alive
/// and could settle it again (`r[class.message.send.settled.again]`).
#[test]
fn a_send_made_again_leaves_the_failed_send_lists_consistent() {
    datadriven::walk("src/condition/send_lists_cases", |file| {
        file.run(|case| {
            assert_eq!(case.directive, "run", "{}", case.directive);
            let text = case.input.as_bytes().to_vec();
            let (outcome, lists) = std::thread::Builder::new()
                .stack_size(crate::INTERPRETER_STACK_BYTES)
                .spawn(move || {
                    let outcome = crate::execute_on(
                        b"/tmp/send_lists.rex",
                        text,
                        false,
                        crate::Invocation::none(),
                        Some(crate::INTERPRETER_STACK_BYTES),
                    );
                    (outcome, super::send_lists_observer::take())
                })
                .expect("the interpreter thread")
                .join()
                .expect("the run did not panic");
            format!(
                "rc {}\n{}pause line resends {}, in both lists {}\n\
                 superseded sends {}, waiting entries left {}\n",
                outcome.exit_code,
                String::from_utf8_lossy(&outcome.stdout),
                lists.pause_resends,
                lists.pause_in_both,
                lists.superseded,
                lists.superseded_waiting,
            )
        });
    });
}
