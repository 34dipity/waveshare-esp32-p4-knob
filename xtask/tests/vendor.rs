use xtask::vendor::{Content, Entry, Record, RecordFault, TreeFault, check_tree};

const ONE: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const TWO: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

const REQUIRED: [(&str, &str); 7] = [
    ("name", "esp-idf-svc"),
    ("version", "0.53.0"),
    ("source", "https://crates.io/crates/esp-idf-svc/0.53.0"),
    ("commit", "d42a67836f965eb6fd5d2b04785ab294751c6aa7"),
    ("retrieved", "2026-11-16"),
    ("license", "MIT OR Apache-2.0"),
    ("change", "Admit the host radio."),
];

fn record(fields: &[(&str, &str)], tail: &str) -> String {
    let mut text = String::new();
    for (key, value) in fields {
        text.push_str(&format!("{key} = \"{value}\"\n"));
    }
    text.push_str(tail);
    text
}

fn archived(modified: &str) -> String {
    record(
        &REQUIRED,
        &format!(
            "archive = \"upstream.crate\"\nsha256 = \"{ONE}\"\nmodified_files = [{modified}]\n"
        ),
    )
}

fn entry(path: &str, sha256: &str) -> Entry {
    Entry {
        path: path.to_owned(),
        sha256: sha256.to_owned(),
    }
}

#[test]
fn a_record_with_an_archive_is_accepted() -> Result<(), RecordFault> {
    let record = Record::parse(&archived("\"src/lib.rs\""))?;
    assert_eq!(record.name(), "esp-idf-svc");
    assert_eq!(record.modified_files(), ["src/lib.rs"]);
    assert_eq!(
        record.content(),
        &Content::Archive {
            file: "upstream.crate".to_owned(),
            sha256: ONE.to_owned()
        }
    );
    Ok(())
}

#[test]
fn a_record_with_file_digests_is_accepted() -> Result<(), RecordFault> {
    let tail = format!(
        "modified_files = []\n\n[[file]]\npath = \"src/a.c\"\nsha256 = \"{ONE}\"\n\n[[file]]\npath = \"src/b.c\"\nsha256 = \"{TWO}\"\n"
    );
    let record = Record::parse(&record(&REQUIRED, &tail))?;
    assert_eq!(
        record.content(),
        &Content::Files(Vec::from([entry("src/a.c", ONE), entry("src/b.c", TWO)]))
    );
    Ok(())
}

#[test]
fn each_provenance_field_is_enforced_while_the_others_hold() {
    for (field, _) in REQUIRED {
        let rest: Vec<_> = REQUIRED
            .iter()
            .copied()
            .filter(|(key, _)| *key != field)
            .collect();
        let tail =
            format!("archive = \"upstream.crate\"\nsha256 = \"{ONE}\"\nmodified_files = []\n");
        assert_eq!(
            Record::parse(&record(&rest, &tail)).err(),
            Some(RecordFault::MissingField(field)),
            "{field}"
        );
    }
    let tail = format!("archive = \"upstream.crate\"\nsha256 = \"{ONE}\"\n");
    assert_eq!(
        Record::parse(&record(&REQUIRED, &tail)).err(),
        Some(RecordFault::MissingField("modified_files"))
    );
}

#[test]
fn a_record_names_exactly_one_upstream_content() {
    assert_eq!(
        Record::parse(&record(&REQUIRED, "modified_files = []\n")).err(),
        Some(RecordFault::NoUpstreamContent)
    );
    assert_eq!(
        Record::parse(&record(
            &REQUIRED,
            "archive = \"upstream.crate\"\nmodified_files = []\n"
        ))
        .err(),
        Some(RecordFault::MalformedDigest)
    );
    let both = format!(
        "archive = \"upstream.crate\"\nsha256 = \"{ONE}\"\nmodified_files = []\n\n[[file]]\npath = \"a\"\nsha256 = \"{ONE}\"\n"
    );
    assert_eq!(
        Record::parse(&record(&REQUIRED, &both)).err(),
        Some(RecordFault::AmbiguousUpstreamContent)
    );
    let short = "modified_files = []\n\n[[file]]\npath = \"a\"\nsha256 = \"abc\"\n";
    assert_eq!(
        Record::parse(&record(&REQUIRED, short)).err(),
        Some(RecordFault::MalformedDigest)
    );
    assert!(matches!(
        Record::parse("name = ["),
        Err(RecordFault::Syntax(_))
    ));
}

#[test]
fn an_untouched_tree_matches_its_upstream() {
    let upstream = [entry("Cargo.toml", ONE), entry("src/lib.rs", TWO)];
    let tree = [entry("src/lib.rs", TWO), entry("Cargo.toml", ONE)];
    assert_eq!(check_tree(&[], &upstream, &tree), Ok(()));
}

#[test]
fn a_listed_modification_differs_and_every_other_file_matches() {
    let upstream = [entry("Cargo.toml", ONE), entry("src/lib.rs", ONE)];
    let modified = ["src/lib.rs".to_owned()];
    let changed = [entry("Cargo.toml", ONE), entry("src/lib.rs", TWO)];
    assert_eq!(check_tree(&modified, &upstream, &changed), Ok(()));
    assert_eq!(
        check_tree(&modified, &upstream, &upstream),
        Err(TreeFault::UnchangedModification {
            path: "src/lib.rs".to_owned()
        })
    );
    assert_eq!(
        check_tree(&[], &upstream, &changed),
        Err(TreeFault::Altered {
            path: "src/lib.rs".to_owned()
        })
    );
    assert_eq!(
        check_tree(&[], &upstream, &changed[..1]),
        Err(TreeFault::Missing {
            path: "src/lib.rs".to_owned()
        })
    );
    let extra = [
        entry("Cargo.toml", ONE),
        entry("src/lib.rs", ONE),
        entry("src/new.rs", TWO),
    ];
    assert_eq!(
        check_tree(&[], &upstream, &extra),
        Err(TreeFault::Unlisted {
            path: "src/new.rs".to_owned()
        })
    );
    assert_eq!(
        check_tree(&["src/gone.rs".to_owned()], &upstream, &upstream),
        Err(TreeFault::UnknownModification {
            path: "src/gone.rs".to_owned()
        })
    );
}

#[test]
fn the_radio_tree_keeps_the_publisher_files_without_local_driver_changes() -> Result<(), RecordFault>
{
    let record = Record::parse(include_str!("../../vendor/esp-extconn/UPSTREAM.toml"))?;
    assert!(
        record.modified_files().is_empty(),
        "{:?}",
        record.modified_files()
    );
    Ok(())
}
