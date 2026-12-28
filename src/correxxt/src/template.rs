//! A copy of an interpreter whose library is installed, which the next interpreter of the same
//! thread starts from instead of installing the library again.
//!
//! The copy and the interpreter made from it share `Rc`s. That is sound while only one of them is
//! in use: a [`Lease`] keeps the copy from being read until that interpreter has dropped, so an
//! interpreter that starts inside a call of another one installs its library itself.

use std::cell::{Cell, RefCell};

use super::*;

/// What [`offer`] keeps: every field of an [`Interp`] that installing the library changes.
struct Template {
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

enum State {
    Unseen,
    /// One interpreter has installed its library on this thread. The next one makes the copy, so a
    /// thread that runs only one makes none.
    Once,
    Made(Box<Template>),
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Unseen) };
    static LEASED: Cell<bool> = const { Cell::new(false) };
}

/// Held by an interpreter made from this thread's copy, as its last field, until all else of it
/// has dropped.
pub(crate) struct Lease(());

impl Drop for Lease {
    fn drop(&mut self) {
        LEASED.set(false);
    }
}

/// Makes `interp`, a new one, what this thread's copy holds, where there is one.
pub(crate) fn adopt(interp: &mut Interp) -> bool {
    if interp.sim.is_some() || interp.stress_collect || interp.hash_seed_named || LEASED.get() {
        return false;
    }
    STATE.with_borrow(|state| {
        let State::Made(template) = state else {
            return false;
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
        } = &**template;
        LEASED.set(true);
        interp.template = Some(Lease(()));
        interp.hash_seed = *hash_seed;
        interp.next_activation_id = *next_activation_id;
        interp.programs.clone_from(programs);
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
        interp.heap.clone_from(heap);
        interp.roots.adopt(roots.clone());
        for &object in borrowed {
            interp.borrow_native_handle(object);
        }
        true
    })
}

/// Keeps a copy of `interp`, whose library was just installed, from the second such one of the
/// thread on.
pub(crate) fn offer(interp: &Interp) {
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
        last_plan: _,
        deadline: _,
        clause_countdown: _,
        #[cfg(test)]
            failure_level_roots: _,
        stack_base: _,
        stack_room: _,
        widened_stack: _,
        timer: _,
        baton: _,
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
        leave_next_native: _,
        default_address: _,
        instance_root: _,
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
        template: _,
    } = interp;
    if sim.is_some() || *stress_collect || *hash_seed_named {
        return;
    }
    STATE.with_borrow_mut(|state| match state {
        State::Unseen => *state = State::Once,
        State::Made(_) => {}
        State::Once => {
            *state = State::Made(Box::new(Template {
                roots: roots.idle(),
                borrowed: borrowed_native_handles.values().copied().collect(),
                hash_seed: *hash_seed,
                next_activation_id: *next_activation_id,
                programs: programs.clone(),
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
                heap: heap.clone(),
            }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new interpreter with its library, and whether it started from this thread's copy.
    fn started() -> (Interp, bool) {
        let mut interp = Interp::new();
        assert!(interp.bootstrap_library().is_ok(), "the library installs");
        let copied = interp.template.is_some();
        (interp, copied)
    }

    /// The second interpreter of a thread leaves the copy, and one at a time starts from it.
    #[test]
    fn one_interpreter_at_a_time_starts_from_the_copy() {
        crate::on_interpreter_thread(|| {
            assert!(!started().1, "the first one");
            assert!(!started().1, "the second one");
            let (third, copied) = started();
            assert!(copied, "the third one");
            assert!(!started().1, "one beside an interpreter made from the copy");
            drop(third);
            assert!(started().1, "one after that has ended");
            ((), None)
        });
    }
}
