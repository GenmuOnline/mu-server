use std::fmt::Write;

// SQLx refuses to start an existing installation if a released migration changes.
const RELEASED: [(i64, &str); 5] = [
    (
        1,
        "2c3cfb59c96bfcd2b79a1a489f61fbf912521cc5afa14689a276e1468223275f6d65338eb3e36ae50bd9cc36c6c62173",
    ),
    (
        2,
        "23609635072c0d3f938c90e1ac0cb4576bd7a7b521f74f19f6c68f8c73d42f481abe156edc75995026009f327768d79a",
    ),
    (
        3,
        "858849eb4344d801e833402d5efbe346c0342fd13c497307c1e2bcb53d938066d069eea779631ddc40cfe5a34ac832c0",
    ),
    (
        4,
        "4887a5ff7cbfa28237e9fdf46d7d516a3b86ebd9e9534d8fd0feb8d4e4bc974864cff30ddf442c8f265fd511abe7c00e",
    ),
    (
        6,
        "fc4b90d2e888aa53002922ed55d2a91f3751d6c85e23439003ca50bec4242e8aecb7116c9ad6510c94a1ac8d23692a69",
    ),
];

#[test]
fn released_migrations_are_never_edited() {
    let embedded = sqlx::migrate!("./migrations");
    assert_eq!(
        embedded.iter().len(),
        RELEASED.len(),
        "each migration needs a pinned checksum"
    );
    for (migration, (version, checksum)) in embedded.iter().zip(RELEASED) {
        assert_eq!(migration.version, version);
        let mut actual = String::new();
        for byte in migration.checksum.iter() {
            write!(actual, "{byte:02x}").unwrap();
        }
        assert_eq!(actual, checksum, "migration {version} changed after release");
    }
}

#[test]
fn an_unsupported_server_names_both_postgresql_versions_before_migrations() {
    let error = super::require_supported_version(Some(170_009)).unwrap_err().to_string();
    assert!(error.contains("PostgreSQL 18") && error.contains("17.9"), "{error}");
    assert!(super::require_supported_version(Some(180_000)).is_ok());
    assert!(super::require_supported_version(Some(190_001)).is_ok());
    assert!(super::require_supported_version(None).is_err());
}
