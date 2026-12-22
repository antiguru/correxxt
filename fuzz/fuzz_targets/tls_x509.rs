//! The ooSockets TLS layer's x509 reader on arbitrary bytes. Any error is an
//! answer; a panic is a finding.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    correxxt::exercise_x509(data);
});
