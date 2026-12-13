use p4knob_bsp::fat::{Disk, Fault, Sector, Volume};
use std::collections::BTreeMap;

#[derive(Default)]
struct Card {
    sectors: u32,
    media: BTreeMap<u32, Sector>,
    reads: Vec<u32>,
    fail: Option<u32>,
    read_limit: Option<usize>,
}
impl Disk for Card {
    fn sectors(&self) -> u32 {
        self.sectors
    }
    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault> {
        assert!(index < self.sectors);
        self.reads.push(index);
        if let Some(limit) = self.read_limit {
            assert!(self.reads.len() <= limit);
        }
        if self.fail == Some(index) {
            return Err(Fault::Silent);
        }
        *buffer = self.media.get(&index).copied().unwrap_or([0; 512]);
        Ok(())
    }
}
impl Card {
    fn sector(&mut self, index: u32) -> &mut Sector {
        self.media.entry(index).or_insert([0; 512])
    }
    fn volume(bits: u8, offset: u32, clusters: u32) -> Self {
        let table = ((clusters + 2) * u32::from(bits)).div_ceil(4096);
        let root = u32::from(bits != 32);
        let total = 1 + table + root + clusters * 2;
        let mut card = Self {
            sectors: offset + total + 7,
            ..Default::default()
        };
        if offset > 0 {
            let sector = card.sector(0);
            sector[450] = if bits == 32 { 0x0c } else { 0x06 };
            sector[454..458].copy_from_slice(&offset.to_le_bytes());
            sector[458..462].copy_from_slice(&total.to_le_bytes());
            sector[510..].copy_from_slice(&[85, 170]);
        }
        let sector = card.sector(offset);
        sector[..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
        sector[11..13].copy_from_slice(&512u16.to_le_bytes());
        sector[13] = 2;
        sector[14] = 1;
        sector[16] = 1;
        sector[17] = (16 * root) as u8;
        sector[21] = 248;
        if bits == 32 {
            sector[36..40].copy_from_slice(&table.to_le_bytes());
            sector[44] = 2;
        } else {
            sector[22..24].copy_from_slice(&(table as u16).to_le_bytes());
        }
        if total > 65535 {
            sector[32..36].copy_from_slice(&total.to_le_bytes());
        } else {
            sector[19..21].copy_from_slice(&(total as u16).to_le_bytes());
        }
        sector[510..].copy_from_slice(&[85, 170]);
        card.sector(offset + 1)[..(bits as usize / 4)].fill(255);
        card
    }
}

#[test]
fn read_free_clusters_on_either_side_of_each_table_boundary() -> Result<(), Fault> {
    for (bits, clusters) in [(12, 4084), (16, 4085), (16, 65524), (32, 65525)] {
        for offset in [0, 9] {
            let mut disk = Card::volume(bits, offset, clusters);
            match bits {
                12 => {
                    let sector = disk.sector(offset + 1);
                    sector[3] = 1;
                    sector[511] = 0x10;
                    disk.sector(offset + 2)[0] = 1;
                }
                16 => {
                    disk.sector(offset + 1)[4..8].fill(255);
                }
                _ => {
                    let sector = disk.sector(offset + 1);
                    sector[8..16].fill(255);
                    sector[19] = 0xf0;
                }
            }
            let volume = Volume::mount(&mut disk)?;
            disk.reads.clear();
            assert_eq!(volume.free(&mut disk)?, u64::from(clusters - 2) * 1024);
            assert_eq!(
                disk.reads.len() as u32,
                ((clusters + 2) * u32::from(bits)).div_ceil(4096)
            );
        }
    }
    Ok(())
}

#[test]
fn impossible_geometry_and_incomplete_reads_remain_distinct() {
    for (field, value) in [
        (510, 0),
        (11, 1),
        (13, 0),
        (13, 3),
        (14, 0),
        (16, 0),
        (17, 0),
        (22, 1),
        (21, 0),
    ] {
        let mut disk = Card::volume(16, 0, 4096);
        disk.sector(0)[field] = value;
        assert_eq!(
            Volume::mount(&mut disk).err(),
            Some(Fault::Unformatted),
            "field {field}"
        );
    }
    let mut disk = Card::volume(32, 1, 65525);
    disk.fail = Some(1);
    assert_eq!(Volume::mount(&mut disk).err(), Some(Fault::Silent));
    disk.fail = None;
    disk.sector(0)[458..462].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(Volume::mount(&mut disk).err(), Some(Fault::Unformatted));
}

fn directory() -> Sector {
    let mut root = [0; 512];
    for (record, (first, attributes)) in root.as_chunks_mut::<32>().0.iter_mut().zip([
        (65, 0x20),
        (0xe5, 0x20),
        (66, 8),
        (67, 0x0f),
        (68, 0x10),
        (0, 0),
        (69, 0x20),
    ]) {
        record[0] = first;
        record[11] = attributes;
    }
    root
}

#[test]
fn root_count_skips_deleted_names_labels_and_long_name_fragments() -> Result<(), Fault> {
    for (bits, clusters) in [(12, 300), (16, 5000)] {
        let mut disk = Card::volume(bits, 3, clusters);
        let root = 4 + ((clusters + 2) * u32::from(bits)).div_ceil(4096);
        *disk.sector(root) = directory();
        assert_eq!(Volume::mount(&mut disk)?.root_entries(&mut disk)?, 2);
    }
    Ok(())
}

#[test]
fn follow_fragmented_roots_and_stop_on_corrupt_chains() -> Result<(), Fault> {
    let mut disk = Card::volume(32, 0, 65536);
    let root = 1 + ((65536 + 2) * 32u32).div_ceil(4096);
    for sector in [root, root + 1] {
        for record in disk.sector(sector).as_chunks_mut::<32>().0 {
            record[0] = 65;
        }
    }
    *disk.sector(root + 6) = directory();
    disk.sector(1)[8..12].copy_from_slice(&5u32.to_le_bytes());
    let volume = Volume::mount(&mut disk)?;
    assert_eq!(volume.root_entries(&mut disk)?, 34);
    disk.sector(1)[8..12].copy_from_slice(&0x0fff_fff8u32.to_le_bytes());
    assert_eq!(volume.root_entries(&mut disk)?, 32);
    for bad in [0, 1, 2, 65538, 0x0fff_fff7u32] {
        disk.reads.clear();
        disk.sector(1)[8..12].copy_from_slice(&bad.to_le_bytes());
        assert_eq!(volume.root_entries(&mut disk), Err(Fault::Unformatted));
        assert!(disk.reads.len() <= 6);
    }
    Ok(())
}

use device_core::diagnostics::CardAnswer::{Ready, Silent, Unformatted};
use p4knob_bsp::card::{Media, Reader};
use std::cell::Cell;

#[derive(Default)]
struct Socket {
    active: Cell<bool>,
    mounts: Cell<u32>,
    healthy: Cell<bool>,
    used: Cell<bool>,
    missing: Cell<bool>,
    damaged: Cell<bool>,
    supply: Cell<bool>,
}

struct Inserted<'a>(&'a Socket);

impl Drop for Inserted<'_> {
    fn drop(&mut self) {
        assert!(self.0.active.replace(false));
    }
}

impl Socket {
    fn open(&self) -> Result<Inserted<'_>, Fault> {
        assert!(!self.active.get());
        if self.supply.get() {
            return Err(Fault::Silent);
        }
        self.mounts.set(self.mounts.get() + 1);
        self.healthy.set(true);
        self.active.set(true);
        Ok(Inserted(self))
    }
}
impl Media for Inserted<'_> {
    fn ready(&mut self) -> bool {
        self.0.healthy.get()
    }
}
impl Disk for Inserted<'_> {
    fn sectors(&self) -> u32 {
        8192
    }
    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault> {
        match index {
            0 if self.0.missing.get() => buffer.fill(0),
            0 => *buffer = *Card::volume(12, 0, 32).sector(0),
            1 if self.0.damaged.get() => return Err(Fault::Silent),
            1 => {
                buffer.fill(0);
                buffer[3] = u8::from(self.0.used.get());
            }
            _ => *buffer = directory(),
        }
        Ok(())
    }
}

const ANSWER: device_core::diagnostics::CardAnswer = Ready {
    size: 4194304,
    free: 32768,
};

#[test]
fn a_formatted_card_reports_physical_capacity_and_free_space() {
    let slot = Socket::default();
    let mut reader = Reader::new();
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    assert!(slot.active.get());
    assert_eq!(reader.root_entries(), Ok(2));
}

#[test]
fn an_unformatted_card_is_inspected_again() {
    let slot = Socket::default();
    slot.missing.set(true);
    let mut reader = Reader::new();
    assert_eq!(reader.check(|| slot.open()), Unformatted);
    assert!(!slot.active.get());
    slot.missing.set(false);
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    assert_eq!(slot.mounts.get(), 2);
}

#[test]
fn a_silent_slot_has_no_volume() {
    let mut reader = Reader::<Inserted<'_>>::new();
    assert_eq!(reader.check(|| Err(Fault::Silent)), Silent);
    assert_eq!(reader.root_entries(), Err(Fault::Silent));
}

#[test]
fn a_responding_card_stays_mounted_but_refreshes_its_free_space() {
    let slot = Socket::default();
    let mut reader = Reader::new();
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    slot.used.set(true);
    assert_eq!(
        reader.check(|| slot.open()),
        Ready {
            size: 4194304,
            free: 31744
        }
    );
    assert_eq!(slot.mounts.get(), 1);
}

#[test]
fn an_absent_card_leaves_before_a_fresh_mount() {
    let slot = Socket::default();
    let mut reader = Reader::new();
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    slot.healthy.set(false);
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    assert_eq!(slot.mounts.get(), 2);
}

#[test]
fn a_refused_supply_prevents_mounting_and_can_be_claimed_again() {
    let slot = Socket::default();
    let mut reader = Reader::new();
    slot.supply.set(true);
    assert_eq!(reader.check(|| slot.open()), Silent);
    assert_eq!(slot.mounts.get(), 0);
    slot.supply.set(false);
    assert_eq!(reader.check(|| slot.open()), ANSWER);
}

#[test]
fn an_unreadable_volume_leaves_the_slot() {
    let slot = Socket::default();
    let mut reader = Reader::new();
    slot.damaged.set(true);
    assert_eq!(reader.check(|| slot.open()), Silent);
    assert!(!slot.active.get());
    assert_eq!(reader.root_entries(), Err(Fault::Silent));
    slot.damaged.set(false);
    assert_eq!(reader.check(|| slot.open()), ANSWER);
    assert_eq!(slot.mounts.get(), 2);
}

#[test]
fn read_partition_boot_sectors_within_the_card() -> Result<(), Fault> {
    let start = 0x1_0080;
    let mut exact = Card::volume(16, start, 4094);
    exact.sectors -= 7;
    let count = exact.sectors - start;
    Volume::mount(&mut exact)?;
    assert_eq!(exact.reads, [0, start]);

    for (kind, offset, length) in [
        (0, start, count),
        (6, 0, count),
        (6, start, 0),
        (6, exact.sectors, 1),
        (6, exact.sectors + 1, 1),
        (6, start, count + 1),
    ] {
        let mut disk = Card::volume(16, start, 4094);
        disk.sectors = exact.sectors;
        let sector = disk.sector(0);
        sector[450] = kind;
        sector[454..458].copy_from_slice(&offset.to_le_bytes());
        sector[458..462].copy_from_slice(&length.to_le_bytes());
        assert_eq!(Volume::mount(&mut disk).err(), Some(Fault::Unformatted));
        assert_eq!(disk.reads, [0], "{kind} {offset} {length}");
    }
    Ok(())
}

#[test]
fn the_table_must_cover_the_two_reserved_entries_and_every_data_cluster() -> Result<(), Fault> {
    let mut exact = Card::volume(16, 0, 4094);
    assert_eq!(Volume::mount(&mut exact)?.free(&mut exact)?, 4094 * 1024);
    for clusters in [4095, 4096] {
        let mut short = Card::volume(16, 0, clusters);
        short.sector(0)[22] = 16;
        assert_eq!(Volume::mount(&mut short).err(), Some(Fault::Unformatted));
    }
    Ok(())
}

#[test]
fn mirrored_and_independent_tables_select_the_right_copy() -> Result<(), Fault> {
    for (flags, sector) in [(0, 1), (1, 1), (0x80, 1), (0x81, 513)] {
        let mut disk = Card::volume(32, 0, 65534);
        disk.sectors += 512;
        let boot = disk.sector(0);
        boot[16] = 2;
        boot[32..36].copy_from_slice(&132093u32.to_le_bytes());
        boot[40] = flags;
        disk.sector(sector)[8..12].fill(255);
        let volume = Volume::mount(&mut disk)?;
        assert_eq!(volume.free(&mut disk)?, 65533 * 1024);
        assert_eq!(disk.reads[1], sector);
        assert_eq!(disk.reads.last(), Some(&(sector + 511)));
        disk.sector(0)[40] = 0x82;
        assert_eq!(Volume::mount(&mut disk).err(), Some(Fault::Unformatted));
    }
    Ok(())
}

#[test]
fn the_last_cluster_can_start_or_continue_the_root_directory() -> Result<(), Fault> {
    let mut disk = Card::volume(32, 0, 65534);
    for sector in [513, 514] {
        for record in disk.sector(sector).as_chunks_mut::<32>().0 {
            record[0] = 65;
        }
    }
    *disk.sector(513 + 65533 * 2) = directory();
    disk.sector(1)[8..12].copy_from_slice(&65535u32.to_le_bytes());
    assert_eq!(Volume::mount(&mut disk)?.root_entries(&mut disk)?, 34);
    disk.sector(0)[44..48].copy_from_slice(&65535u32.to_le_bytes());
    assert_eq!(Volume::mount(&mut disk)?.root_entries(&mut disk)?, 2);
    for invalid in [1u32, 65536] {
        disk.sector(0)[44..48].copy_from_slice(&invalid.to_le_bytes());
        assert_eq!(Volume::mount(&mut disk).err(), Some(Fault::Unformatted));
    }
    Ok(())
}

#[test]
fn adjacent_twelve_bit_entries_have_distinct_halves_of_a_byte() -> Result<(), Fault> {
    for (middle, next, used) in [(1, 0, 1), (0x10, 0, 1), (0, 0x10, 1), (0x11, 0, 2)] {
        let mut disk = Card::volume(12, 0, 16);
        disk.sector(1)[4..6].copy_from_slice(&[middle, next]);
        assert_eq!(
            Volume::mount(&mut disk)?.free(&mut disk)?,
            (16u64 - used) * 1024
        );
    }
    Ok(())
}

#[test]
fn a_fixed_root_stops_at_the_entry_limit_in_the_last_sector() -> Result<(), Fault> {
    let mut disk = Card::volume(16, 0, 4094);
    let boot = disk.sector(0);
    boot[17] = 17;
    boot[19..21].copy_from_slice(&8207u16.to_le_bytes());
    for index in [17, 18] {
        for record in disk.sector(index).as_chunks_mut::<32>().0 {
            record[0] = 65;
        }
    }
    assert_eq!(Volume::mount(&mut disk)?.root_entries(&mut disk)?, 17);
    assert_eq!(disk.reads, [0, 17, 18]);
    Ok(())
}

#[test]
fn a_directory_cycle_after_three_clusters_stops_within_seven_cluster_reads() -> Result<(), Fault> {
    let mut disk = Card::volume(32, 0, 65534);
    for sector in 513..527 {
        for record in disk.sector(sector).as_chunks_mut::<32>().0 {
            record[0] = 65;
        }
    }
    for (index, next) in [3u32, 4, 5, 6, 7, 8, 5].into_iter().enumerate() {
        let start = (index + 2) * 4;
        disk.sector(1)[start..start + 4].copy_from_slice(&next.to_le_bytes());
    }
    let volume = Volume::mount(&mut disk)?;
    disk.read_limit = Some(1 + 1 + 7 * 2);
    assert_eq!(volume.root_entries(&mut disk), Err(Fault::Unformatted));
    Ok(())
}
