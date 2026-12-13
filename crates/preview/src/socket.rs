use crate::board::{Bench, Incoming};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
};

fn retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

pub struct SerialSocket {
    listener: UnixListener,
    program: Option<UnixStream>,
    passed: usize,
}

impl SerialSocket {
    pub fn bind(path: &Path) -> io::Result<Self> {
        let _ = fs::remove_file(path);
        let listener = UnixListener::bind(path)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            program: None,
            passed: 0,
        })
    }

    pub fn pass(&mut self, bench: &mut Bench<'_>) -> io::Result<()> {
        if self.program.is_none()
            && let Ok((stream, _)) = self.listener.accept()
        {
            stream.set_nonblocking(true)?;
            self.program = Some(stream);
            self.passed = bench.serial.len();
            bench.host(Incoming::Arrive)?;
        }
        let Some(program) = self.program.as_mut() else {
            return Ok(());
        };
        let mut bytes = [0; 256];
        match program.read(&mut bytes) {
            Ok(0) => return self.leave(bench),
            Ok(count) => {
                bench.host(Incoming::Bytes(
                    bytes.get(..count).unwrap_or_default().to_vec(),
                ))?;
            }
            Err(error) if retry(&error) => {}
            Err(_) => return self.leave(bench),
        }
        if let Some(fresh) = bench.serial.get(self.passed..)
            && !fresh.is_empty()
        {
            match program.write(fresh) {
                Ok(0) => return self.leave(bench),
                Ok(count) => self.passed += count,
                Err(error) if retry(&error) => {}
                Err(_) => return self.leave(bench),
            }
        }
        Ok(())
    }

    pub fn drop_program(&mut self) {
        self.program = None;
    }

    fn leave(&mut self, bench: &mut Bench<'_>) -> io::Result<()> {
        self.program = None;
        bench.host(Incoming::Leave)
    }
}
