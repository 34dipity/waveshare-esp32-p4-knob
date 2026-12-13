use sha2::{Digest, Sha256};
use xtask::{
    firmware::{Variant, check_radio_image},
    radio_image::Blob,
};

#[test]
fn variants_keep_the_payloads_of_the_previous_images() -> Result<(), &'static str> {
    for (variant, expected) in [
        ("radio-a", Blob::Board),
        ("emulator", Blob::Board),
        ("idf61", Blob::Board),
        ("radio-b", Blob::Registry),
    ] {
        assert_eq!(Blob::firmware(variant), Some(expected));
    }
    assert_eq!(Blob::firmware("unknown"), None);
    for (source, len, digest) in [
        (
            Blob::Board,
            259920,
            "6ca020e5d4a73d225758ba7c61462d3d610580657d5150414d14066939db3da1",
        ),
        (
            Blob::Registry,
            294176,
            "22a17e832b73c0408f8ab4974bf2b18b8cd28592cd032a52b7d31e60d4f75a74",
        ),
        (
            Blob::Calibration,
            144,
            "7c83ffcbde66978e3118399f2e51899a29a84dd45f15dceb80b212321bbe773b",
        ),
    ] {
        let bytes = source.decode(source.source())?;
        assert_eq!(bytes.len(), len);
        assert_eq!(format!("{:x}", Sha256::digest(bytes)), digest);
    }
    Ok(())
}

#[test]
fn a_substitution_or_a_truncated_header_stops_the_build() {
    for blob in [Blob::Board, Blob::Registry, Blob::Calibration] {
        let file = blob.source();
        assert!(blob.decode(&file.replacen("0x00", "0x01", 1)).is_err());
        assert!(blob.decode(&file[..file.len() / 2]).is_err());
    }
    assert!(Blob::Board.decode(Blob::Registry.source()).is_err());
}

#[test]
fn the_final_image_must_hold_the_right_radio_and_calibration() -> Result<(), &'static str> {
    let mut app = Blob::Board.decode(Blob::Board.source())?;
    assert!(check_radio_image(Variant::RadioA, &app).is_err());
    app.extend(Blob::Calibration.decode(Blob::Calibration.source())?);
    check_radio_image(Variant::RadioA, &app)?;
    check_radio_image(Variant::Idf61, &app)?;
    assert!(check_radio_image(Variant::RadioB, &app).is_err());
    app[2000] ^= 1;
    assert!(check_radio_image(Variant::RadioA, &app).is_err());
    app[2000] ^= 1;
    app.extend(Blob::Registry.decode(Blob::Registry.source())?);
    assert!(check_radio_image(Variant::RadioB, &app).is_err());
    assert!(check_radio_image(Variant::RadioA, &app).is_err());
    Ok(())
}
