use p4knob_bsp::{
    coprocessor::{Driver, Receiver, Transport, reset},
    pins::Level,
    sdio::{
        Bus, Fault,
        Function::{self, Bluetooth, Wifi},
    },
    sip,
};
use std::{cell::Cell, collections::VecDeque};

#[derive(Default)]
struct Script {
    wifi: VecDeque<Vec<u8>>,
    bluetooth: VecDeque<Vec<u8>>,
    sent: Vec<(Function, Vec<u8>)>,
    credits: u32,
    received: u32,
    now: Cell<u64>,
    closes: u32,
    error: Option<usize>,
    confirmed: bool,
}

struct Device<'a>(&'a mut Script);
impl Drop for Device<'_> {
    fn drop(&mut self) {
        self.0.closes += 1;
    }
}
impl Driver for Device<'_> {
    fn millis(&self) -> u64 {
        self.0.now.replace(self.0.now.get() + 1)
    }
    fn delay(&mut self, ms: u32) {
        self.0.now.set(self.0.now.get() + u64::from(ms));
    }
    fn pending(&mut self, ticks: u32) -> Result<bool, Fault> {
        self.delay(ticks.max(1));
        Ok(!self.0.wifi.is_empty() || !self.0.bluetooth.is_empty() || self.0.confirmed)
    }
}

impl Bus for Device<'_> {
    fn idle(&mut self) -> Result<(), Fault> {
        Ok(())
    }
    fn control(&mut self, _address: u32, write: Option<u8>) -> Result<u8, Fault> {
        Ok(write.unwrap_or(0))
    }
    fn transfer(
        &mut self,
        function: Function,
        address: u32,
        write: bool,
        _blocks: bool,
        bytes: &mut [u8],
    ) -> Result<(), Fault> {
        let script = &mut self.0;
        if write {
            if address >= 0x1000 || function == Bluetooth {
                if script.error == Some(script.sent.len()) {
                    script.error = None;
                    return Err(Fault::Bus(42));
                }
                script.sent.push((function, bytes.to_vec()));
            }
            return Ok(());
        }
        if address >= 0x1000 || function == Bluetooth {
            let data = match function {
                Wifi => script.wifi.pop_front(),
                Bluetooth => script.bluetooth.pop_front(),
            }
            .ok_or(Fault::Size)?;
            if function == Wifi {
                script.received += data.len() as u32;
            }
            bytes[..data.len()].copy_from_slice(&data);
            return Ok(());
        }
        let reg = match address {
            0x44 => script.credits << 16,
            0x50 => u32::from(!script.wifi.is_empty()) << 23,
            0x54 => (u32::from(!script.bluetooth.is_empty()) << 25) | u32::from(script.confirmed),
            0x60 => script.received + script.wifi.front().map_or(0, |v| v.len() as u32),
            0x4c => script
                .bluetooth
                .front()
                .map_or(0, |v| (v.len() as u32).swap_bytes()),
            0x70 => u32::from(std::mem::take(&mut script.confirmed)),
            _ => 0,
        };
        bytes.copy_from_slice(&reg.to_le_bytes());
        Ok(())
    }
}

#[derive(Default)]
struct Host {
    wifi: Vec<Vec<u8>>,
    bluetooth: Vec<Vec<u8>>,
    coexist: Vec<[u16; 3]>,
}
impl Receiver for Host {
    fn wifi(&mut self, bytes: &mut [u8]) {
        self.wifi.push(bytes.to_vec());
    }
    fn bluetooth(&mut self, bytes: &mut [u8]) {
        self.bluetooth.push(bytes.to_vec());
    }
    fn coexist(&mut self, state: [u16; 3]) {
        self.coexist.push(state);
    }
}

const IMAGE: [u8; 36] = [
    233, 1, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 4, 0,
    0, 0, 1, 2, 3, 4,
];
const CALIBRATION: [u8; 144] = [5; 144];

fn boot() -> Script {
    Script {
        wifi: VecDeque::from([
            [0, 0, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0].to_vec(),
            [
                0, 1, 28, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 2, 1, 2, 3, 4, 5, 6, 0, 1, 0, 0, 0, 0, 0, 0,
            ]
            .to_vec(),
        ]),
        credits: 3,
        ..Default::default()
    }
}

#[test]
fn the_worker_loads_the_image_and_serves_both_functions() -> Result<(), Fault> {
    let mut script = boot();
    let data = [1, 0, 16, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 2, 3, 4].to_vec();
    script.wifi.push_back(
        [
            data.clone(),
            [0, 24, 20, 0, 0, 0, 0, 0, 3, 0, 0, 0, 1, 0, 2, 0, 3, 0, 0, 0].to_vec(),
        ]
        .concat(),
    );
    script
        .bluetooth
        .push_back([11, 0, 0, 0, 1, 0, 0, 0, 4, 5, 6].to_vec());
    script
        .bluetooth
        .push_back([9, 0, 0, 0, 2, 0, 0, 0, 9].to_vec());
    let mut host = Host::default();
    let mut buffer = [0; 2048];
    let mut worker = Transport::start(
        Device(&mut script),
        &IMAGE,
        &CALIBRATION,
        &mut buffer,
        &mut host,
    )?;
    assert_eq!(worker.address(), [1, 2, 3, 4, 5, 6]);
    worker.poll(&mut buffer, &mut host, 1)?;
    assert_eq!(host.wifi, [data]);
    assert_eq!(host.coexist, [[1, 2, 3]]);
    assert_eq!(host.bluetooth, [[4, 5, 6].to_vec(), [9].to_vec()]);
    let command = sip::Wifi::Command {
        code: 10,
        data: &[5; 8],
    };
    assert!(worker.wifi(command, &mut buffer)?);
    assert!(!worker.wifi(command, &mut buffer)?);
    assert!(worker.bluetooth(&[5, 4, 3], &mut buffer)?);
    assert!(!worker.bluetooth(&[4], &mut buffer)?);
    drop(worker);
    assert_eq!(script.closes, 1);
    assert_eq!(script.sent.len(), 5);
    assert_eq!(script.sent[0].1[4], 1);
    assert_eq!(script.sent[1].1, sip::boot(4096));
    assert_eq!(script.sent[2].1, sip::initialize(&CALIBRATION));
    assert_eq!(
        &script.sent[3].1[..12],
        &[0, 4, 20, 0, 10, 0, 0, 0, 1, 0, 0, 0]
    );
    assert_eq!(
        script.sent[4],
        (Bluetooth, [11, 0, 0, 0, 0, 0, 0, 0, 5, 4, 3, 0].to_vec())
    );
    Ok(())
}

#[test]
fn every_failed_boot_releases_the_bus_before_a_second_attempt() -> Result<(), Fault> {
    let mut host = Host::default();
    let mut buffer = [0; 2048];
    for index in 0..=3 {
        let mut script = boot();
        let expected = if index == 3 {
            script.wifi.pop_back();
            Fault::Timeout
        } else {
            script.error = Some(index);
            Fault::Bus(42)
        };
        assert_eq!(
            Transport::start(
                Device(&mut script),
                &IMAGE,
                &CALIBRATION,
                &mut buffer,
                &mut host
            )
            .err(),
            Some(expected)
        );
        assert_eq!(script.closes, 1);
        assert_eq!(script.sent.len(), index);
        if index == 3 {
            assert!((10_000..10_020).contains(&script.now.get()));
        }
        script = Script {
            closes: script.closes,
            ..boot()
        };
        let worker = Transport::start(
            Device(&mut script),
            &IMAGE,
            &CALIBRATION,
            &mut buffer,
            &mut host,
        )?;
        drop(worker);
        assert_eq!(script.closes, 2);
    }
    Ok(())
}

#[test]
fn a_stalled_receiver_still_observes_the_startup_deadline() {
    let mut script = Script::default();
    let bus = Device(&mut script);
    let start = bus.millis();
    for _ in 0..10_000 {
        let _ = bus.millis();
    }
    assert!(bus.millis() - start >= 10_000);
}

#[test]
fn a_failed_bluetooth_write_leaves_the_first_credit_and_sequence_available() -> Result<(), Fault> {
    let mut script = boot();
    script.error = Some(3);
    let mut host = Host::default();
    let mut buffer = [0; 2048];
    let mut worker = Transport::start(
        Device(&mut script),
        &IMAGE,
        &CALIBRATION,
        &mut buffer,
        &mut host,
    )?;
    assert_eq!(worker.bluetooth(&[2], &mut buffer), Err(Fault::Bus(42)));
    assert!(worker.bluetooth_ready());
    assert!(worker.bluetooth(&[3], &mut buffer)?);
    assert!(!worker.bluetooth_ready());
    assert!(!worker.bluetooth(&[4], &mut buffer)?);
    drop(worker);
    assert_eq!(
        script.sent[3],
        (Bluetooth, [9, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0].to_vec())
    );
    Ok(())
}

#[test]
fn both_resets_hold_the_radio_in_download_mode_and_stop_on_the_first_failed_write() {
    let expected = [
        (Level::Low, 30),
        (Level::High, 1_030),
        (Level::Low, 30),
        (Level::High, 30),
    ];
    for success in 0..=expected.len() {
        let mut applied = Vec::new();
        let result = reset(|level, milliseconds| {
            if applied.len() == success {
                return Err(success);
            }
            applied.push((level, milliseconds));
            Ok(())
        });
        assert_eq!(applied, &expected[..success]);
        assert_eq!(
            result,
            if success == expected.len() {
                Ok(())
            } else {
                Err(success)
            }
        );
    }
}
