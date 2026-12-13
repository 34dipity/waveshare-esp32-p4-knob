use core::future::pending;
use device_core::console::Reply;
use device_runtime::ports::ConsoleIo;
use embassy_time::Timer;
use std::{
    io::Read,
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread,
    time::Duration,
};

const STACK_BYTES: usize = 4_096;
const QUEUE: usize = 160;
const IDLE: Duration = Duration::from_millis(10);
const POLL_MILLISECONDS: u64 = 20;

pub struct StdioConsole {
    bytes: Option<Receiver<u8>>,
}

impl StdioConsole {
    #[must_use]
    pub fn start() -> Self {
        let (typed, bytes) = sync_channel(QUEUE);
        let spawned = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn(move || copy(&typed));
        match spawned {
            Ok(_) => Self { bytes: Some(bytes) },
            Err(error) => {
                log::warn!("console thread failed to start, so the console reads nothing: {error}");
                Self { bytes: None }
            }
        }
    }
}

fn copy(typed: &SyncSender<u8>) {
    let mut input = std::io::stdin();
    let mut byte = [0];
    loop {
        match input.read(&mut byte) {
            Ok(1) => {
                if typed.send(byte[0]).is_err() {
                    return;
                }
            }
            Ok(_) | Err(_) => thread::sleep(IDLE),
        }
    }
}

impl ConsoleIo for StdioConsole {
    async fn read(&mut self, buffer: &mut [u8]) -> usize {
        let Some(bytes) = self.bytes.as_ref() else {
            return pending().await;
        };
        loop {
            let mut count = 0;
            for slot in buffer.iter_mut() {
                match bytes.try_recv() {
                    Ok(byte) => {
                        *slot = byte;
                        count += 1;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            if count > 0 {
                return count;
            }
            Timer::after_millis(POLL_MILLISECONDS).await;
        }
    }

    fn reply(&mut self, reply: &Reply) {
        println!("{reply}");
    }
}
