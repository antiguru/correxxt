#![deny(unsafe_code)]
use super as inplace;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
struct Counted(Arc<AtomicUsize>);
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
#[allow(dead_code)]
struct Example {
    head: Counted,
    array: [Counted; 8],
    tail: Counted,
}
#[test]
fn partial_array_and_fields_dropped() {
    let drops = Arc::new(AtomicUsize::new(0));
    let counters = Arc::clone(&drops);
    let result = std::panic::catch_unwind(|| {
        inplace::boxed(inplace::init!(Example {
            head: Counted(Arc::clone(&counters)),
            @inplace array: inplace::array(|i| { assert_ne!(i,3); Counted(Arc::clone(&counters)) }),
            tail: Counted(Arc::clone(&counters)),
        }))
    });
    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 4);
}
fn fail_tail() -> Counted {
    panic!("tail")
}
#[test]
fn complete_array_dropped_on_later_panic() {
    let drops = Arc::new(AtomicUsize::new(0));
    let counters = Arc::clone(&drops);
    let result = std::panic::catch_unwind(|| {
        inplace::boxed(inplace::init!(Example {
            head: Counted(Arc::clone(&counters)),
            @inplace array: inplace::array(|_| Counted(Arc::clone(&counters))),
            tail: fail_tail(),
        }))
    });
    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 9);
}
#[test]
fn all_fields_drop_on_success_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let counters = Arc::clone(&drops);
    let value = inplace::boxed(inplace::init!(Example {
        head: Counted(Arc::clone(&counters)),
        @inplace array: inplace::array(|_| Counted(Arc::clone(&counters))),
        tail: Counted(Arc::clone(&counters)),
    }));
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    drop(value);
    assert_eq!(drops.load(Ordering::SeqCst), 10);
}
#[test]
#[cfg_attr(miri, ignore = "native thread stack size is not a Miri measurement")]
fn large_mixed_struct_on_64k_stack() {
    struct Child {
        buf: [u8; 1 << 20],
        strings: [Option<String>; 256],
    }
    struct Large {
        child: Child,
        nonzero: Vec<u8>,
        #[cfg(test)]
        sentinel: u64,
    }
    std::thread::Builder::new()
        .stack_size(64 << 10)
        .spawn(|| {
            let value: Box<Large> = inplace::boxed(inplace::init!(Large {
                @inplace child: inplace::init!(Child {
                    @inplace buf: inplace::array(|_|0u8),
                    @inplace strings: inplace::array(|i| Some(i.to_string())),
                }),
                nonzero: vec![3,4],
                #[cfg(test)] sentinel: 42,
            }));
            assert!(value.child.buf.iter().all(|b| *b == 0));
            assert_eq!(value.child.strings[255].as_deref(), Some("255"));
            assert_eq!(value.nonzero, [3, 4]);
            assert_eq!(value.sentinel, 42);
        })
        .unwrap()
        .join()
        .unwrap();
}
#[test]
#[allow(clippy::needless_return)]
fn field_early_return_is_confined() {
    struct Pair {
        a: (),
        b: String,
    }
    let pair: Box<Pair> = inplace::boxed(inplace::init!(Pair {
        a: return,
        b: Default::default(),
    }));
    let () = pair.a;
    assert_eq!(pair.b, "");
}
struct Bomb;
impl Drop for Bomb {
    fn drop(&mut self) {
        panic!("captured input destructor");
    }
}
#[test]
fn initialized_struct_drops_if_an_unused_initializer_capture_panics() {
    struct One {
        a: Counted,
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&drops);
    let bomb = Bomb;
    let result = std::panic::catch_unwind(|| {
        let _ = inplace::boxed(inplace::init!(One {
            a: {
                let _ = &bomb;
                Counted(Arc::clone(&counts))
            },
        }));
    });
    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}
#[test]
fn initialized_array_drops_if_generator_capture_panics() {
    let drops = Arc::new(AtomicUsize::new(0));
    let counts = Arc::clone(&drops);
    let bomb = Bomb;
    let result = std::panic::catch_unwind(|| {
        let _: Box<[Counted; 3]> = inplace::boxed(inplace::array(move |_| {
            let _ = &bomb;
            Counted(Arc::clone(&counts))
        }));
    });
    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 3);
}

#[test]
fn empty_and_zero_sized_arrays_initialize_and_drop_correctly() {
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    struct Z;
    impl Drop for Z {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::SeqCst);
        }
    }
    let empty: Box<[String; 0]> = inplace::boxed(inplace::array(|_| -> String {
        panic!("an empty array has no elements")
    }));
    assert!(empty.is_empty());
    let zst: Box<[Z; 8]> = inplace::boxed(inplace::array(|_| Z));
    assert_eq!(DROPS.load(Ordering::SeqCst), 0);
    drop(zst);
    assert_eq!(DROPS.load(Ordering::SeqCst), 8);
}

#[test]
fn fields_run_once_in_listed_order() {
    use std::{cell::RefCell, rc::Rc};
    struct Pair {
        a: usize,
        b: usize,
    }
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&calls);
    // Deliberately use the opposite order to the struct declaration.
    let value = inplace::boxed(inplace::init!(Pair {
        b: {
            log.borrow_mut().push("b");
            2
        },
        a: {
            log.borrow_mut().push("a");
            1
        },
    }));
    assert_eq!((value.a, value.b), (1, 2));
    assert_eq!(&*calls.borrow(), &["b", "a"]);
}

#[test]
fn incomplete_struct_does_not_run_its_own_destructor() {
    #[allow(dead_code)]
    struct Pair {
        whole: Arc<AtomicUsize>,
        fields: Counted,
        last: String,
    }
    impl Drop for Pair {
        fn drop(&mut self) {
            self.whole.fetch_add(1, Ordering::SeqCst);
        }
    }
    let field_drops = Arc::new(AtomicUsize::new(0));
    let whole_drops = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&field_drops);
    let whole_counter = Arc::clone(&whole_drops);
    fn fail() -> String {
        panic!("last field")
    }
    let result = std::panic::catch_unwind(|| {
        let _: Box<Pair> = inplace::boxed(inplace::init!(Pair {
            whole: whole_counter,
            fields: Counted(counter),
            last: fail(),
        }));
    });
    assert!(result.is_err());
    assert_eq!(field_drops.load(Ordering::SeqCst), 1);
    assert_eq!(whole_drops.load(Ordering::SeqCst), 0);
}
