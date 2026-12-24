//! Changes one field of one item in a catalog text.

/// Fails when that item does not have the field, so that no edit lands on its neighbour.
#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
pub fn edit_item(items: &str, key: &str, from: &str, to: &str) -> String {
    let start = items.find(&format!("key = \"{key}\"")).expect("item in the catalog");
    let (before, item) = items.split_at(start);
    let (record, after) = item.split_at(item.find("[[item]]").unwrap_or(item.len()));
    assert!(record.contains(from), "{key} has no {from}");
    format!("{before}{}{after}", record.replacen(from, to, 1))
}
