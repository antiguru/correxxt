//! `yaml.cls` on values whose parts are in many places.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The lines that `program` writes with `yaml.cls` loaded.
fn lines_of(name: &str, program: &str) -> Vec<String> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("yaml-package-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the directory");
    let path = dir.join("main.rex");
    std::fs::write(&path, format!("{program}\n::requires 'yaml.cls'\n")).expect("the program");
    let output = Command::new(env!("CARGO_BIN_EXE_rexx"))
        .arg(&path)
        .stdin(Stdio::null())
        .output()
        .expect("rexx starts");
    std::fs::remove_dir_all(&dir).expect("the directory is removed");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// A text of nine levels, each with four aliases of the one before, stands for
/// 262,144 items. Without an anchor for each level the written text has all of
/// them (`r[pkg.yaml.deviation.260]`).
#[test]
fn nested_aliases_are_written_once_for_each_level() {
    let sizes = lines_of(
        "bomb",
        "lines = .Array~of('v0: &v0 [x]')\n\
         do level = 1 to 9\n\
         lines~append('v'level': &v'level '['copies('*v'level - 1', ', 3)'*v'level - 1']')\n\
         end\n\
         value = .Yaml~new~parseString(lines)\n\
         say .Yaml~toYaml(value)~length\n\
         say .Yaml~yamlToXml(value)~length",
    );
    let sizes: Vec<usize> = sizes
        .iter()
        .map(|size| size.parse().expect("a length"))
        .collect();
    let [yaml, xml] = sizes[..] else {
        panic!("{sizes:?}");
    };
    assert!(yaml < 1000 && xml < 10000, "{yaml} and {xml} characters");
}

/// An anchor that the writer makes up has the name of no other one, and two
/// objects with one name in the anchor map are told apart.
#[test]
fn no_two_anchors_have_one_name() {
    let answer = lines_of(
        "names",
        "one = .Array~of(1)\n\
         two = .Array~of(2)\n\
         three = .Array~of(3)\n\
         four = .Array~of(4)\n\
         names = .IdentityTable~new\n\
         names[one] = 'a'\n\
         names[two] = 'a'\n\
         names[four] = 'id001'\n\
         value = .Array~of(one, two, one, two, three, three, four)\n\
         say .Yaml~toYaml(value, , names)~makeArray~toString('L', ' ')\n\
         text = .Yaml~toYamlAll(.Array~of(.Array~of(one, one), .Array~of(two)))\n\
         say text~makeArray~toString('L', ' ')\n\
         text = .Yaml~toYamlAll(.Array~of(.Array~of(one, one), .Array~of(one)))\n\
         say text~makeArray~toString('L', ' ')",
    );
    assert_eq!(
        answer,
        [
            "- &a   - 1 - &id002   - 2 - *a - *id002 - &id003   - 3 - *id003 - &id001   - 4",
            "--- - &id001   - 1 - *id001  --- - [2]",
            "--- - &id001   - 1 - *id001  --- - [1]",
        ]
    );
}

/// A collection met again before the writer has named it is found in each of its
/// places, and an instance that failed on one value writes the next.
#[test]
fn a_collection_is_written_in_itself_and_after_an_error() {
    let answer = lines_of(
        "itself",
        "value = .Array~of(1)\n\
         value~~append(value)~append(.Array~of(value))\n\
         say .Yaml~toYaml(value)~makeArray~toString('L', '/')\n\
         emitter = .YamlEmitter~new\n\
         list = .Array~new\n\
         list~append(.YamlTagged~new('!t', list))\n\
         call try list\n\
         list[1] = .YamlTagged~new('!t', 2)\n\
         call try list\n\
         exit\n\
         try: signal on syntax\n\
         say emitter~emit(arg(1))~makeArray~toString('L', '/')\n\
         return\n\
         syntax: say condition('o')~code\n\
         return",
    );
    assert_eq!(
        answer,
        ["&id001/- 1/- *id001/-/  - *id001", "11.1", "- !t 2"]
    );
}

/// A collection equals itself also where it is its own item, which a
/// comparison of the items never ends.
#[test]
fn a_collection_equals_itself() {
    let answer = lines_of(
        "equal",
        "value = .Array~of(1)\n\
         value~append(value)\n\
         say yaml.deepEqual(value, value)",
    );
    assert_eq!(answer, ["1"]);
}

/// Named and numeric references can be adjacent, with literal text
/// before, between and after them.
#[test]
fn xml_entities_decode_in_order() {
    let answer = lines_of(
        "entities",
        r#"
parser = .Yaml~new
do body over 'plain text', 'a&amp;&lt;&gt;&quot;&apos;&#65;&#x20ac;z', '&amp;', 'x&amp;y&lt;z', 'trailing&amp'
  text = '<yaml><document><scalar type="str">'body'</scalar></document></yaml>'
  say parser~parseXml(text)~c2x
end
do body over '&unknown;', '&bad', '&;', '&#xZZ;'
  call try body
end
exit
try: signal on syntax
  text = '<yaml><document><scalar type="str">'arg(1)'</scalar></document></yaml>'
  say parser~parseXml(text)
  return
syntax:
  say condition('o')~code
  return
"#,
    );
    assert_eq!(
        answer,
        [
            "706C61696E2074657874",
            "61263C3E222741E282AC7A",
            "26",
            "7826793C7A",
            "747261696C696E6726",
            "88.941",
            "88.941",
            "88.941",
            "88.941",
        ]
    );
}

/// A folded line breaks at a single blank, not at one of a run of blanks;
/// an unbroken word can extend beyond the nominal line width.
#[test]
fn folded_lines_preserve_breaks() {
    let answer = lines_of(
        "folded",
        r#"
do body over 'word '~copies(30)'end', 'x'~copies(80)'  x', 'x'~copies(80)' y', 'abc '~copies(20)'  d', 'a'~copies(74)' b c d', 'a'~copies(73)' b c d'
  text = body'0a'x
  yaml = .Yaml~toYaml(text)
  say yaml~makeArray~toString('L', '/')
  say (.Yaml~new~parseString(yaml) == text)
end
"#,
    );
    let words = "word ".repeat(14) + "word";
    let abc = "abc ".repeat(17) + "abc";
    assert_eq!(
        answer,
        [
            format!(">/  {words}/  {words}/  end"),
            "1".into(),
            format!(">/  {}  x", "x".repeat(80)),
            "1".into(),
            format!(">/  {}/  y", "x".repeat(80)),
            "1".into(),
            format!(">/  {abc}/  abc abc   d"),
            "1".into(),
            format!(">/  {}/  b c d", "a".repeat(74)),
            "1".into(),
            format!(">/  {}/  b c d", "a".repeat(73)),
            "1".into(),
        ]
    );
}

/// The empty line between two documents is no part of a text that keeps the
/// line ends behind it (`r[pkg.yaml.write.back]`).
#[test]
fn a_document_keeps_its_line_ends_before_another_one() {
    let answer = lines_of(
        "documents",
        "nl = '0a'x\n\
         texts = .Array~of('a', 'b'nl, 'c'nl || nl, 'd'nl || nl || nl, .Array~of('e'nl || nl), 'f')\n\
         back = .Yaml~new~parseAll(.Yaml~toYamlAll(texts))\n\
         say back~items\n\
         do n = 1 to texts~items\n\
         say yaml.deepEqual(texts[n], back[n])\n\
         end",
    );
    assert_eq!(answer, ["6", "1", "1", "1", "1", "1", "1"]);
}
