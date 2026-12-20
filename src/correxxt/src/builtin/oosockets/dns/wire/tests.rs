use super::{Reply, name_text, parse_name, ptr_address, read_reply, reverse_name};

/// The cases [`names_and_answers`] reads.
const WIRE_CASES: &str = "tests/oosockets_dns_cases/wire";

/// A text of a case's input line: what is between its quotes.
fn quoted(line: &str) -> &str {
    line.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or_else(|| panic!("{line:?} is not between quotes"))
}

/// The bytes a case writes in hexadecimal, blanks and `#` comments aside.
fn hex(input: &str) -> Vec<u8> {
    let digits: Vec<u8> = input
        .lines()
        .map(|line| line.split('#').next().unwrap_or(""))
        .flat_map(|line| line.bytes().filter(|byte| !byte.is_ascii_whitespace()))
        .collect();
    assert!(
        digits.len().is_multiple_of(2),
        "an odd number of hex digits"
    );
    digits
        .chunks(2)
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII"), 16).expect("hex digits")
        })
        .collect()
}

/// A case's argument `key=value`, parsed.
fn argument<T: std::str::FromStr>(case: &datadriven::TestCase, key: &str) -> Option<T> {
    case.args
        .get(key)
        .and_then(|values| values.first())
        .map(|value| {
            value
                .parse()
                .unwrap_or_else(|_| panic!("{key}={value} does not parse"))
        })
}

/// **Names are taken as a program writes them and written as a zone file
/// does, an address for `PTR` is its reverse name, and an answer comes to
/// the records of the type asked for, in full** (`r[oosockets.dns.lookup.name]`,
/// `r[oosockets.dns.lookup.ptr]`, `r[oosockets.dns.record.names]`,
/// `r[oosockets.dns.record.rdata]`, `r[oosockets.dns.record.data]`,
/// `r[oosockets.dns.lookup.asking]`).
#[test]
fn names_and_answers() {
    let mut cases = 0;
    datadriven::walk(WIRE_CASES, |file| {
        file.run(|case| {
            cases += 1;
            let mut out = String::new();
            match case.directive.as_str() {
                "name" => {
                    for line in case.input.lines() {
                        match parse_name(quoted(line).as_bytes()) {
                            Some(labels) => out.push_str(&format!(
                                "{} {}",
                                labels.len(),
                                String::from_utf8_lossy(&name_text(&labels))
                            )),
                            None => out.push_str("not a name"),
                        }
                        out.push('\n');
                    }
                }
                "reverse" => {
                    for line in case.input.lines() {
                        match ptr_address(quoted(line).as_bytes()) {
                            Some(address) => out.push_str(&String::from_utf8_lossy(&name_text(
                                &reverse_name(address),
                            ))),
                            None => out.push_str("name"),
                        }
                        out.push('\n');
                    }
                }
                "reply" => {
                    let kind: u16 = argument(case, "kind").expect("kind=");
                    let id: u16 = argument(case, "id").unwrap_or(0x1234);
                    let tcp = case.args.contains_key("tcp");
                    let labels = vec![b"example".to_vec(), b"test".to_vec()];
                    match read_reply(&hex(&case.input), id, &labels, kind, !tcp) {
                        Reply::NotOurs => out.push_str("not ours\n"),
                        Reply::Unreadable => out.push_str("unreadable\n"),
                        Reply::Truncated => out.push_str("truncated\n"),
                        Reply::Code(code) => out.push_str(&format!("code {code}\n")),
                        Reply::Records(records) if records.is_empty() => {
                            out.push_str("no records\n");
                        }
                        Reply::Records(records) => {
                            for record in records {
                                let rdata: String = record
                                    .rdata
                                    .iter()
                                    .map(|byte| format!("{byte:02X}"))
                                    .collect();
                                out.push_str(&format!(
                                    "{} {} {} {} | {rdata}\n",
                                    String::from_utf8_lossy(&name_text(&record.owner)),
                                    record.type_text(),
                                    record.ttl,
                                    String::from_utf8_lossy(&record.data_text()),
                                ));
                            }
                        }
                    }
                }
                other => panic!("unknown directive {other:?}"),
            }
            out
        });
    });
    assert!(cases > 0, "{WIRE_CASES} ran no case");
}

/// **The question asks for the name and type with recursion desired, with
/// EDNS saying the payload only where asked to**, and reads back as the
/// answer to itself (`r[oosockets.dns.lookup.asking]`).
#[test]
fn the_question_is_the_name_and_type() {
    let labels = vec![b"a.b".to_vec(), b"example".to_vec(), b"test".to_vec()];
    let with = super::question(0x0102, &labels, 257, true);
    let without = super::question(0x0102, &labels, 257, false);
    // id, flags with RD alone, one question, no answers, one additional
    // record (the OPT) only with EDNS
    assert_eq!(
        &with[..12],
        b"\x01\x02\x01\x00\x00\x01\x00\x00\x00\x00\x00\x01"
    );
    assert_eq!(
        &without[..12],
        b"\x01\x02\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00"
    );
    let question = b"\x03a.b\x07example\x04test\x00\x01\x01\x00\x01";
    assert_eq!(&without[12..], question);
    assert_eq!(&with[12..12 + question.len()], question);
    // the OPT record: root name, type 41, the payload as its class
    let payload = super::EDNS_PAYLOAD.to_be_bytes();
    assert_eq!(
        &with[12 + question.len()..12 + question.len() + 5],
        &[0, 0, 41, payload[0], payload[1]]
    );
    let root = super::question(7, &[], 2, false);
    assert_eq!(&root[12..], b"\x00\x00\x02\x00\x01");
}

/// **A name whose pointer leads back to its own start is unreadable**: its
/// labels repeat until the name is longer than 255 bytes
/// (`r[oosockets.dns.lookup.asking]`).
#[test]
fn a_pointer_loop_is_unreadable() {
    let labels = vec![b"example".to_vec(), b"test".to_vec()];
    let message = hex("1234 8180 0001 0001 0000 0000
         07 6578616D706C65 04 74657374 00 0001 0001
         03 616263 C01E 0001 0001 0000003C 0004 C0000201");
    assert_eq!(
        read_reply(&message, 0x1234, &labels, 1, true),
        Reply::Unreadable
    );
}
