//! A copy of an interpreter whose library is installed, which every later interpreter of the process
//! starts from instead of installing the library again.
//!
//! The process can keep a copy before minting .local, and another with the
//! complete empty-argument .local graph. Each is made only for its own kind
//! of fresh interpreter and read one at a time under its own lock.
//! The copy shares no `Rc` with any interpreter, neither with the one it
//! was made from nor with those made from it, so nothing that an interpreter does or keeps
//! concerns another thread's use of it.
//!
//! An `ObjRef` is no `Send`, so the compiler cannot say of a [`Template`] that it may change threads.
//! A build with `--cfg sendable_refs`, in which it is, checks everything else: each field by its
//! type, and the two that hold `Rc`s, the heap and the programs, part by part where they make
//! their `Rc`s anew ([`Heap::detached`], [`plan::Programs::detached`]).

use correxxt_forks::{Mutex, Order};

use crate::island::Islanded;

use super::*;

/// What [`offer`] keeps: every field of an [`Interp`] that installing the library changes.
pub(crate) struct Template {
    roots: correxxt_core::IdleRoots,
    borrowed: Vec<ObjRef>,
    hash_seed: correxxt_core::HashSeed,
    next_activation_id: u64,
    programs: plan::Programs,
    rexx_class_cache: NameMap<Box<[u8]>, ObjRef>,
    class_lookup_stamp: u64,
    object_model: Option<dispatch::ObjectModel>,
    environment: Option<environment::EnvironmentModel>,
    class_variables: FxHashMap<ObjRef, ObjRef>,
    rexx_package: Option<ObjRef>,
    annotations: FxHashMap<environment::Annotated, ObjRef>,
    library_programs: Vec<ProgramId>,
    library_checks: Option<library_checks::LibraryChecks>,
    library_external_directives: FxHashMap<MethodId, usize>,
    generated_methods: FxHashMap<MethodId, GeneratedMethod>,
    native_externals: FxHashMap<MethodId, &'static dispatch::native::NativeExternal>,
    guarded_externals: rustc_hash::FxHashSet<MethodId>,
    external_packages: FxHashMap<MethodId, InstalledMethodBody>,
    bootstrap_stderr: Option<ObjRef>,
    bootstrap_stdout: Option<ObjRef>,
    route_generation: u64,
    store_generation: u64,
    store_writes: u64,
    reqstr_armed: bool,
    method_bodies: MethodBodies,
    executable_objects: method_rows::MethodRows<ObjRef>,
    special_methods: method_rows::MethodRows<dispatch::AccessScope>,
    hash_kinds: dispatch::hash::HashKinds,
    heap: Heap,
}

pub(crate) enum State {
    Unseen,
    /// One interpreter has installed its library. The next one makes the copy, so a process that
    /// runs only one makes none.
    Once,
    Made(Islanded<Box<Template>>),
}

static STATE: Mutex<State> = Mutex::new(Order::Template, State::Unseen);
static LOCAL_STATE: Mutex<State> = Mutex::new(Order::Template, State::Unseen);

/// Only the unbounded, canonical empty arguments can adopt the complete
/// .local graph. Other argument shapes or limits retain the old order and
/// fresh mint, including its early-refusal semantics. No host argv bytes
/// are retained in either template.
pub(crate) fn local_candidate(interp: &Interp) -> bool {
    interp.heap_limit.is_none()
        && interp.command_words_base == Some(1)
        && interp.command_words.is_empty()
}

fn state_for(local: bool) -> &'static Mutex<State> {
    if local { &LOCAL_STATE } else { &STATE }
}

fn detached(heap: &Heap, local: bool) -> Option<Heap> {
    if local {
        heap.detached_with_local_streams()
    } else {
        heap.detached()
    }
}

/// Makes `interp`, a new one, what the copy holds, where there is one. One that starts meanwhile
/// waits.
pub(crate) fn adopt(interp: &mut Interp, local: bool) -> bool {
    if interp.sim.is_some() || interp.stress_collect || interp.hash_seed_named {
        return false;
    }
    let mut state = state_for(local).lock();
    let kept = match std::mem::replace(&mut *state, State::Once) {
        State::Made(kept) => kept.take(&interp.baton),
        other => {
            *state = other;
            return false;
        }
    };
    // Named here field by field, so that none is kept and then left out.
    let Template {
        roots,
        borrowed,
        hash_seed,
        next_activation_id,
        programs,
        rexx_class_cache,
        class_lookup_stamp,
        object_model,
        environment,
        class_variables,
        rexx_package,
        annotations,
        library_programs,
        library_checks,
        library_external_directives,
        generated_methods,
        native_externals,
        guarded_externals,
        external_packages,
        bootstrap_stderr,
        bootstrap_stdout,
        route_generation,
        store_generation,
        store_writes,
        reqstr_armed,
        method_bodies,
        executable_objects,
        special_methods,
        hash_kinds,
        heap,
    } = &*kept;
    interp.hash_seed = *hash_seed;
    interp.next_activation_id = *next_activation_id;
    interp.programs = programs.detached();
    interp.rexx_class_cache.clone_from(rexx_class_cache);
    interp.class_lookup_stamp = *class_lookup_stamp;
    interp.object_model.clone_from(object_model);
    interp.environment.clone_from(environment);
    interp.class_variables.clone_from(class_variables);
    interp.rexx_package = *rexx_package;
    interp.annotations.clone_from(annotations);
    interp.library_programs.clone_from(library_programs);
    interp.library_checks.clone_from(library_checks);
    interp
        .library_external_directives
        .clone_from(library_external_directives);
    interp.generated_methods.clone_from(generated_methods);
    interp.native_externals.clone_from(native_externals);
    interp.guarded_externals.clone_from(guarded_externals);
    interp.external_packages.clone_from(external_packages);
    interp.bootstrap_stderr = *bootstrap_stderr;
    interp.bootstrap_stdout = *bootstrap_stdout;
    interp.route_generation = *route_generation;
    interp.store_generation = *store_generation;
    interp.store_writes = *store_writes;
    interp.reqstr_armed = *reqstr_armed;
    interp.method_bodies.clone_from(method_bodies);
    interp.executable_objects.clone_from(executable_objects);
    interp.special_methods.clone_from(special_methods);
    interp.hash_kinds.clone_from(hash_kinds);
    interp.heap = heap
        .detached_for_instance(local, &interp.hash_names.shared())
        .expect("a copy of a copy");
    interp.roots.adopt(roots.clone());
    for &object in borrowed {
        interp.borrow_native_handle(object);
    }
    #[cfg(test)]
    ADOPTED.set(ADOPTED.get() + 1);
    *state = State::Made(Islanded::new(kept, &interp.baton));
    true
}

/// Keeps a copy of `interp`, whose library was just installed, if it is the second such one of the
/// process.
pub(crate) fn offer(interp: &Interp, local: bool) {
    // Each field is named, so that a new one is decided on here: kept in the copy, or left as
    // `Interp::new` makes it.
    let Interp {
        _taken_in_turns: _,
        heap,
        roots,
        activity: _,
        key_buffer: _,
        shared_key: _,
        shared_key_for: _,
        shared_tail: _,
        long_tail_hash: _,
        novalue_hooked: _,
        parse_buffers: _,
        text_scratch: _,
        nil_name: _,
        pinned_copies: _,
        installing_managers: _,
        site_hold_count: _,
        text_numbers: _,
        result_buffer: _,
        env: _,
        lookup_timeout: _,
        name_servers: _,
        name_server_timeout: _,
        name_server_attempts: _,
        zone_cache: _,
        library_search: _,
        external_trace: _,
        cwd: _,
        opened_streams: _,
        #[cfg(feature = "ir-view")]
            stepper: _,
        executable: _,
        next_activation_id,
        next_invocation: _,
        programs,
        option_writes: _,
        security_armed: _,
        unasked_run: _,
        options_armed: _,
        plans: _,
        deadline: _,
        clause_countdown: _,
        #[cfg(test)]
            failure_level_roots: _,
        stack: _,
        timer: _,
        baton,
        _closing: _,
        switch: _,
        sim,
        hash_seed,
        slice_deferred: _,
        chunks: _,
        retired_chunks: _,
        constant_chunks: _,
        chunks_refused: _,
        routines_written: _,
        routines_tables: _,
        rexx_class_cache,
        class_lookup_stamp,
        init_memos: _,
        init_pending: _,
        package_locals: _,
        package_local_view: _,
        package_local_miss: _,
        object_model,
        environment,
        class_variables,
        class_packages: _,
        empty_arguments: _,
        rexx_package,
        routine_objects: _,
        library_routine_objects: _,
        internal_routine_objects: _,
        annotations,
        compiled_methods: _,
        method_objects: _,
        method_bodies,
        library_bootstrap: _,
        collections_before_program: _,
        #[cfg(feature = "pinning")]
            pinning: _,
        activities: _,
        library_programs,
        library_checks,
        library_external_directives,
        compiled_method_names: _,
        object_methods: _,
        executable_objects,
        executable_sources: _,
        stem_exposers: _,
        trace_refusal: _,
        traced_variable: _,
        method_flag_writes: _,
        message_outcomes: _,
        settled_records: _,
        unsettled_sends: _,
        started_messages: _,
        unnotified_messages: _,
        generated_methods,
        native_externals,
        guarded_externals,
        global_references: _,
        handle_space: _,
        sim_key: _,
        forked_end: _,
        borrowed_native_handles,
        kept_strings: _,
        kept_names: _,
        kept_holders: _,
        kept_carried: _,
        kept_carried_limit: _,
        libraries: _,
        external_native_code: _,
        termination_thread: _,
        command_handlers: _,
        environments: _,
        main_stays: _,
        default_address: _,
        subcom_aliases: _,
        exits: _,
        clause_exits: _,
        trace_switchable: _,
        boundary_posts: _,
        heap_limit: _,
        heap_over_limit: _,
        heap_raise_above: _,
        call_search: _,
        #[cfg(test)]
            library_open_attempts: _,
        #[cfg(test)]
            executables_rebuilt: _,
        #[cfg(test)]
            panic_at_call_end: _,
        #[cfg(test)]
            fail_native_wait: _,
        #[cfg(test)]
            recall_posted: _,
        #[cfg(test)]
            refuse_socket_reactor: _,
        #[cfg(test)]
            lapse_socket_helper: _,
        #[cfg(test)]
            refuse_socket_helper: _,
        #[cfg(test)]
            replace_lapsed_socket_helper: _,
        library_externals: _,
        external_packages,
        library_codes: _,
        library_routine_owners: _,
        library_code_rows: _,
        library_code_keys: _,
        library_code_routines: _,
        library_routine_codes: _,
        rexx_routine_rows: _,
        classic_routine_entries: _,
        defined_library_codes: _,
        package_routines: _,
        package_routine_codes: _,
        routine_generation: _,
        api_changes_seen: _,
        classic_functions: _,
        classic_subcoms: _,
        special_methods,
        out: _,
        output_lines: _,
        trace: _,
        say_bound: _,
        out_bound: _,
        err_bound: _,
        out_lines: _,
        stress_collect,
        collect_due: _,
        uninit_ready: _,
        processing_uninits: _,
        bootstrap_stderr,
        bootstrap_stdout,
        route_generation,
        store_generation,
        store_writes,
        hash_kinds,
        frameless_classes: _,
        hash_names: _,
        supplier_names: _,
        output_route: _,
        collect_at: _,
        bytes_due: _,
        queue: _,
        input: _,
        standard_transient: _,
        sink_errors: _,
        halts_given: _,
        #[cfg(unix)]
            output_moves: _,
        sinks: _,
        command_words: _,
        command_words_base: _,
        reqstr_armed,
        held_trace_failure: _,
        fresh_concat: _,
        word_index: _,
        forwardings: _,
        lostdigits_armed: _,
        package_entries_traced: _,
        program_path: _,
        required_paths: _,
        shipped_programs: _,
        required_packages: _,
        data_packages: _,
        untranslated: _,
        translate_only: _,
        instance_installs: _,
        pool: _,
        hash_seed_named,
    } = interp;
    if sim.is_some() || *stress_collect || *hash_seed_named {
        return;
    }
    let mut state = state_for(local).lock();
    match &mut *state {
        State::Unseen => *state = State::Once,
        State::Made(_) => {}
        State::Once => {
            let Some(heap) = detached(heap, local) else {
                return;
            };
            *state = State::Made(Islanded::new(
                Box::new(Template {
                    roots: roots.idle(),
                    borrowed: borrowed_native_handles.values().copied().collect(),
                    hash_seed: *hash_seed,
                    next_activation_id: *next_activation_id,
                    programs: programs.detached(),
                    rexx_class_cache: rexx_class_cache.clone(),
                    class_lookup_stamp: *class_lookup_stamp,
                    object_model: object_model.clone(),
                    environment: environment.clone(),
                    class_variables: class_variables.clone(),
                    rexx_package: *rexx_package,
                    annotations: annotations.clone(),
                    library_programs: library_programs.clone(),
                    library_checks: library_checks.clone(),
                    library_external_directives: library_external_directives.clone(),
                    generated_methods: generated_methods.clone(),
                    native_externals: native_externals.clone(),
                    guarded_externals: guarded_externals.clone(),
                    external_packages: external_packages.clone(),
                    bootstrap_stderr: *bootstrap_stderr,
                    bootstrap_stdout: *bootstrap_stdout,
                    route_generation: *route_generation,
                    store_generation: *store_generation,
                    store_writes: *store_writes,
                    reqstr_armed: *reqstr_armed,
                    method_bodies: method_bodies.clone(),
                    executable_objects: executable_objects.clone(),
                    special_methods: special_methods.clone(),
                    hash_kinds: hash_kinds.clone(),
                    heap,
                }),
                baton,
            ));
        }
    }
}

/// See the module. A field left out of the check says why.
#[cfg(sendable_refs)]
const _: fn(&Template) = |template| {
    fn sendable<T: Send>(_: &T) {}
    let Template {
        roots,
        borrowed,
        hash_seed,
        next_activation_id,
        // Checked in `Programs::detached`'s module.
        programs: _,
        rexx_class_cache,
        class_lookup_stamp,
        object_model,
        environment,
        class_variables,
        rexx_package,
        annotations,
        library_programs,
        library_checks,
        library_external_directives,
        generated_methods,
        native_externals,
        guarded_externals,
        external_packages,
        bootstrap_stderr,
        bootstrap_stdout,
        route_generation,
        store_generation,
        store_writes,
        reqstr_armed,
        method_bodies,
        executable_objects,
        special_methods,
        hash_kinds,
        // Checked in `Heap::detached`'s module and `Body::detach`'s.
        heap: _,
    } = template;
    sendable(roots);
    sendable(borrowed);
    sendable(hash_seed);
    sendable(next_activation_id);
    sendable(rexx_class_cache);
    sendable(class_lookup_stamp);
    sendable(object_model);
    sendable(environment);
    sendable(class_variables);
    sendable(rexx_package);
    sendable(annotations);
    sendable(library_programs);
    sendable(library_checks);
    sendable(library_external_directives);
    sendable(generated_methods);
    sendable(native_externals);
    sendable(guarded_externals);
    sendable(external_packages);
    sendable(bootstrap_stderr);
    sendable(bootstrap_stdout);
    sendable(route_generation);
    sendable(store_generation);
    sendable(store_writes);
    sendable(reqstr_armed);
    sendable(method_bodies);
    sendable(executable_objects);
    sendable(special_methods);
    sendable(hash_kinds);
};

#[cfg(test)]
thread_local! {
    /// How many interpreters this thread started from the copy.
    static ADOPTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new interpreter with its library, and whether it started from the copy.
    fn started() -> (Box<Interp>, bool) {
        let before = ADOPTED.get();
        let mut interp = Interp::new();
        assert!(interp.bootstrap_library().is_ok(), "the library installs");
        (interp, ADOPTED.get() > before)
    }

    /// The second interpreter of a process leaves the copy, and all later ones start from it, on
    /// whichever thread, and beside others that did.
    #[test]
    fn every_interpreter_after_the_second_starts_from_the_copy() {
        crate::on_interpreter_thread(|| {
            // Other tests of this process may have started some.
            let _first = started();
            let _second = started();
            let (_third, copied) = started();
            assert!(copied, "the third one");
            assert!(started().1, "one beside another from the copy");
            ((), None)
        });
        crate::on_interpreter_thread(|| {
            assert!(started().1, "one on another thread");
            ((), None)
        });
    }
    #[test]
    fn adopted_packages_share_class_names_but_own_their_entries() {
        crate::on_interpreter_thread(|| {
            let _first = started();
            let _second = started();
            let mut a = Interp::new();
            let mut b = Interp::new();
            assert!(adopt(&mut a, true));
            assert!(adopt(&mut b, true));
            let original = a.package_data(a.rexx_package.unwrap()).unwrap();
            let copy = b.package_data_mut(b.rexx_package.unwrap()).unwrap();
            let (name, class) = original.public_classes.iter().next().unwrap();
            let key: &[u8] = name;
            let (own, _) = copy.classes.get_key_value(key).unwrap();
            let (public, _) = copy.public_classes.get_key_value(key).unwrap();
            assert_eq!(name.as_ptr(), public.as_ptr());
            assert_eq!(own.as_ptr(), public.as_ptr());

            assert_eq!(copy.classes.remove(key), Some(*class));
            assert_eq!(copy.public_classes.get(key), Some(class));
            assert_eq!(original.classes.get(key), Some(class));
            ((), None)
        });
    }

    #[test]
    fn adopted_hash_stores_use_the_adopters_pool_names() {
        crate::on_interpreter_thread(|| {
            let _first = started();
            let _second = started();
            let mut interp = Interp::new();
            assert!(adopt(&mut interp, true));
            let scope = interp.native_class("Table").unwrap();
            let names = interp.hash_names.shared();
            let mut found = false;
            for object in interp.heap.live_objects() {
                if let correxxt_core::Body::Instance { pools, .. } = &object.body {
                    for entry in pools.entries(scope) {
                        for name in names {
                            if entry.name == *name {
                                assert!(std::rc::Rc::ptr_eq(&entry.name, name));
                                found = true;
                            }
                        }
                    }
                }
            }
            assert!(found);
            ((), None)
        });
    }

    /// The post-local copy holds the complete graph before any mint runs
    /// in its adopter, and the copied mutable objects belong to that adopter.
    #[test]
    fn a_canonical_template_copies_pristine_local_objects() {
        crate::on_interpreter_thread(|| {
            let _first = started();
            let _second = started();
            let mut a = Interp::new();
            let mut b = Interp::new();
            assert!(local_candidate(&a));
            assert!(adopt(&mut a, true));
            assert!(adopt(&mut b, true));
            // Check before route lookup can lazily mint an owed entry.
            assert!(a.bootstrap_stdout.is_some());
            assert!(a.bootstrap_stderr.is_some());
            assert!(b.bootstrap_stdout.is_some());
            assert!(b.bootstrap_stderr.is_some());
            // Exercise the first sweep with every adopted root in place.
            a.collect_now();
            b.collect_now();
            let names: &[&[u8]] = &[
                b"SYSCARGS",
                b"STDIN",
                b"STDOUT",
                b"STDERR",
                b"INPUT",
                b"DEBUGINPUT",
                b"OUTPUT",
                b"ERROR",
                b"TRACEOUTPUT",
                b"STDQUE",
            ];
            for name in names {
                assert!(a.local_route(name).unwrap().is_some());
                assert!(b.local_route(name).unwrap().is_some());
            }
            let out_a = a.local_route(b"STDOUT").unwrap().unwrap();
            let out_b = b.local_route(b"STDOUT").unwrap().unwrap();
            let correxxt_core::Body::Instance { native, .. } =
                &mut a.heap.get_mut(out_a).unwrap().body
            else {
                panic!("not an instance");
            };
            let Some(correxxt_core::NativeState::Stream(stream)) = native.as_deref_mut() else {
                panic!("not a stream");
            };
            assert!(stream.local);
            assert_eq!(stream.status, correxxt_core::StreamStatus::Ready);
            stream.local = false;

            let correxxt_core::Body::Instance { native, .. } = &b.heap.get(out_b).unwrap().body
            else {
                panic!("not an instance");
            };
            let Some(correxxt_core::NativeState::Stream(stream)) = native.as_deref() else {
                panic!("not a stream");
            };
            assert!(stream.local);
            assert_eq!(stream.status, correxxt_core::StreamStatus::Ready);

            let mut limited = Interp::new();
            limited.heap_limit = Some(1024);
            assert!(!local_candidate(&limited));
            limited.heap_limit = None;
            limited.command_words.push(b"nondefault".to_vec());
            assert!(!local_candidate(&limited));
            limited.command_words.clear();
            limited.command_words_base = None;
            assert!(!local_candidate(&limited));
            ((), None)
        });
    }
}
