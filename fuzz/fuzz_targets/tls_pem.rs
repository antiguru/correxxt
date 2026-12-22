//! The ooSockets TLS layer's pem reader on arbitrary bytes. Any error is an
//! answer; a panic is a finding.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    correxxt::exercise_pem(data);
});
