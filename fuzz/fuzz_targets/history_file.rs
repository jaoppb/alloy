//! The saved history file is read from disk, so it is untrusted (#501).
//! Decoding never panics, and what it accepts is written as text it reads again.

#![no_main]

use browser::{SAVED_BYTES_LIMIT, SavedHistories};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let Ok(saved) = SavedHistories::decode(bytes) else {
        return;
    };
    let text = saved.encode();
    assert!(text.len() <= SAVED_BYTES_LIMIT);
    let Ok(again) = SavedHistories::decode(text.as_bytes()) else {
        panic!("what was written is not read");
    };
    assert_eq!(SavedHistories::decode(again.encode().as_bytes()), Ok(again));
});
