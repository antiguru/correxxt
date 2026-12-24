//! Deterministic slot-work checks through the Rexx interpreter.

/// Each execution gets its own thread-local counters.
fn run(source: String) -> (String, usize, usize) {
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let outcome = crate::execute_on(
                b"/array-work.rex",
                source.into_bytes(),
                false,
                crate::Invocation::none(),
                Some(crate::INTERPRETER_STACK_BYTES),
            );
            assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
            assert!(outcome.stderr.is_empty());
            (
                String::from_utf8(outcome.stdout).expect("ASCII output"),
                super::slots_copied(),
                super::SLOTS_VISITED.with(std::cell::Cell::get),
            )
        })
        .expect("interpreter thread")
        .join()
        .expect("the run did not panic")
}

#[test]
fn next_and_previous_visit_only_the_gap() {
    // The dense traversal takes one visit per step in either direction.
    // The sparse traversal takes one visit per slot over the whole walk,
    // including the holes. No step needs to copy the list of occupied slots.
    for stride in [1, 7] {
        for n in [1024, 2048] {
            let source = format!(
                "a = .array~new({n})\n\
                 do i = 1 to {n} by {stride}; a[i] = i; end\n\
                 do direction over 'F', 'B'\n\
                   if direction == 'F' then i = a~first; else i = a~previous({past})\n\
                   count = 0; total = 0\n\
                   do while i \\== .nil\n\
                     count += 1; total += i\n\
                     if direction == 'F' then i = a~next(i); else i = a~previous(i)\n\
                   end\n\
                   say count total\n\
                 end\n",
                past = n + 1
            );
            let (output, copied, visited) = run(source);
            let count = (n - 1) / stride + 1;
            let sum = count + stride * count * (count - 1) / 2;
            assert_eq!(output, format!("{count} {sum}\n{count} {sum}\n"));
            assert!(copied <= 2 * n, "{copied} slots copied at size {n}");
            assert_eq!(visited, 2 * n - 1, "slots visited at size {n}");
        }
    }
}

#[test]
fn next_and_previous_keep_queue_and_multidimensional_indexing() {
    let (output, _, _) = run("q = .queue~of('a', 'b', 'c')\n\
         say q~next(1) q~previous(999) (q~previous(1) == .nil)\n\
         g = .array~new(2, 3)\n\
         g[2, 1] = .nil; g[1, 3] = 'last'\n\
         say g~next(1, 1)~makeString('L', ',') g~next(2, 1)~makeString('L', ',')\n\
         say g~previous(1, 3)~makeString('L', ',') g~previous(3, 1)~makeString('L', ',')\n\
         say (g~next(3, 1) == .nil) (g~previous(2, 1) == .nil)\n"
        .to_owned());
    assert_eq!(output, "2 3 1\n2,1 1,3\n2,1 1,3\n1 1\n");
}
