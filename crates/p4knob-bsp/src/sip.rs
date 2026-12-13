use crate::sdio::Fault;

const HEADER: usize = 12;
const WRITE: usize = HEADER + 8;

fn word(bytes: &[u8]) -> Result<u32, Fault> {
    Ok(u32::from_le_bytes(*bytes.first_chunk().ok_or(Fault::Size)?))
}

fn segments(
    firmware: &[u8],
    mut visit: impl FnMut(u32, &[u8]) -> Result<(), Fault>,
) -> Result<u32, Fault> {
    let (header, mut rest) = firmware.split_first_chunk::<24>().ok_or(Fault::Size)?;
    if header[0] != 0xe9 || header[1] == 0 {
        return Err(Fault::Size);
    }
    for _ in 0..header[1] {
        let (block, data) = rest.split_first_chunk::<8>().ok_or(Fault::Size)?;
        let address = word(block)?;
        let len = word(&block[4..])?;
        address
            .checked_add(len.checked_next_multiple_of(4).ok_or(Fault::Size)?)
            .ok_or(Fault::Size)?;
        let (bytes, next) = data.split_at_checked(len as usize).ok_or(Fault::Size)?;
        visit(address, bytes)?;
        rest = next;
    }
    word(&header[4..])
}

fn header(packet: &mut [u8], kind: u8, flags: u8, detail: [u8; 4], seq: u32) {
    let length = packet.len() as u16;
    packet[0] = kind;
    packet[1] = flags;
    packet[2..4].copy_from_slice(&length.to_le_bytes());
    packet[4..8].copy_from_slice(&detail);
    packet[8..HEADER].copy_from_slice(&seq.to_le_bytes());
}

pub fn download(
    firmware: &[u8],
    mut send: impl FnMut(&mut [u8]) -> Result<(), Fault>,
) -> Result<u32, Fault> {
    segments(firmware, |_, _| Ok(()))?;
    let mut sequence = 0u32;
    segments(firmware, |mut address, bytes| {
        for chunk in bytes.chunks(256 - WRITE) {
            let len = chunk.len().next_multiple_of(4);
            let mut storage = [0; 256];
            let packet = &mut storage[..WRITE + len];
            header(packet, 0, 0, 1u32.to_le_bytes(), sequence);
            packet[HEADER..16].copy_from_slice(&address.to_le_bytes());
            packet[16..WRITE].copy_from_slice(&(len as u32).to_le_bytes());
            packet[WRITE..WRITE + chunk.len()].copy_from_slice(chunk);
            send(packet)?;
            address += len as u32;
            sequence = sequence.wrapping_add(1);
        }
        Ok(())
    })
}

#[derive(Debug, Eq, PartialEq)]
pub enum Event<'a> {
    Initialize,
    Ready([u8; 6]),
    Wifi(&'a mut [u8]),
    Coexist([u16; 3]),
    Other,
}

const SYNC: u8 = 4;

pub fn boot(entry: u32) -> [u8; 20] {
    let mut bytes = [0; 20];
    header(&mut bytes, 0, SYNC, 5u32.to_le_bytes(), 0);
    bytes[12..16].copy_from_slice(&entry.to_le_bytes());
    bytes[16] = 1;
    bytes
}

pub fn initialize(calibration: &[u8; 144]) -> [u8; 156] {
    let mut bytes = [0; 156];
    header(&mut bytes, 0, SYNC, 7u32.to_le_bytes(), 0);
    bytes[12] = 3;
    bytes[13..141].copy_from_slice(&calibration[8..136]);
    bytes
}

#[derive(Default)]
enum Phase {
    #[default]
    Boot,
    Calibrate,
    Ready(usize),
}

#[derive(Default)]
pub struct Session {
    phase: Phase,
    received: u32,
    sent: u32,
}

impl Session {
    pub fn receive<'a>(&mut self, bytes: &'a mut [u8]) -> Result<(Event<'a>, &'a mut [u8]), Fault> {
        let prefix = bytes.first_chunk::<HEADER>().ok_or(Fault::Size)?;
        let length = u16::from_le_bytes([prefix[2], prefix[3]]) as usize;
        if length < HEADER || !length.is_multiple_of(4) || word(&prefix[8..])? != self.received {
            return Err(Fault::Size);
        }
        let (frame, rest) = bytes.split_at_mut_checked(length).ok_or(Fault::Size)?;
        let event = match (frame[0] & 0x0f, frame[1], &self.phase) {
            (0, 0, Phase::Boot) => {
                self.phase = Phase::Calibrate;
                Event::Initialize
            }
            (0, 1, Phase::Calibrate) => {
                let payload = frame[HEADER..].first_chunk::<16>().ok_or(Fault::Size)?;
                let block = u16::from_le_bytes([payload[0], payload[1]]) as usize;
                if !block.is_power_of_two() || !(4..=2048).contains(&block) {
                    return Err(Fault::Size);
                }
                self.phase = Phase::Ready(block);
                self.sent = 1;
                Event::Ready(payload[2..8].try_into().map_err(|_| Fault::Size)?)
            }
            (0, 0 | 1, _) => return Err(Fault::Size),
            (0, 24, _) => {
                let status = frame[HEADER..].first_chunk::<6>().ok_or(Fault::Size)?;
                Event::Coexist(core::array::from_fn(|i| {
                    u16::from_le_bytes([status[2 * i], status[2 * i + 1]])
                }))
            }
            (0, _, _) => Event::Other,
            (1 | 2, _, Phase::Ready(_)) => Event::Wifi(frame),
            _ => return Err(Fault::Size),
        };
        self.received = self.received.wrapping_add(1);
        Ok((event, rest))
    }
}

#[derive(Clone, Copy)]
pub enum Wifi<'a> {
    Command {
        code: u32,
        data: &'a [u8],
    },
    Data {
        ampdu: bool,
        tid: u8,
        ac: u8,
        crypto: u8,
        key: u8,
        data: &'a [u8],
    },
}

impl Session {
    pub fn encode(&self, wifi: Wifi<'_>, buffer: &mut [u8]) -> Result<usize, Fault> {
        let Phase::Ready(block) = self.phase else {
            return Err(Fault::Size);
        };
        let (kind, detail, data) = match wifi {
            Wifi::Command { code, data } => (0, code.to_le_bytes(), data),
            Wifi::Data {
                ampdu,
                tid,
                ac,
                crypto,
                key,
                data,
            } => (if ampdu { 2 } else { 1 }, [tid, ac, crypto << 1, key], data),
        };
        let len = HEADER + data.len();
        let total = len.next_multiple_of(block);
        if total > 2048 || total > buffer.len() {
            return Err(Fault::Size);
        }
        header(&mut buffer[..len], kind, SYNC, detail, self.sent);
        buffer[HEADER..len].copy_from_slice(data);
        buffer[len..total].fill(0);
        Ok(total)
    }

    pub fn sent(&mut self) {
        self.sent = self.sent.wrapping_add(1);
    }
}

#[derive(Clone, Default)]
pub struct Hci {
    waiting: bool,
    sequence: u32,
}

impl Hci {
    pub(crate) fn available(&self) -> bool {
        !self.waiting
    }
    pub fn receive(bytes: &mut [u8]) -> Result<&mut [u8], Fault> {
        if !(9..=1034).contains(&bytes.len()) || word(bytes)? as usize != bytes.len() {
            return Err(Fault::Size);
        }
        Ok(&mut bytes[8..])
    }

    pub fn encode(&mut self, hci: &[u8], buffer: &mut [u8]) -> Result<Option<usize>, Fault> {
        if !self.available() {
            return Ok(None);
        }
        let len = hci.len() + 8;
        if !(9..=1034).contains(&len) || len.next_multiple_of(4) > buffer.len() {
            return Err(Fault::Size);
        }
        buffer[..4].copy_from_slice(&(len as u32).to_le_bytes());
        buffer[4..8].copy_from_slice(&self.sequence.to_le_bytes());
        buffer[8..len].copy_from_slice(hci);
        self.waiting = true;
        self.sequence = self.sequence.wrapping_add(1);
        Ok(Some(len))
    }

    pub fn grant(&mut self) {
        self.waiting = false;
    }
}

#[derive(Default)]
pub struct Station([u8; 6]);

#[derive(Debug, Eq, PartialEq)]
pub enum Queue {
    Head,
    Tail,
    Disconnect,
}

impl Station {
    pub fn before_auth(&self, frame: &[u8], missing: bool) -> Option<[u8; 13]> {
        if !missing
            || frame.len() < 24
            || frame[0] != 0xb0
            || frame[4..10] != frame[16..22]
            || frame[16..22] == self.0
        {
            return None;
        }
        let mut info = [0; 13];
        info[..6].copy_from_slice(&frame[16..22]);
        info[6] = 1;
        Some(info)
    }
    pub fn command(&mut self, code: u32, data: &[u8]) -> Queue {
        match code {
            11 => {
                if let Some(address) = data.first_chunk() {
                    self.0 = *address;
                }
                Queue::Tail
            }
            23 if data.get(2) == Some(&0) => Queue::Disconnect,
            29 => Queue::Head,
            _ => Queue::Tail,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Traffic {
    Command(u32),
    Data { kind: u8, callbacks: u32 },
}

impl Traffic {
    pub fn expires(self) -> bool {
        matches!(
            self,
            Self::Command(10)
                | Self::Data { kind: 1, .. }
                | Self::Data {
                    kind: 2 | 3,
                    callbacks: 2
                }
        )
    }
}

pub struct Outbox<T, const N: usize> {
    queue: heapless::Deque<Flight<T>, N>,
    sending: bool,
    disconnected: bool,
}
pub struct Flight<T> {
    packet: T,
    traffic: Traffic,
}
impl<T> Flight<T> {
    pub fn packet(&self) -> &T {
        &self.packet
    }
}

impl<T, const N: usize> Default for Outbox<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Outbox<T, N> {
    pub const fn new() -> Self {
        Self {
            queue: heapless::Deque::new(),
            sending: false,
            disconnected: false,
        }
    }
    pub fn free(&self) -> usize {
        N - self.queue.len() - usize::from(self.sending)
    }
    pub fn push(
        &mut self,
        packet: T,
        traffic: Traffic,
        place: Queue,
        mut retire: impl FnMut(T),
    ) -> Result<(), T> {
        if place == Queue::Disconnect {
            self.disconnected = true;
            for _ in 0..self.queue.len() {
                if let Some(entry) = self.queue.pop_front() {
                    if entry.traffic.expires() {
                        retire(entry.packet);
                    } else if let Err(back) = self.queue.push_back(entry) {
                        retire(back.packet);
                    }
                }
            }
        }
        if self.free() == 0 {
            return Err(packet);
        }
        let entry = Flight { packet, traffic };
        if place == Queue::Head {
            self.queue.push_front(entry)
        } else {
            self.queue.push_back(entry)
        }
        .map_err(|back| back.packet)
    }
    pub fn take(&mut self) -> Option<Flight<T>> {
        if self.sending {
            return None;
        }
        let held = self.queue.pop_front()?;
        self.sending = true;
        self.disconnected = false;
        Some(held)
    }
    pub fn resolve(&mut self, held: Flight<T>, sent: bool) -> Option<T> {
        self.sending = false;
        if sent || self.disconnected && held.traffic.expires() {
            return Some(held.packet);
        }
        self.queue.push_front(held).err().map(|v| v.packet)
    }
}
