//! The Rexx packages shipped inside this crate, which a `::REQUIRES` finds
//! after every search route has missed, or before them all where one of these
//! packages requires another: the packages of the extension libraries
//! this crate runs in Rust, and the class packages of the specification's
//! Packages chapter.

/// One shipped package.
pub(crate) struct Shipped {
    /// The file name a `::REQUIRES` names it by.
    pub(crate) name: &'static str,
    /// The package's source, from `packages/`.
    pub(crate) source: &'static [u8],
    /// Whether only a nightly build ships it (`r[oosockets.index.nightly]`).
    nightly_only: bool,
}

impl Shipped {
    /// The path the package is known by: its name in the interpreter's own
    /// directory, where its copy is installed, or the bare name where that
    /// directory is unknown.
    pub(crate) fn path(&self) -> Vec<u8> {
        match std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join(self.name)))
        {
            Some(path) => path.as_os_str().as_encoded_bytes().to_vec(),
            None => self.name.as_bytes().to_vec(),
        }
    }
}

/// Every shipped package.
static SHIPPED: &[Shipped] = &[
    Shipped {
        name: "rxregexp.cls",
        source: include_bytes!("../packages/rxregexp.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "socket.cls",
        source: include_bytes!("../packages/socket.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "streamsocket.cls",
        source: include_bytes!("../packages/streamsocket.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "mime.cls",
        source: include_bytes!("../packages/mime.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "smtp.cls",
        source: include_bytes!("../packages/smtp.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "checksum.cls",
        source: include_bytes!("../packages/checksum.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "dateparser.cls",
        source: include_bytes!("../packages/dateparser.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "json.cls",
        source: include_bytes!("../packages/json.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "csvStream.cls",
        source: include_bytes!("../packages/csvStream.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "logicalwrapper.cls",
        source: include_bytes!("../packages/logicalwrapper.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "rxftp.cls",
        source: include_bytes!("../packages/rxftp.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "yaml.cls",
        source: include_bytes!("../packages/yaml.cls"),
        nightly_only: false,
    },
    Shipped {
        name: "oosockets.cls",
        source: include_bytes!("../packages/oosockets.cls"),
        nightly_only: true,
    },
];

/// The shipped package a `::REQUIRES` of `name` finds: its file name, or that
/// name without the `.cls` the search appends, as written or in lower case,
/// as the file search tries them. A package only a nightly build ships is
/// found on that build alone.
pub(crate) fn lookup(name: &[u8]) -> Option<&'static Shipped> {
    lookup_on(name, crate::NIGHTLY)
}

/// [`lookup`] on the channel `nightly` names, so a test can check the stable
/// build's answer on a nightly build.
fn lookup_on(name: &[u8], nightly: bool) -> Option<&'static Shipped> {
    let lower = name.to_ascii_lowercase();
    let mut shipped = SHIPPED
        .iter()
        .filter(|package| nightly || !package.nightly_only);
    shipped.find(|package| {
        let full = package.name.as_bytes();
        let bare = full.strip_suffix(b".cls").unwrap_or(full);
        [name, &lower[..]]
            .iter()
            .any(|candidate| *candidate == full || *candidate == bare)
    })
}

#[cfg(test)]
mod tests {
    use super::lookup_on;

    /// `oosockets.cls` is found on the nightly channel only, under each name
    /// a `::REQUIRES` may give it (spec: oosockets.index.nightly).
    #[test]
    fn oosockets_is_shipped_on_the_nightly_channel_only() {
        for name in [&b"oosockets.cls"[..], b"oosockets", b"OOSockets.cls"] {
            let nightly = lookup_on(name, true).map(|package| package.name);
            assert_eq!(nightly, Some("oosockets.cls"));
            assert!(lookup_on(name, false).is_none());
        }
    }

    /// Every package but `oosockets.cls` is shipped on both channels.
    #[test]
    fn the_other_packages_are_shipped_on_both_channels() {
        for name in [
            "rxregexp.cls",
            "socket.cls",
            "streamsocket.cls",
            "mime.cls",
            "smtp.cls",
            "logicalwrapper.cls",
            "json.cls",
            "checksum.cls",
            "yaml.cls",
            "csvStream.cls",
            "dateparser.cls",
            "rxftp.cls",
        ] {
            for nightly in [false, true] {
                let found = lookup_on(name.as_bytes(), nightly).map(|package| package.name);
                assert_eq!(found, Some(name), "nightly: {nightly}");
            }
        }
    }
}
