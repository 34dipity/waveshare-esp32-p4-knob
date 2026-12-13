use device_core::diagnostics::CardAnswer;
use device_preview::board::{Rig, SIMULATED_CARD_BYTES, fakes};
use device_runtime::ports::CardIo;
use std::{env, fs, io, path::PathBuf, process};

/// A fresh directory for one case, named after the process so that parallel runs keep apart.
fn directory(name: &str) -> io::Result<PathBuf> {
    let path = env::temp_dir().join(format!("knob-{}-{name}", process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path)?;
    Ok(path)
}

#[test]
fn a_directory_stands_for_a_ready_card_whose_free_space_drops_by_the_bytes_of_its_files()
-> io::Result<()> {
    let card = directory("card")?;
    fs::write(card.join("SLOT1.KNB"), vec![0; 1_500])?;
    fs::create_dir_all(card.join("LOGS"))?;
    fs::write(card.join("LOGS").join("1.TXT"), vec![0; 500])?;
    let rig = Rig::new();
    rig.card.insert(card.clone());
    let (mut board, _wires) = fakes(&rig);
    assert_eq!(
        check(&mut board.card)?,
        CardAnswer::Ready {
            size: SIMULATED_CARD_BYTES,
            free: SIMULATED_CARD_BYTES - 2_000,
        }
    );
    fs::write(card.join("SLOT2.KNB"), vec![0; 1_000])?;
    assert_eq!(
        check(&mut board.card)?,
        CardAnswer::Ready {
            size: SIMULATED_CARD_BYTES,
            free: SIMULATED_CARD_BYTES - 3_000,
        },
        "each check measures the directory again"
    );
    assert_eq!(rig.card.checks(), 2);
    fs::remove_dir_all(&card)
}

#[test]
fn a_slot_without_a_directory_or_with_a_missing_one_answers_that_no_card_answered() -> io::Result<()>
{
    let rig = Rig::new();
    let (mut board, _wires) = fakes(&rig);
    assert_eq!(check(&mut board.card)?, CardAnswer::Silent);
    let gone = directory("gone")?;
    fs::remove_dir_all(&gone)?;
    rig.card.insert(gone);
    assert_eq!(check(&mut board.card)?, CardAnswer::Silent);
    rig.card.set(CardAnswer::Unformatted);
    assert_eq!(
        check(&mut board.card)?,
        CardAnswer::Silent,
        "a named directory wins over a set answer"
    );
    Ok(())
}

fn check(card: &mut impl CardIo) -> io::Result<CardAnswer> {
    card.request();
    card.answer()
        .ok_or_else(|| io::Error::other("missing card answer"))
}
