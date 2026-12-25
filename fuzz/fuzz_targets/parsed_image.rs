#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    correxxt_fuzz::exercise_parsed_image(data);
});
