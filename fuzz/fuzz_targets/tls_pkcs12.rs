//! The ooSockets TLS layer's pkcs12 reader on arbitrary bytes. Any error is an
//! answer; a panic is a finding.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    correxxt::exercise_pkcs12(data);
});
