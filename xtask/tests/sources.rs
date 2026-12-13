use xtask::sources::{
    ASSET_FIELDS, Inventory, InventoryFault, ObservedFile, PreservationFault, REQUIRED_FIELDS,
    UnsavedFault,
};

const DIGEST: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const OTHER_DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

const COMPLETE: [(&str, &str); 6] = [
    ("url", "https://example.com/board.h"),
    ("retrieved", "2026-11-15"),
    ("model", "ESP32-P4-Knob-Touch-AMOLED-1.75"),
    ("revision", "commit 7671170"),
    ("license", "Apache-2.0"),
    ("unverified", "Correspondence with the delivered board"),
];

fn record(fields: &[(&str, &str)]) -> String {
    let mut text = String::from("[[source]]\n");
    for (key, value) in fields {
        text.push_str(&format!("{key} = \"{value}\"\n"));
    }
    text
}

fn with(extra: &[(&'static str, &'static str)]) -> String {
    let mut fields = COMPLETE.to_vec();
    fields.extend_from_slice(extra);
    record(&fields)
}

fn observed(local_file: &str, sha256: &str) -> ObservedFile {
    ObservedFile {
        local_file: local_file.to_owned(),
        sha256: sha256.to_owned(),
    }
}

#[test]
fn a_complete_record_is_accepted() -> Result<(), InventoryFault> {
    let inventory = Inventory::parse(&record(&COMPLETE))?;
    assert_eq!(inventory.sources().len(), 1);
    assert_eq!(inventory.sources()[0].url(), "https://example.com/board.h");
    assert!(inventory.sources()[0].preserved().is_none());
    Ok(())
}

#[test]
fn each_required_field_is_enforced_while_the_others_hold() {
    for field in REQUIRED_FIELDS {
        let absent: Vec<_> = COMPLETE
            .iter()
            .copied()
            .filter(|(key, _)| *key != field)
            .collect();
        assert_eq!(
            Inventory::parse(&record(&absent)).err(),
            Some(InventoryFault::MissingField { record: 0, field }),
            "{field} absent"
        );
        let empty: Vec<_> = COMPLETE
            .iter()
            .map(|(key, value)| (*key, if *key == field { "" } else { *value }))
            .collect();
        assert_eq!(
            Inventory::parse(&record(&empty)).err(),
            Some(InventoryFault::MissingField { record: 0, field }),
            "{field} empty"
        );
    }
}

#[test]
fn a_later_incomplete_record_is_reported_by_its_position() {
    let incomplete = record(&COMPLETE[1..]);
    let text = format!("{}{incomplete}", record(&COMPLETE));
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::MissingField {
            record: 1,
            field: "url"
        })
    );
}

#[test]
fn an_inventory_without_sources_is_rejected() {
    assert_eq!(Inventory::parse("").err(), Some(InventoryFault::NoSources));
    assert_eq!(
        Inventory::parse("source = []\n").err(),
        Some(InventoryFault::NoSources)
    );
    assert_eq!(
        Inventory::parse("source = \"board.h\"\n").err(),
        Some(InventoryFault::NoSources)
    );
}

#[test]
fn invalid_toml_is_rejected() {
    assert!(matches!(
        Inventory::parse("[[source]\n"),
        Err(InventoryFault::Syntax(_))
    ));
}

#[test]
fn a_preserved_file_carries_its_digest() -> Result<(), InventoryFault> {
    let text = with(&[
        ("local_file", "upstream/vendor/board.h"),
        ("sha256", DIGEST),
    ]);
    let inventory = Inventory::parse(&text)?;
    let preserved = inventory.sources()[0].preserved();
    assert_eq!(
        preserved.map(|file| (file.local_file(), file.sha256())),
        Some(("upstream/vendor/board.h", DIGEST))
    );
    Ok(())
}

#[test]
fn a_preserved_file_and_its_digest_come_together() {
    assert_eq!(
        Inventory::parse(&with(&[("local_file", "upstream/board.h")])).err(),
        Some(InventoryFault::FileWithoutDigest { record: 0 })
    );
    assert_eq!(
        Inventory::parse(&with(&[("sha256", DIGEST)])).err(),
        Some(InventoryFault::DigestWithoutFile { record: 0 })
    );
}

#[test]
fn a_digest_is_sixty_four_lowercase_hexadecimal_digits() {
    let uppercase = DIGEST.to_uppercase();
    let short = &DIGEST[1..];
    let long = format!("{DIGEST}0");
    let foreign = format!("g{}", &DIGEST[1..]);
    for digest in [
        uppercase.as_str(),
        short,
        long.as_str(),
        foreign.as_str(),
        "",
    ] {
        let text = format!(
            "{}local_file = \"upstream/board.h\"\nsha256 = \"{digest}\"\n",
            record(&COMPLETE)
        );
        assert_eq!(
            Inventory::parse(&text).err(),
            Some(InventoryFault::MalformedDigest { record: 0 }),
            "{digest}"
        );
    }
}

#[test]
fn a_preserved_path_stays_inside_the_preserved_directory() {
    for path in [
        "board.h",
        "/upstream/board.h",
        "../upstream/board.h",
        "upstream/../board.h",
        "upstream/./board.h",
        "upstream//board.h",
        "upstream/",
        "upstream",
        "other/board.h",
        "upstream\\\\board.h",
    ] {
        let text = format!(
            "{}local_file = \"{path}\"\nsha256 = \"{DIGEST}\"\n",
            record(&COMPLETE)
        );
        assert_eq!(
            Inventory::parse(&text).err(),
            Some(InventoryFault::PathOutsidePreservedDirectory { record: 0 }),
            "{path}"
        );
    }
}

#[test]
fn two_records_cannot_claim_one_file() {
    let one = with(&[("local_file", "upstream/board.h"), ("sha256", DIGEST)]);
    let text = format!("{one}{one}");
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::DuplicateFile { record: 1 })
    );
}

#[test]
fn preserved_files_must_exist_match_and_be_listed() -> Result<(), InventoryFault> {
    let text = format!(
        "{}{}{}",
        with(&[("local_file", "upstream/a.h"), ("sha256", DIGEST)]),
        with(&[("local_file", "upstream/b.h"), ("sha256", OTHER_DIGEST)]),
        record(&COMPLETE)
    );
    let inventory = Inventory::parse(&text)?;
    let a = observed("upstream/a.h", DIGEST);
    let b = observed("upstream/b.h", OTHER_DIGEST);

    assert_eq!(inventory.check_preserved(&[a.clone(), b.clone()]), Ok(()));
    assert_eq!(inventory.check_preserved(&[b.clone(), a.clone()]), Ok(()));
    assert_eq!(
        inventory.check_preserved(std::slice::from_ref(&a)),
        Err(PreservationFault::Missing {
            local_file: "upstream/b.h".to_owned()
        })
    );
    assert_eq!(
        inventory.check_preserved(&[a.clone(), observed("upstream/b.h", DIGEST)]),
        Err(PreservationFault::DigestMismatch {
            local_file: "upstream/b.h".to_owned(),
            actual: DIGEST.to_owned()
        })
    );
    assert_eq!(
        inventory.check_preserved(&[a, b, observed("upstream/c.h", DIGEST)]),
        Err(PreservationFault::Unlisted {
            local_file: "upstream/c.h".to_owned()
        })
    );
    Ok(())
}

fn planned(inventory: &Inventory, present: &[ObservedFile]) -> Vec<String> {
    inventory
        .retrievals(present)
        .filter_map(|source| source.preserved())
        .map(|file| file.local_file().to_owned())
        .collect()
}

#[test]
fn absent_and_altered_preserved_files_are_planned_for_retrieval() -> Result<(), InventoryFault> {
    let text = format!(
        "{}{}{}",
        with(&[("local_file", "upstream/a.h"), ("sha256", DIGEST)]),
        with(&[("local_file", "upstream/b.h"), ("sha256", OTHER_DIGEST)]),
        record(&COMPLETE)
    );
    let inventory = Inventory::parse(&text)?;
    let a = observed("upstream/a.h", DIGEST);
    let b = observed("upstream/b.h", OTHER_DIGEST);

    assert!(planned(&inventory, &[a.clone(), b]).is_empty());
    assert_eq!(
        planned(&inventory, std::slice::from_ref(&a)),
        ["upstream/b.h"]
    );
    assert_eq!(
        planned(&inventory, &[a, observed("upstream/b.h", DIGEST)]),
        ["upstream/b.h"]
    );
    assert_eq!(planned(&inventory, &[]), ["upstream/a.h", "upstream/b.h"]);
    Ok(())
}

#[test]
fn an_unsaved_file_carries_its_digest() -> Result<(), InventoryFault> {
    let text = with(&[("unsaved_file", "component/driver.c"), ("sha256", DIGEST)]);
    let inventory = Inventory::parse(&text)?;
    let source = &inventory.sources()[0];
    assert!(source.preserved().is_none());
    assert_eq!(
        source.unsaved().map(|file| (file.file(), file.sha256())),
        Some(("component/driver.c", DIGEST))
    );
    Ok(())
}

#[test]
fn an_unsaved_file_needs_its_digest() {
    assert_eq!(
        Inventory::parse(&with(&[("unsaved_file", "component/driver.c")])).err(),
        Some(InventoryFault::FileWithoutDigest { record: 0 })
    );
    let text = with(&[("unsaved_file", "component/driver.c"), ("sha256", "abc")]);
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::MalformedDigest { record: 0 })
    );
}

#[test]
fn a_record_names_one_place_for_its_bytes() {
    let text = with(&[
        ("local_file", "upstream/driver.c"),
        ("unsaved_file", "component/driver.c"),
        ("sha256", DIGEST),
    ]);
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::TwoPlaces { record: 0 })
    );
    let text = with(&[
        ("local_file", "upstream/driver.c"),
        ("unsaved_file", "component/driver.c"),
    ]);
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::TwoPlaces { record: 0 })
    );
}

#[test]
fn an_unsaved_path_stays_inside_the_unsaved_directory() {
    for path in [
        "",
        "/driver.c",
        "../driver.c",
        "component/../driver.c",
        "component/./driver.c",
        "component//driver.c",
        "component/",
        "component\\\\driver.c",
    ] {
        let text = format!(
            "{}unsaved_file = \"{path}\"\nsha256 = \"{DIGEST}\"\n",
            record(&COMPLETE)
        );
        assert_eq!(
            Inventory::parse(&text).err(),
            Some(InventoryFault::PathOutsideUnsavedDirectory { record: 0 }),
            "{path}"
        );
    }
}

#[test]
fn two_records_cannot_claim_one_unsaved_file() {
    let one = with(&[("unsaved_file", "component/driver.c"), ("sha256", DIGEST)]);
    let text = format!("{one}{one}");
    assert_eq!(
        Inventory::parse(&text).err(),
        Some(InventoryFault::DuplicateFile { record: 1 })
    );
}

#[test]
fn unsaved_files_must_exist_match_and_be_listed() -> Result<(), InventoryFault> {
    let text = format!(
        "{}{}{}{}",
        with(&[("unsaved_file", "component/a.h"), ("sha256", DIGEST)]),
        with(&[("unsaved_file", "component/b.h"), ("sha256", OTHER_DIGEST)]),
        with(&[("local_file", "upstream/c.h"), ("sha256", DIGEST)]),
        record(&COMPLETE)
    );
    let inventory = Inventory::parse(&text)?;
    let a = observed("component/a.h", DIGEST);
    let b = observed("component/b.h", OTHER_DIGEST);

    assert_eq!(inventory.check_unsaved(&[a.clone(), b.clone()]), Ok(()));
    assert_eq!(inventory.check_unsaved(&[b.clone(), a.clone()]), Ok(()));
    assert_eq!(
        inventory.check_unsaved(std::slice::from_ref(&a)),
        Err(UnsavedFault::Absent {
            file: "component/b.h".to_owned()
        })
    );
    assert_eq!(
        inventory.check_unsaved(&[]),
        Err(UnsavedFault::Absent {
            file: "component/a.h".to_owned()
        })
    );
    assert_eq!(
        inventory.check_unsaved(&[a.clone(), observed("component/b.h", DIGEST)]),
        Err(UnsavedFault::DigestMismatch {
            file: "component/b.h".to_owned(),
            actual: DIGEST.to_owned()
        })
    );
    assert_eq!(
        inventory.check_unsaved(&[a, b, observed("component/c.h", DIGEST)]),
        Err(UnsavedFault::Unlisted {
            file: "component/c.h".to_owned()
        })
    );
    Ok(())
}

#[test]
fn each_place_is_checked_without_the_files_of_the_other() -> Result<(), InventoryFault> {
    let text = format!(
        "{}{}",
        with(&[("unsaved_file", "component/a.h"), ("sha256", DIGEST)]),
        with(&[("local_file", "upstream/c.h"), ("sha256", OTHER_DIGEST)]),
    );
    let inventory = Inventory::parse(&text)?;
    let unsaved = observed("component/a.h", DIGEST);
    let preserved = observed("upstream/c.h", OTHER_DIGEST);

    assert_eq!(
        inventory.check_preserved(std::slice::from_ref(&preserved)),
        Ok(())
    );
    assert_eq!(
        inventory.check_unsaved(std::slice::from_ref(&unsaved)),
        Ok(())
    );
    assert_eq!(
        inventory.check_preserved(&[preserved, observed("upstream/component/a.h", DIGEST)]),
        Err(PreservationFault::Unlisted {
            local_file: "upstream/component/a.h".to_owned()
        })
    );
    assert_eq!(
        inventory.check_unsaved(&[unsaved, observed("upstream/c.h", OTHER_DIGEST)]),
        Err(UnsavedFault::Unlisted {
            file: "upstream/c.h".to_owned()
        })
    );
    Ok(())
}

fn planned_unsaved(inventory: &Inventory, present: &[ObservedFile]) -> Vec<String> {
    inventory
        .unsaved_retrievals(present)
        .filter_map(|source| source.unsaved())
        .map(|file| file.file().to_owned())
        .collect()
}

#[test]
fn absent_and_altered_unsaved_files_are_planned_for_retrieval() -> Result<(), InventoryFault> {
    let text = format!(
        "{}{}{}{}",
        with(&[("unsaved_file", "component/a.h"), ("sha256", DIGEST)]),
        with(&[("unsaved_file", "component/b.h"), ("sha256", OTHER_DIGEST)]),
        with(&[("local_file", "upstream/c.h"), ("sha256", DIGEST)]),
        record(&COMPLETE)
    );
    let inventory = Inventory::parse(&text)?;
    let a = observed("component/a.h", DIGEST);
    let b = observed("component/b.h", OTHER_DIGEST);

    assert!(planned_unsaved(&inventory, &[a.clone(), b]).is_empty());
    assert_eq!(
        planned_unsaved(&inventory, std::slice::from_ref(&a)),
        ["component/b.h"]
    );
    assert_eq!(
        planned_unsaved(&inventory, &[a, observed("component/b.h", DIGEST)]),
        ["component/b.h"]
    );
    assert_eq!(
        planned_unsaved(&inventory, &[]),
        ["component/a.h", "component/b.h"]
    );
    assert_eq!(planned(&inventory, &[]), ["upstream/c.h"]);
    Ok(())
}

#[test]
fn a_snapshot_names_an_existing_internet_archive_capture() -> Result<(), InventoryFault> {
    let snapshot = "https://web.archive.org/web/20260101000000/https://example.com/board.h";
    let inventory = Inventory::parse(&with(&[("snapshot", snapshot)]))?;
    assert_eq!(inventory.sources().len(), 1);
    for malformed in [
        "",
        "https://example.com/board.h",
        "http://web.archive.org/web/20260101000000/https://example.com/board.h",
        "https://web.archive.org/web/2026/https://example.com/board.h",
        "https://web.archive.org/web/20260101000000/",
    ] {
        assert_eq!(
            Inventory::parse(&with(&[("snapshot", malformed)])).err(),
            Some(InventoryFault::MalformedSnapshot { record: 0 }),
            "{malformed}"
        );
    }
    Ok(())
}

const ASSET: [(&str, &str); 5] = [
    ("url", "https://example.com/font.ttf"),
    ("retrieved", "2026-11-16"),
    ("revision", "commit cc39c4c"),
    ("license", "OFL-1.1"),
    ("role", "Text coverage tables"),
];

#[test]
fn an_asset_record_states_its_role_in_place_of_the_hardware_fields() {
    assert_eq!(
        Inventory::parse_assets(&record(&ASSET)).map(|inventory| inventory.sources().len()),
        Ok(1)
    );
    assert_eq!(
        ASSET_FIELDS,
        ["url", "retrieved", "revision", "license", "role"]
    );
    for field in ASSET_FIELDS {
        let absent: Vec<_> = ASSET
            .iter()
            .copied()
            .filter(|(key, _)| *key != field)
            .collect();
        assert_eq!(
            Inventory::parse_assets(&record(&absent)).err(),
            Some(InventoryFault::MissingField { record: 0, field }),
            "{field} absent"
        );
        let empty: Vec<_> = ASSET
            .iter()
            .map(|(key, value)| (*key, if *key == field { "" } else { *value }))
            .collect();
        assert_eq!(
            Inventory::parse_assets(&record(&empty)).err(),
            Some(InventoryFault::MissingField { record: 0, field }),
            "{field} empty"
        );
    }
    assert_eq!(
        Inventory::parse_assets(&record(&COMPLETE)).err(),
        Some(InventoryFault::MissingField {
            record: 0,
            field: "role"
        })
    );
    assert_eq!(
        Inventory::parse(&record(&ASSET)).err(),
        Some(InventoryFault::MissingField {
            record: 0,
            field: "model"
        })
    );
}

#[test]
fn an_asset_file_obeys_the_rules_of_a_preserved_file() {
    let mut fields = ASSET.to_vec();
    fields.extend([("local_file", "../font.ttf"), ("sha256", DIGEST)]);
    assert_eq!(
        Inventory::parse_assets(&record(&fields)).err(),
        Some(InventoryFault::PathOutsidePreservedDirectory { record: 0 })
    );
    let mut fields = ASSET.to_vec();
    fields.extend([("local_file", "upstream/font.ttf"), ("sha256", "abc")]);
    assert_eq!(
        Inventory::parse_assets(&record(&fields)).err(),
        Some(InventoryFault::MalformedDigest { record: 0 })
    );
    let mut fields = ASSET.to_vec();
    fields.extend([("local_file", "upstream/font.ttf"), ("sha256", DIGEST)]);
    let kept = Inventory::parse_assets(&record(&fields))
        .map(|inventory| inventory.sources()[0].preserved().cloned());
    assert_eq!(
        kept.map(|file| file.map(|file| file.local_file().to_owned())),
        Ok(Some("upstream/font.ttf".to_owned()))
    );
}

#[test]
fn an_asset_record_names_no_unsaved_file() {
    let mut fields = ASSET.to_vec();
    fields.extend([("unsaved_file", "font/font.ttf"), ("sha256", DIGEST)]);
    assert_eq!(
        Inventory::parse_assets(&record(&fields)).err(),
        Some(InventoryFault::UnsavedAsset { record: 0 })
    );
    let mut fields = ASSET.to_vec();
    fields.extend([("unsaved_file", "font/font.ttf")]);
    assert_eq!(
        Inventory::parse_assets(&record(&fields)).err(),
        Some(InventoryFault::UnsavedAsset { record: 0 })
    );
}
