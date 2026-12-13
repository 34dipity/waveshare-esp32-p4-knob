use p4knob_bsp::fat::{Disk, Fault, Sector, Volume};
use std::collections::BTreeMap;

#[derive(Default)]
struct Card {
    sectors: u32,
    media: BTreeMap<u32, Sector>,
    reads: Vec<u32>,
    fail: Option<u32>,
}
impl Disk for Card {
    fn sectors(&self) -> u32 {
        self.sectors
    }
    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault> {
        assert!(index < self.sectors);
        self.reads.push(index);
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
    for (record, (first, attributes)) in root.chunks_exact_mut(32).zip([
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
        for record in disk.sector(sector).chunks_exact_mut(32) {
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
