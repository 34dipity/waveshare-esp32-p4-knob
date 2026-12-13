pub type Sector = [u8; 512];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fault {
    Silent,
    Unformatted,
}

pub trait Disk {
    fn sectors(&self) -> u32;
    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault>;
}

use Fault::Unformatted;

fn short(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}
fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

pub struct Volume {
    bits: u32,
    per_cluster: u32,
    clusters: u32,
    table: u32,
    data: u32,
    root: u32,
    entries: u32,
}

impl Volume {
    pub fn mount(disk: &mut impl Disk) -> Result<Self, Fault> {
        let mut sector = [0; 512];
        if disk.sectors() == 0 {
            return Err(Unformatted);
        }
        disk.read(0, &mut sector)?;
        if let Ok(volume) = Self::parse(&sector, 0, disk.sectors()) {
            return Ok(volume);
        }
        if short(&sector, 510) != 0xaa55 {
            return Err(Unformatted);
        }
        for partition in sector[446..510].as_chunks::<16>().0 {
            let start = word(partition, 8);
            let count = word(partition, 12);
            if partition[4] == 0
                || start == 0
                || count == 0
                || start >= disk.sectors()
                || count > disk.sectors() - start
            {
                continue;
            }
            let mut boot = [0; 512];
            disk.read(start, &mut boot)?;
            if let Ok(volume) = Self::parse(&boot, start, count) {
                return Ok(volume);
            }
        }
        Err(Unformatted)
    }

    fn parse(boot: &Sector, start: u32, count: u32) -> Result<Self, Fault> {
        if short(boot, 510) != 0xaa55
            || !matches!(boot[0], 0xeb | 0xe9)
            || short(boot, 11) != 512
            || !matches!(boot[21], 0xf0 | 0xf8..=0xff)
        {
            return Err(Unformatted);
        }
        let per_cluster = u32::from(boot[13]);
        let reserved = short(boot, 14);
        let copies = u32::from(boot[16]);
        let entries = short(boot, 17);
        let total = match short(boot, 19) {
            0 => word(boot, 32),
            n => n,
        };
        let legacy = short(boot, 22);
        let sectors = if legacy == 0 { word(boot, 36) } else { legacy };
        if !per_cluster.is_power_of_two()
            || reserved == 0
            || !(1..=2).contains(&copies)
            || total > count
        {
            return Err(Unformatted);
        }
        let offset = sectors
            .checked_mul(copies)
            .and_then(|tables| tables.checked_add(reserved + entries.div_ceil(16)))
            .ok_or(Unformatted)?;
        let clusters = total.checked_sub(offset).ok_or(Unformatted)? / per_cluster;
        let bits = match clusters {
            1..4085 => 12,
            4085..65525 => 16,
            65525..=0x0fff_ffed => 32,
            _ => return Err(Unformatted),
        };
        if (bits == 32) != (legacy == 0)
            || (bits == 32) != (entries == 0)
            || u64::from(clusters + 2) * u64::from(bits) > u64::from(sectors) * 4096
        {
            return Err(Unformatted);
        }
        let data = start + offset;
        let mut table = start + reserved;
        let root = if bits == 32 {
            let flags = short(boot, 40);
            if flags & 0x80 != 0 {
                let active = flags & 0xf;
                if active >= copies {
                    return Err(Unformatted);
                }
                table += active * sectors;
            }
            let root = word(boot, 44);
            if !(2..clusters + 2).contains(&root) {
                return Err(Unformatted);
            }
            root
        } else {
            data - entries.div_ceil(16)
        };
        Ok(Self {
            bits,
            per_cluster,
            clusters,
            table,
            data,
            root,
            entries,
        })
    }

    pub fn free(&self, disk: &mut impl Disk) -> Result<u64, Fault> {
        let mut cache = Table::default();
        let mut free = 0u64;
        for cluster in 2..self.clusters + 2 {
            if cache.entry(disk, self, cluster)? == 0 {
                free += 1;
            }
        }
        Ok(free * u64::from(self.per_cluster) * 512)
    }
}

struct Table {
    index: Option<u32>,
    bytes: Sector,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            index: None,
            bytes: [0; 512],
        }
    }
}

impl Table {
    fn entry(&mut self, disk: &mut impl Disk, volume: &Volume, cluster: u32) -> Result<u32, Fault> {
        let start = cluster * (volume.bits / 4) / 2;
        let mut value = 0u32;
        for byte in 0..volume.bits.div_ceil(8) {
            let at = start + byte;
            let sector = volume.table + at / 512;
            if self.index != Some(sector) {
                disk.read(sector, &mut self.bytes)?;
                self.index = Some(sector);
            }
            value |= u32::from(self.bytes[(at % 512) as usize]) << (byte * 8);
        }
        Ok(match volume.bits {
            12 => (value >> (4 * (cluster & 1))) & 0xfff,
            32 => value & 0x0fff_ffff,
            _ => value,
        })
    }
}

impl Volume {
    pub fn root_entries<D: Disk>(&self, disk: &mut D) -> Result<u64, Fault> {
        let mut sector = [0; 512];
        let mut count = 0u64;
        let mut scan = |disk: &mut D, index, entries: usize| -> Result<bool, Fault> {
            disk.read(index, &mut sector)?;
            for record in sector.as_chunks::<32>().0.iter().take(entries) {
                match record[0] {
                    0 => return Ok(true),
                    0xe5 => continue,
                    _ if record[11] & 8 == 0 => count += 1,
                    _ => {}
                }
            }
            Ok(false)
        };
        if self.entries != 0 {
            for index in 0..self.entries.div_ceil(16) {
                if scan(
                    disk,
                    self.root + index,
                    (self.entries - index * 16) as usize,
                )? {
                    break;
                }
            }
            return Ok(count);
        }

        let mut cache = Table::default();
        let mut cluster = self.root;
        let mut checkpoint = cluster;
        let mut interval = 1u32;
        let mut steps = 0;
        loop {
            let start = self.data + (cluster - 2) * self.per_cluster;
            for index in 0..self.per_cluster {
                if scan(disk, start + index, 16)? {
                    return Ok(count);
                }
            }
            cluster = cache.entry(disk, self, cluster)?;
            if cluster >= 0x0fff_fff8 {
                return Ok(count);
            }
            if cluster == checkpoint || !(2..self.clusters + 2).contains(&cluster) {
                return Err(Unformatted);
            }
            steps += 1;
            if steps == interval {
                checkpoint = cluster;
                interval *= 2;
                steps = 0;
            }
        }
    }
}
