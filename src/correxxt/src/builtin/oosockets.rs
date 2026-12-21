//! The `oosockets` library, run in Rust: the natives of `oosockets.cls`
//! (`docs/design/extensions.md`, `r[oosockets.index.available]`).
//!
//! The package's documented methods are native methods of this library,
//! bound by `::METHOD ... EXTERNAL` directives, so nothing the package uses
//! privately is a method or class a program can see. The shared layer the
//! socket classes build on:
//!
//! - [`address`](oosockets::address): hosts, addresses, ports and service names, and how
//!   addresses are shown.
//! - [`error`](oosockets::error): the `SYNTAX` 48.3 and 48.4 conditions and their `ADDITIONAL`.
//! - [`wait`](oosockets::wait): waits that park only the calling activity, over the `rxsock`
//!   reactor, and the timeout arguments that limit them.
//! - [`lookup`](oosockets::lookup): the lookup engine every name goes through.
//! - [`network`](oosockets::network): the `Network` class's methods for names and interfaces.
//! - [`dns`](oosockets::dns): `Network~lookup`, which asks the name servers itself, and the
//!   `DNSRecord` objects it answers.
//!
//! The stream sockets:
//!
//! - [`transport`](oosockets::transport): the way a connection's bytes go, which TLS replaces in
//!   place.
//! - [`secured`](oosockets::secured): a connection's bytes through a TLS session.
//! - [`stream`]: `TCPSocket` and `UnixSocket` as streams.
//! - [`connect`](oosockets::connect): making a connection.
//! - [`server`](oosockets::server): `TCPServerSocket` and `UnixServerSocket`.
//! - [`options`](oosockets::options): the socket options of every class.
//! - [`select`](oosockets::select): waiting on several sockets at once.
//! - [`handle`](oosockets::handle): the system's sockets of an object, for `handle` and `handles`.
//!
//! The datagram sockets:
//!
//! - [`udp`](oosockets::udp): `UDPSocket`, and the `Datagram` objects a receive answers.
//! - [`multicast`](oosockets::multicast): `MulticastSocket`'s groups and settings.
//!
//! TLS:
//!
//! - [`tls`](oosockets::tls): certificates, keys and the settings the TLS and DTLS classes
//!   share, and their `rustls` configurations.
//! - [`tlsoptions`](oosockets::tlsoptions): the `TLSOptions` class.
//! - [`certificate`](oosockets::certificate): the `Certificate` class.

pub(crate) mod address;
pub(crate) mod certificate;
pub(crate) mod connect;
pub(crate) mod dns;
pub(crate) mod error;
pub(crate) mod handle;
pub(crate) mod lookup;
pub(crate) mod multicast;
pub(crate) mod network;
pub(crate) mod options;
pub(crate) mod secured;
pub(crate) mod select;
pub(crate) mod server;
pub(crate) mod stream;
pub(crate) mod tls;
pub(crate) mod tlsoptions;
pub(crate) mod transport;
pub(crate) mod udp;
pub(crate) mod wait;

/// Whether this build has the package and these natives, so a test that runs
/// them runs here: a nightly build has them and the stable build has neither
/// (`r[oosockets.index.nightly]`). A test that runs the package passes on the
/// stable build without running, as the chapter's spec examples do.
#[cfg(test)]
pub(crate) fn on_this_channel() -> bool {
    crate::NIGHTLY
}

/// The routine `oosockets_test_switches` (`r[oosockets.index.test-switches]`):
/// 0, which leaves out the package's tests that need a test switch.
pub(crate) fn test_switches(
    interp: &mut crate::Interp,
    args: &[Option<correxxt_core::ObjRef>],
) -> Result<correxxt_core::ObjRef, crate::Failure> {
    super::rxmath::check_arity(args, 0)?;
    Ok(super::native_args::number(interp, 0))
}

#[cfg(test)]
mod tests {
    /// Runs `program` and answers its exit code, standard output and standard
    /// error, in its turn with the other tests that run the package.
    fn run(program: &str) -> (i32, String, String) {
        let _turn = super::lookup::tests::turn();
        let outcome = crate::run_program(
            "/t.rex",
            program.as_bytes().to_vec(),
            crate::Invocation::none(),
        );
        (
            outcome.exit_code,
            String::from_utf8_lossy(&outcome.stdout).into_owned(),
            String::from_utf8_lossy(&outcome.stderr).into_owned(),
        )
    }

    /// **The package is there on a nightly build only**: on the stable build a
    /// `::REQUIRES` of it is 43.901, as for a file that does not exist
    /// (spec: oosockets.index.nightly).
    #[test]
    fn requiring_the_package_fails_on_the_stable_build() {
        let (code, stdout, stderr) = run("say .TCPSocket~id\n::requires \"oosockets.cls\"\n");
        if crate::NIGHTLY {
            assert_eq!((code, &stdout[..]), (0, "TCPSOCKET\n"), "{stderr}");
        } else {
            assert_eq!((code, &stdout[..]), (213, ""), "{stderr}");
            assert!(
                stderr.lines().any(|line| line.starts_with("Error 43.901")),
                "{stderr}"
            );
        }
    }

    /// **The library is there on a nightly build only**: on the stable build a
    /// native bound from it is 98.903, as for a library that does not exist
    /// (spec: oosockets.index.nightly).
    #[test]
    fn binding_a_native_fails_on_the_stable_build() {
        let (code, stdout, stderr) =
            run("say t()\n::routine t external \"LIBRARY oosockets oosockets_test_switches\"\n");
        if crate::NIGHTLY {
            assert_eq!((code, &stdout[..]), (0, "0\n"), "{stderr}");
        } else {
            assert_eq!((code, &stdout[..]), (158, ""), "{stderr}");
            assert!(
                stderr.lines().any(|line| line.starts_with("Error 98.903")),
                "{stderr}"
            );
        }
    }

    /// **A file of that name beside the program is found on either build**: the
    /// shipped package is looked up after every search route, so a user's own
    /// `oosockets.cls` loads on the stable build, which refuses only the
    /// shipped one (spec: oosockets.index.nightly). The file here defines a
    /// class the shipped package lacks, so the answer names which was loaded.
    #[test]
    fn a_file_of_the_packages_name_beside_the_program_is_found() {
        let dir =
            std::env::temp_dir().join(format!("correxxt-own-oosockets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the directory");
        std::fs::write(
            dir.join("oosockets.cls"),
            "::class OwnSocketsMarker public\n",
        )
        .expect("the user's package");
        let _turn = super::lookup::tests::turn();
        let outcome = crate::run_program(
            dir.join("t.rex").to_str().expect("a path"),
            b"say .OwnSocketsMarker~id\n::requires \"oosockets.cls\"\n".to_vec(),
            crate::Invocation::none(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (
                outcome.exit_code,
                String::from_utf8_lossy(&outcome.stdout).into_owned()
            ),
            (0, "OWNSOCKETSMARKER\n".to_string()),
            "{}",
            String::from_utf8_lossy(&outcome.stderr)
        );
    }
}
