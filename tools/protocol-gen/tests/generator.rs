use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use protocol_gen::{Mode, run};

/// A folder of its own that is removed afterwards.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> io::Result<Tree> {
        let root = std::env::temp_dir().join(format!("protocol-gen-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("protocols/test-profile/connect"))?;
        let profile = "profile = \"test-profile\"\nmodule = \"test_profile\"\ndescription = \"prueba\"\ntypes = [\"connect\"]\nhighest_world_code = 499\nworld_code_status = \"verified\"\n";
        fs::write(root.join("protocols/test-profile/profile.toml"), profile)?;
        Ok(Tree { root })
    }

    fn message(&self, file: &str, text: &str) -> io::Result<()> {
        fs::write(self.root.join("protocols/test-profile/connect").join(file), text)
    }

    fn exists(&self, path: &str) -> bool {
        Path::new(&self.root).join(path).exists()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn message(name: &str, code: u8, body: &str) -> String {
    format!(
        "message = \"{name}\"\ndirection = \"client-to-server\"\nheader = \"C1\"\ncode = {code}\nstatus = \"verified\"\nsent_when = \"x\"\neffect = \"y\"\nevidence = [\"z\"]\n{body}"
    )
}

fn field(at: usize, kind: &str, name: &str) -> String {
    format!("\n[[field]]\nat = {at}\ntype = \"{kind}\"\nname = \"{name}\"\n")
}

fn failure(tree: &Tree) -> String {
    match run(&tree.root, Mode::Write) {
        Err(problem) => problem.to_string(),
        Ok(_) => "it did not fail".to_owned(),
    }
}

#[test]
fn rejects_two_fields_that_overlap() {
    let tree = Tree::new("overlap").unwrap();
    let body = field(3, "u16-le", "first") + &field(4, "u8", "second");
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(
        error.contains("one.toml") && error.contains("`first` and `second` overlap"),
        "{error}"
    );
}

#[test]
fn rejects_a_field_past_the_declared_length() {
    let tree = Tree::new("length").unwrap();
    let body = "length = 4\n".to_owned() + &field(3, "u16-le", "wide");
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(error.contains("past the declared length 4"), "{error}");
}

#[test]
fn rejects_a_list_without_its_count_field() {
    let tree = Tree::new("count").unwrap();
    let list = "\n[[field]]\nat = 3\ntype = \"list\"\nname = \"worlds\"\ncount = \"how_many\"\nstride = 2\n\n[[field.each]]\nat = 0\ntype = \"u16-le\"\nname = \"code\"\n";
    tree.message("one.toml", &message("One", 1, list)).unwrap();
    let error = failure(&tree);
    assert!(error.contains("`how_many`, which is not a number field"), "{error}");
}

#[test]
fn rejects_two_messages_with_the_same_code_and_direction() {
    let tree = Tree::new("clash").unwrap();
    tree.message("one.toml", &message("One", 7, "")).unwrap();
    tree.message("two.toml", &message("Two", 7, "")).unwrap();
    let error = failure(&tree);
    assert!(
        error.contains("two.toml") && error.contains("share a code and a direction"),
        "{error}"
    );
}

#[test]
fn manual_server_messages_can_share_a_code_only_with_distinct_exact_lengths() {
    let tree = Tree::new("manual-lengths").unwrap();
    let manual = |name, length| {
        message(
            name,
            7,
            &format!("manual = true\nexact_length = true\nlength = {length}\n"),
        )
        .replace("client-to-server", "server-to-client")
    };
    tree.message("one.toml", &manual("One", 4)).unwrap();
    tree.message("two.toml", &manual("Two", 5)).unwrap();
    assert!(run(&tree.root, Mode::Write).is_ok());
    tree.message("two.toml", &manual("Two", 4)).unwrap();
    assert!(failure(&tree).contains("share a code and a direction"));
    tree.message(
        "two.toml",
        &manual("Two", 5).replace("exact_length = true", "exact_length = false"),
    )
    .unwrap();
    assert!(failure(&tree).contains("share a code and a direction"));
}

#[test]
fn rejects_an_example_whose_bytes_do_not_match_its_value() {
    let tree = Tree::new("example").unwrap();
    let body = field(3, "u8", "level")
        + "\n[[example]]\nsource = \"captured\"\nbytes = \"C1 04 01 08\"\nvalue = { level = 9 }\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(error.contains("one.toml") && error.contains("field `level`"), "{error}");
}

#[test]
fn names_file_and_line_of_an_unknown_key() {
    let tree = Tree::new("unknown").unwrap();
    tree.message("one.toml", &message("One", 1, "colour = \"red\"\n"))
        .unwrap();
    let error = failure(&tree);
    assert!(
        error.contains("one.toml") && error.contains("line 9") && error.contains("colour"),
        "{error}"
    );
}

#[test]
fn writes_nothing_when_one_file_is_wrong() {
    let tree = Tree::new("nothing").unwrap();
    tree.message("good.toml", &message("Good", 1, "")).unwrap();
    tree.message("bad.toml", &message("Bad", 2, "colour = \"red\"\n"))
        .unwrap();
    assert!(run(&tree.root, Mode::Write).is_err());
    assert!(!tree.exists("crates") && !tree.exists("docs"));
}

#[test]
fn a_new_message_page_ends_without_an_extra_blank_line() {
    let tree = Tree::new("page-ending").unwrap();
    tree.message("good.toml", &message("Good", 1, "")).unwrap();
    run(&tree.root, Mode::Write).unwrap();
    let page = fs::read_to_string(tree.root.join("docs/protocols/test-profile/connect/good.md")).unwrap();
    assert!(page.ends_with("|\n"), "{page:?}");
}

#[test]
fn check_fails_after_a_generated_file_is_edited_by_hand() {
    let tree = Tree::new("check").unwrap();
    tree.message("good.toml", &message("Good", 1, "")).unwrap();
    run(&tree.root, Mode::Write).unwrap();
    assert!(run(&tree.root, Mode::Check).unwrap().is_empty());
    let generated = tree.root.join("crates/protocol/src/profiles/test_profile/connect.rs");
    fs::write(&generated, "// edited\n").unwrap();
    assert_eq!(run(&tree.root, Mode::Check).unwrap().len(), 1);
}

#[test]
fn rejects_a_client_charset_on_a_number() {
    let tree = Tree::new("number-charset").unwrap();
    let body = field(3, "u8", "number") + "charset = \"client\"\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(
        error.contains("only text and secret fields can declare `charset`"),
        "{error}"
    );
}

#[test]
fn rejects_a_non_ascii_client_text_example() {
    let tree = Tree::new("example-charset").unwrap();
    let body = field(3, "text", "name")
        + "length = 3\ncharset = \"client\"\n\n[[example]]\nsource = \"example\"\nbytes = \"C1 06 01 C3 A9 00\"\nvalue = { name = \"é\" }\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(error.contains("the example for `name` must use ASCII"), "{error}");
}

#[test]
fn rejects_a_non_ascii_manual_text_example() {
    let tree = Tree::new("manual-charset").unwrap();
    let body = "manual = true\n".to_owned()
        + &field(3, "text", "name")
        + "length = 3\ncharset = \"client\"\n\n[[example]]\nsource = \"example\"\nbytes = \"C1 06 01 C3 A9 00\"\nvalue = { name = \"é\" }\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    let error = failure(&tree);
    assert!(error.contains("the example for `name` must use ASCII"), "{error}");
}

#[test]
fn a_field_named_encoding_keeps_its_own_value() {
    let tree = Tree::new("encoding-field").unwrap();
    let body = field(3, "u8", "encoding") + &field(4, "text", "name") + "length = 3\ncharset = \"client\"\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();
    run(&tree.root, Mode::Write).unwrap();
    let generated = fs::read_to_string(tree.root.join("crates/protocol/src/profiles/test_profile/connect.rs")).unwrap();

    assert!(generated.contains("let encoding = reader.u8(3);"));
    assert!(
        generated.contains("reader.text(4, 3, \"name\", client_encoding)?"),
        "{generated}"
    );
}

#[test]
fn rejects_a_message_field_named_client_encoding() {
    let tree = Tree::new("reserved-encoding-field").unwrap();
    let body = field(3, "u8", "client_encoding") + &field(4, "text", "name") + "length = 3\ncharset = \"client\"\n";
    tree.message("one.toml", &message("One", 1, &body)).unwrap();

    let error = failure(&tree);
    assert!(error.contains("`client_encoding` is reserved"), "{error}");
}

#[test]
fn rejects_a_list_entry_field_named_client_encoding() {
    let tree = Tree::new("reserved-encoding-entry").unwrap();
    let body = field(3, "u8", "count")
        + r#"
[[field]]
at = 4
type = "list"
name = "entries"
count = "count"
stride = 4

[[field.each]]
at = 0
type = "u8"
name = "client_encoding"

[[field.each]]
at = 1
type = "text"
name = "name"
length = 3
charset = "client"
"#;
    tree.message("one.toml", &message("One", 1, &body)).unwrap();

    let error = failure(&tree);
    assert!(error.contains("`client_encoding` is reserved"), "{error}");
}
