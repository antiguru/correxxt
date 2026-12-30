//! `rxftp.cls` with servers that go away or answer oddly
//! (`r[pkg.rxftp.session]`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// What `body` writes in a program that has `ftp`, an `rxftp`, and `host`, the
/// address of a server for which `serve` gets each connection.
fn output(name: &str, body: &str, serve: impl Fn(TcpStream) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("its address");
    std::thread::spawn(move || {
        for client in listener.incoming() {
            serve(client.expect("a client"));
        }
    });
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rxftp-server-{name}-{}.rex", std::process::id()));
    let program = format!(
        "host = '{address}'\nftp = .rxftp~new\n{body}\nexit\n::requires 'rxftp.cls'\n\
         ::routine go\n  ftp = arg(1)\n  return ftp~ftpSetUser(arg(2), 'u', 'p')\n"
    );
    std::fs::write(&path, program).expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&path)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_file(&path).expect("the program is removed");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

/// Greets `client` and gives it what `answer` says to each command, until that is `None`.
fn converse(client: TcpStream, answer: impl Fn(&str) -> Option<String>) {
    let mut lines = BufReader::new(client.try_clone().expect("the client"));
    let mut client = client;
    client.write_all(b"220 ready\r\n").expect("the greeting");
    let mut line = String::new();
    while lines.read_line(&mut line).is_ok_and(|length| length > 0) {
        let Some(reply) = answer(line.trim_end()) else {
            return;
        };
        client.write_all(reply.as_bytes()).expect("the reply");
        line.clear();
    }
}

#[test]
fn a_server_that_closes_the_connection_ends_the_session() {
    let body = "say go(ftp, host) ftp~ftpPwd ftp~ftpErrno\n\
                say ftp~ftpDelete('x') ftp~ftpErrno\n\
                say go(ftp, host) ftp~ftpErrno";
    let found = output("closed", body, |client| {
        converse(client, |command| {
            (command != "PWD").then(|| "200 ok\r\n".to_owned())
        });
    });
    assert_eq!(found, "0 -1 FTPCOMMAND\n-1 FTPCOMMAND\n0 \n");
}

#[test]
fn a_server_that_does_not_greet_is_not_connected() {
    let body = "say go(ftp, host) ftp~ftpErrno\nsay go(ftp, host) ftp~ftpErrno";
    let found = output("silent", body, drop);
    assert_eq!(found, "-1 FTPCONNECT\n-1 FTPCONNECT\n");
}

#[test]
fn a_line_feed_alone_ends_a_line_of_a_reply() {
    let body = "say go(ftp, host) ftp~ftpPwd ftp~response[1]\n\
                say ftp~ftpQuote('STAT') ftp~response~toString('L', '|')";
    let found = output("feeds", body, |client| {
        converse(client, |command| {
            Some(match command {
                "PWD" => "257 \"/a\"\n".to_owned(),
                "STAT" => "211-one\n 211 two\n211 three\n".to_owned(),
                _ => "200 ok\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 0 /a\n0 211-one| 211 two|211 three\n");
}

/// A cost that is quadratic in the length takes 64 times as long for the long line. Each time is
/// the best of three, as another process can only make one longer.
#[test]
fn a_reply_is_read_in_time_proportional_to_the_length_of_its_line() {
    let body = "call go ftp, host\n\
                ftp~bufSize = 64\n\
                do length over 250000, 2000000\n\
                best = ''\n\
                do 3\n\
                call time 'R'\n\
                if ftp~ftpSite(length) \\= 0 then say 'failed'\n\
                spent = time('E')\n\
                if best == '' then best = spent\n\
                best = min(best, spent)\n\
                end\n\
                say best ftp~response[1]~length\n\
                end";
    let found = output("long", body, |client| {
        converse(client, |command| {
            let length = command
                .strip_prefix("SITE ")
                .map_or(0, |length| length.parse().expect("a length"));
            Some(format!("230 {}\r\n", "x".repeat(length)))
        });
    });
    let times: Vec<f64> = [250_000, 2_000_000]
        .iter()
        .zip(found.lines())
        .map(|(length, line)| {
            let (time, read) = line.split_once(' ').expect("a time and a length");
            assert_eq!(read, length.to_string(), "{found}");
            time.parse().expect("a time")
        })
        .collect();
    let [short, long] = times[..] else {
        panic!("{found}");
    };
    assert!(
        long <= short * 24.0,
        "{short} s, then {long} s for 8 times the length"
    );
}

#[test]
fn a_passive_reply_needs_an_address() {
    let body = "say go(ftp, host) ftp~ftpLs ftp~ftpErrno ftp~ftpPwd";
    let found = output("passive", body, |client| {
        converse(client, |command| {
            Some(match command {
                "PASV" => "227 somewhere\r\n".to_owned(),
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 -1 FTPCOMMAND 0\n");
}

/// The host that a reply names gets no data. No machine has the one here (RFC 5737).
#[test]
fn data_goes_to_the_host_of_the_session() {
    let data = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = data.local_addr().expect("its address").port();
    let body = "say go(ftp, host) ftp~ftpLs ftp~response[1]";
    let found = output("host", body, move |client| {
        let control = client.try_clone().expect("the client");
        converse(client, |command| {
            Some(match command {
                "PASV" => format!("227 (192,0,2,1,{},{})\r\n", port / 256, port % 256),
                "NLST ./*" => {
                    control_line(&control, "150 go on\r\n");
                    let (peer, _) = data.accept().expect("the data");
                    control_line(&peer, "one\r\n");
                    "226 done\r\n".to_owned()
                }
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 0 one\n");
}

/// The file here is opened after the server has agreed, and its last reply still
/// has to be read when that fails.
#[test]
fn a_file_that_cannot_be_written_fails_and_keeps_the_session() {
    let data = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = data.local_addr().expect("its address").port();
    let body = "say go(ftp, host) ftp~ftpGet('no/such/directory/x', 'x') ftp~ftpErrno\n\
                say ftp~ftpPwd ftp~response[1]";
    let found = output("unwritable", body, move |client| {
        let control = client.try_clone().expect("the client");
        converse(client, |command| {
            Some(match command {
                "PASV" => format!("227 (127,0,0,1,{},{})\r\n", port / 256, port % 256),
                "RETR x" => {
                    control_line(&control, "150 go on\r\n");
                    drop(data.accept().expect("the data"));
                    "226 done\r\n".to_owned()
                }
                "PWD" => "257 here\r\n".to_owned(),
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 -1 FTPCOMMAND\n0 here\n");
}

/// In active mode the server connects. One that can't says so after the reply that
/// announced the transfer, together with it or later, and the client must not wait
/// for the connection.
#[test]
#[expect(clippy::disallowed_methods, reason = "the reply has to come later")]
fn a_server_that_cannot_connect_says_so() {
    let body = "ftp~ftpSetMode('A')\n\
                say go(ftp, host) ftp~ftpLs ftp~ftpErrno ftp~ftpPwd\n\
                say ftp~ftpLs('later') ftp~ftpErrno ftp~ftpPwd";
    let found = output("active", body, |client| {
        let control = client.try_clone().expect("the client");
        converse(client, |command| {
            Some(match command {
                "NLST ./*" => "150 wait\r\n425 no way to you\r\n".to_owned(),
                "NLST later" => {
                    control_line(&control, "150 wait\r\n");
                    std::thread::sleep(Duration::from_millis(300));
                    "425 no way to you\r\n".to_owned()
                }
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 -1 FTPCOMMAND 0\n-1 FTPCOMMAND 0\n");
}

/// Any host can connect to the port that waits for the server in active mode. One that is
/// not the server gets no data and does not keep the server from connecting.
#[test]
#[cfg(target_os = "linux")] // where every address of 127.0.0.0/8 is one of this machine
fn only_the_server_connects_in_active_mode() {
    use rustix::net;
    use std::net::SocketAddr;

    let port = std::cell::Cell::new(0);
    let body = "ftp~ftpSetMode('A')\n\
                say go(ftp, host) ftp~ftpLs ftp~response[1]\n\
                say ftp~ftpLs('stranger') ftp~ftpErrno ftp~ftpPwd";
    let found = output("stranger", body, move |client| {
        let control = client.try_clone().expect("the client");
        let connect = |host: [u8; 4]| {
            let socket = net::socket(net::AddressFamily::INET, net::SocketType::STREAM, None)
                .expect("a socket");
            net::bind(&socket, &SocketAddr::from((host, 0))).expect("the address of the host");
            net::connect(&socket, &SocketAddr::from(([127, 0, 0, 1], port.get())))
                .expect("the connection");
            // The client may have closed the connection already.
            _ = TcpStream::from(socket).write_all(format!("from {}\r\n", host[3]).as_bytes());
        };
        converse(client, |command| {
            if let Some(address) = command.strip_prefix("PORT ") {
                let numbers: Vec<u16> = address
                    .split(',')
                    .map(|number| number.parse().expect("a number"))
                    .collect();
                port.set(numbers[4] * 256 + numbers[5]);
            }
            Some(match command {
                "NLST ./*" | "NLST stranger" => {
                    control_line(&control, "150 go on\r\n");
                    connect([127, 0, 0, 2]);
                    if command == "NLST ./*" {
                        connect([127, 0, 0, 1]);
                        "226 done\r\n".to_owned()
                    } else {
                        "425 no way to you\r\n".to_owned()
                    }
                }
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0 0 from 1\n-1 FTPCOMMAND 0\n");
}

/// What follows a line end in an argument would be a command of its own, so such
/// an argument raises 88.940 and the server gets nothing (spec: pkg.rxftp.argument).
#[test]
fn an_argument_with_a_line_end_is_refused_before_anything_is_sent() {
    let body = "say go(ftp, host)\n\
                do end over '0d0a'x, '0a'x, '0d'x\n\
                bad = 'a' || end || 'DELE b'\n\
                do name over 'ChDir', 'MkDir', 'RmDir', 'Delete', 'Site', 'Quote', 'Dir', 'Ls'\n\
                call refused ftp, name, .array~of(bad), 1\n\
                end\n\
                do name over 'Get', 'Put', 'PutUnique', 'Append'\n\
                call refused ftp, name, .array~of('here', bad), 2\n\
                end\n\
                call refused ftp, 'Rename', .array~of(bad, 'b'), 1\n\
                call refused ftp, 'Rename', .array~of('b', bad), 2\n\
                do at = 1 to 4\n\
                login = .array~of('h', 'u', 'p', 'a')\n\
                login[at] = bad\n\
                call refused .rxftp~new, 'SetUser', login, at\n\
                end\n\
                end\n\
                ftp~ftpQuote('SEEN')\n\
                say ftp~response[1]\n\
                exit\n\
                refused: procedure\n\
                use arg ftp, name, arguments, position\n\
                signal on syntax\n\
                say name 'answers' ftp~sendWith('ftp'name, arguments)\n\
                return\n\
                syntax:\n\
                o = condition('o')\n\
                if o~code \\= 88.940 | o~additional[1] \\= position then say name o~code\n\
                return";
    let seen = std::sync::Mutex::from(Vec::new());
    let found = output("line-end", body, move |client| {
        converse(client, |command| {
            let mut seen = seen.lock().expect("the commands");
            seen.push(command.split(' ').next().unwrap_or_default().to_owned());
            Some(match command {
                "SEEN" => format!("200 {}\r\n", seen.join(" ")),
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(found, "0\n200 USER PASS SYST SEEN\n");
}

/// Data can end because the server gave up, which only its last reply tells.
#[test]
fn a_transfer_that_the_server_breaks_off_fails() {
    let data = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = data.local_addr().expect("its address").port();
    let body = "name = 'broken-' || host~changeStr(':', '-')\n\
                say go(ftp, host) ftp~ftpLs ftp~ftpErrno ftp~ftpPwd\n\
                say ftp~ftpGet(name, 'x') ftp~ftpErrno ftp~ftpPwd\n\
                call lineOut name, 'two'\n\
                call lineOut name\n\
                say ftp~ftpPut(name, 'x') ftp~ftpErrno ftp~ftpPwd\n\
                call SysFileDelete name";
    let found = output("broken", body, move |client| {
        let control = client.try_clone().expect("the client");
        converse(client, |command| {
            Some(match command {
                "PASV" => format!("227 (127,0,0,1,{},{})\r\n", port / 256, port % 256),
                "NLST ./*" | "RETR x" => {
                    control_line(&control, "150 go on\r\n");
                    let (peer, _) = data.accept().expect("the data");
                    control_line(&peer, "one\r\n");
                    "426 broken off\r\n".to_owned()
                }
                "STOR x" => {
                    control_line(&control, "150 go on\r\n");
                    let (mut peer, _) = data.accept().expect("the data");
                    peer.read_to_end(&mut Vec::new()).expect("the file");
                    "426 broken off\r\n".to_owned()
                }
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    assert_eq!(
        found,
        "0 -1 FTPCOMMAND 0\n-1 FTPCOMMAND 0\n-1 FTPCOMMAND 0\n"
    );
}

/// The bytes that arrive for a file whose line ends lie on the bounds of the
/// pieces that are read.
#[test]
fn line_ends_are_kept_whole_between_pieces() {
    let body = "name = host~changeStr(':', '-')\n\
                call charOut name, '61'x || '0d0a'x || '62'x || '0a'x || '0d'x || '63'x || '0d'x\n\
                call charOut name\n\
                say go(ftp, host)\n\
                do size over 1, 2, 3, 4096\n\
                ftp~bufSize = size\n\
                say ftp~ftpPut(name, 'x') ftp~ftpSite('last') ftp~response[1]\n\
                end\n\
                call SysFileDelete name";
    let data = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = data.local_addr().expect("its address").port();
    let found = output("pieces", body, move |client| {
        let last = std::cell::RefCell::new(String::new());
        let control = client.try_clone().expect("the client");
        converse(client, |command| {
            Some(match command {
                "PASV" => format!("227 (127,0,0,1,{},{})\r\n", port / 256, port % 256),
                "STOR x" => {
                    control_line(&control, "150 go on\r\n");
                    let (mut peer, _) = data.accept().expect("the data");
                    peer.set_read_timeout(Some(Duration::from_secs(60)))
                        .expect("a limit");
                    let mut bytes = Vec::new();
                    peer.read_to_end(&mut bytes).expect("the file");
                    *last.borrow_mut() = bytes.escape_ascii().to_string();
                    "226 done\r\n".to_owned()
                }
                "SITE last" => format!("200 {}\r\n", last.borrow()),
                _ => "200 ok\r\n".to_owned(),
            })
        });
    });
    let line = "0 0 a\\r\\nb\\r\\n\\rc\\r\\r\\n\n";
    assert_eq!(found, format!("0\n{}", line.repeat(4)));
}

fn control_line(mut control: &TcpStream, line: &str) {
    control.write_all(line.as_bytes()).expect("the reply");
}
