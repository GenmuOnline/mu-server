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
fn a_character_name_must_have_text_before_the_wire_terminator() {
    assert!(!name_fits("", TextEncoding::Ascii));
    assert!(!name_fits("Al\0ba", TextEncoding::Ascii));
}

#[test]
fn the_dark_lord_can_be_available_while_the_magic_gladiator_is_locked() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&path, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("season 1");
    let classes = Classes::from(&generation.classes[..]);

    assert_eq!(classes.highest_available(&[]), 4);
    assert!(!classes.find(3).unwrap().allowed_for(&[]));
}

#[test]
fn the_highest_class_in_the_list_must_be_enabled() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let mut generation = content::load_for_world(&path, "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("season 1");
    generation.classes.retain(|class| class.key.0 == "dark_knight");

    assert_eq!(Classes::from(&generation.classes[..]).highest_available(&[]), 1);
}
