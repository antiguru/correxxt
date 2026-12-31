//! The name of the system in recorded answers. `PARSE SOURCE` and the first line of a trace name the
//! system the interpreter runs on, and the case files record Linux's name.

/// The system's name as correxxt gives it on this host.
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "DARWIN"
} else {
    "LINUX"
};

/// `text` with the name of this host's system at the start of a source string replaced by the one
/// the case files record.
pub fn as_recorded(text: &str) -> String {
    ["COMMAND", "FUNCTION", "SUBROUTINE"]
        .iter()
        .fold(text.to_owned(), |text, call| {
            text.replace(&format!("{SYSTEM} {call}"), &format!("LINUX {call}"))
        })
}
