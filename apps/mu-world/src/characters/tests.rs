use std::path::Path;

use protocol::TextEncoding;

use super::{Classes, name_fits};

#[test]
fn a_multibyte_character_name_must_fit_the_wire_field() {
    assert!(name_fits("ÑÑÑÑÑ", TextEncoding::Utf8));
    assert!(!name_fits("ÑÑÑÑÑa", TextEncoding::Utf8));
    assert!(name_fits("ÑÑÑÑÑa", TextEncoding::Windows1252));
}

#[test]
fn the_dark_lord_can_be_available_while_the_magic_gladiator_is_locked() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load(&path).unwrap();
    let classes = Classes::from(&generation);

    assert_eq!(classes.highest_available(&[]), 4);
    assert!(!classes.find(3).unwrap().allowed_for(&[]));
}
