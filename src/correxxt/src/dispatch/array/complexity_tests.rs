//! Deterministic slot-work checks through the Rexx interpreter.

/// Each execution gets its own thread-local counters.
fn run(source: String) -> (String, usize, usize, usize) {
    run_with_gc(source, false)
}

fn run_with_gc(source: String, collect_every_alloc: bool) -> (String, usize, usize, usize) {
    std::thread::Builder::new()
        .stack_size(crate::INTERPRETER_STACK_BYTES)
        .spawn(move || {
            let outcome = crate::execute_on(
                b"/array-work.rex",
                source.into_bytes(),
                collect_every_alloc,
                crate::Invocation::none(),
                Some(crate::INTERPRETER_STACK_BYTES),
            );
            assert_eq!(outcome.exit_code, 0, "{:?}", outcome.stderr);
            assert!(outcome.stderr.is_empty());
            (
                String::from_utf8(outcome.stdout).expect("ASCII output"),
                super::slots_copied(),
                super::SLOTS_VISITED.with(std::cell::Cell::get),
                super::CACHED_LAST_READS.with(std::cell::Cell::get),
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
            let (output, copied, visited, _) = run(source);
            let count = (n - 1) / stride + 1;
            let sum = count + stride * count * (count - 1) / 2;
            assert_eq!(output, format!("{count} {sum}\n{count} {sum}\n"));
            assert!(copied <= 2 * n, "{copied} slots copied at size {n}");
            assert_eq!(visited, 2 * n, "slots visited at size {n}");
        }
    }
}

#[test]
fn next_and_previous_keep_queue_and_multidimensional_indexing() {
    let (output, _, _, _) = run("q = .queue~of('a', 'b', 'c')\n\
         say q~next(1) q~previous(999) (q~previous(1) == .nil)\n\
         g = .array~new(2, 3)\n\
         g[2, 1] = .nil; g[1, 3] = 'last'\n\
         say g~next(1, 1)~makeString('L', ',') g~next(2, 1)~makeString('L', ',')\n\
         say g~previous(1, 3)~makeString('L', ',') g~previous(3, 1)~makeString('L', ',')\n\
         say (g~next(3, 1) == .nil) (g~previous(2, 1) == .nil)\n"
        .to_owned());
    assert_eq!(output, "2 3 1\n2,1 1,3\n2,1 1,3\n1 1\n");
}

#[test]
fn last_and_last_item_read_cached_position_on_sparse_arrays() {
    for n in [16384, 32768] {
        let source = format!(
            "a = .array~new({n})\n\
             a[2] = .nil; a[4] = 'last'\n\
             do 16; say a~last a~lastItem; end\n\
             a~remove(4)\n\
             say a~last (a~lastItem == .nil)\n\
             a~remove(2)\n\
             say (a~last == .nil) (a~lastItem == .nil)\n\
             say (a~first == .nil) (a~firstItem == .nil)\n"
        );
        let (output, copied, visited, cached) = run(source);
        assert_eq!(output, "4 last\n".repeat(16) + "2 1\n1 1\n1 1\n");
        assert_eq!(cached, 36, "every last query uses the cached position");
        assert_eq!(
            visited, 0,
            "even first/firstItem do not scan an empty array"
        );
        assert_eq!(copied, 0);
    }
}

#[test]
fn array_item_search_early_matches_do_not_copy_the_collection() {
    for n in [4096, 8192] {
        let source = format!(
            "a = .array~new({n})\n\
             a~fill('rest'); a[1] = 'needle'; a[2] = '2'\n\
             say a~hasItem('needle') a~index('needle') a~hasItem(2) a~index(2)\n"
        );
        let (output, copied, visited, _) = run(source);
        assert_eq!(output, "1 1 1 2\n");
        assert_eq!(copied, 0, "no snapshot for these comparisons");
        assert_eq!(visited, 6, "only the prefix is visited");
    }
}

#[test]
fn array_item_search_keeps_strict_equality_and_multidimensional_order() {
    let (output, _, _, _) = run(r#"a = .array~of('1.0', '1', , .nil, 'last')
say a~index(1) a~index('1.0') a~index('last') (a~index('missing') == .nil) a~index(.nil)
b = .array~new(2, 3)
b[2, 2] = 7; b[1, 3] = 7
say b~hasItem(7) b~index(7)~makeString('L', ',')
say (.array~new(10)~index(.nil) == .nil)
"#
    .to_owned());
    assert_eq!(output, "2 1 5 1 4\n1 2,2\n1\n");
}

#[test]
fn array_item_search_snapshots_before_user_equality_or_request() {
    // The user-defined == or REQUEST empties the receiver during a miss,
    // but later items in the original snapshot still participate in the
    // search. The REQUEST example reaches the fallback after a primitive
    // prefix, not at the first slot.
    let (output, _, _, _) = run_with_gc(
        r#"do method over 'hasItem', 'index'
  a = .array~of('prefix', 'needle')
  say a~send(method, .wanted~new(a)) a~items
  b = .array~of('prefix')
  b~append(.converting~new(b))
  b~append('needle')
  say b~send(method, 'needle') b~items
end
exit
::class wanted
::method init
  expose target
  use arg target
::method '=='
  expose target
  use arg value
  target~empty
  return value == 'needle'
::class converting
::method init
  expose target
  use arg target
::method request
  expose target
  target~empty
  return 'miss'
"#
        .to_owned(),
        true,
    );
    assert_eq!(output, "1 0\n1 0\n2 0\n3 0\n");
}

#[test]
fn remove_item_early_match_does_not_copy_array() {
    for n in [4096, 8192] {
        let source = format!(
            "a = .array~new({n})\n\
             a~fill('rest')\n\
             do 32; a[1] = 'needle'; say a~removeItem('needle') a~hasIndex(1); end\n\
             say a~items a[{n}]\n"
        );
        let (output, copied, visited, _) = run(source);
        assert_eq!(
            output,
            "needle 0\n".repeat(32) + &format!("{} rest\n", n - 1)
        );
        assert_eq!(copied, 0, "array slots copied at size {n}");
        assert_eq!(visited, 32, "only the first slot per call");
    }
}

#[test]
fn remove_item_falls_back_to_original_slot_offsets() {
    let (output, _, _, _) = run_with_gc(
        r#"a = .array~of('prefix')
a~append(.converting~new(a))
a~append('needle' || copies('x', 40))
say a~removeItem('needle' || copies('x', 40))~length a~items
q = .queue~of('first', 'second', 'third')
say q~removeItem('second') q~items q[2]
exit
::class converting
::method init
  expose target
  use arg target
::method request
  expose target
  target~empty
  do 50; junk = copies('y', 64); end
  return 'miss'
"#
        .to_owned(),
        true,
    );
    assert_eq!(output, "46 0\nsecond 2 third\n");
}
