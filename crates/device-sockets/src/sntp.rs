use std::{
    io,
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    time::Duration,
};

const EPOCH: u64 = 2_208_988_800;
pub struct Query([u8; 48]);

impl Query {
    #[must_use]
    pub fn new(token: u64) -> Option<Self> {
        if token == 0 {
            return None;
        }
        let mut data = [0; 48];
        data[0] = 0x23;
        data[40..].copy_from_slice(&token.to_be_bytes());
        Some(Self(data))
    }
    #[must_use]
    pub fn bytes(&self) -> &[u8; 48] {
        &self.0
    }
    #[must_use]
    pub fn answer(&self, answer: &[u8]) -> Option<Duration> {
        let head = answer.get(..48)?;
        if head[0] >> 6 == 3
            || !matches!(head[0] & 0x3f, 0x1c | 0x24)
            || !(1..=15).contains(&head[1])
            || head[24..32] != self.0[40..]
            || head[32..40] == [0; 8]
            || head[40..48] == [0; 8]
        {
            return None;
        }
        let raw = u64::from(u32::from_be_bytes(head[40..44].try_into().ok()?));
        let fraction = u64::from(u32::from_be_bytes(head[44..48].try_into().ok()?));
        let unfolded = if raw < 1 << 31 { (1 << 32) + raw } else { raw };
        let nanos = (fraction * 1_000_000_000) >> 32;
        Some(Duration::new(unfolded.checked_sub(EPOCH)?, nanos as u32))
    }
}

fn remaining(deadline: Duration, now: Duration) -> io::Result<Duration> {
    deadline
        .checked_sub(now)
        .filter(|time| !time.is_zero())
        .ok_or(io::ErrorKind::TimedOut.into())
}

fn exchange(
    remote: SocketAddr,
    deadline: Duration,
    now: &impl Fn() -> Duration,
) -> io::Result<Duration> {
    let socket = UdpSocket::bind(if remote.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })?;
    socket.connect(remote)?;
    let start = now();
    let token = (start.as_nanos() as u64)
        .wrapping_add(u64::from(socket.local_addr()?.port()))
        .max(1);
    let query = Query::new(token).ok_or(io::ErrorKind::InvalidInput)?;
    socket.set_write_timeout(Some(remaining(deadline, start)?))?;
    if socket.send(query.bytes())? != query.bytes().len() {
        return Err(io::ErrorKind::WriteZero.into());
    }
    let mut data = [0; 512];
    for _ in 0..16 {
        socket.set_read_timeout(Some(remaining(deadline, now())?))?;
        let n = socket.recv(&mut data)?;
        if let Some(time) = query.answer(&data[..n]) {
            remaining(deadline, now())?;
            return Ok(time);
        }
    }
    Err(io::ErrorKind::InvalidData.into())
}

pub fn synchronize(
    servers: &[(&str, u16)],
    budget: Duration,
    now: impl Fn() -> Duration,
) -> io::Result<Duration> {
    let deadline = now().saturating_add(budget);
    for (host, port) in servers.iter().copied() {
        remaining(deadline, now())?;
        if port == 0 {
            continue;
        }
        let Ok(addresses) = (host, port).to_socket_addrs() else {
            continue;
        };
        for remote in addresses.take(2) {
            let until = deadline.min(now().saturating_add(Duration::from_secs(3)));
            if let Ok(time) = exchange(remote, until, &now) {
                return Ok(time);
            }
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}
