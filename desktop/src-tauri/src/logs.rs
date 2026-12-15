//! Diagnostic log: local files rotated at 1 MB × 3 (SPEC §5.7). Never contains scanned or
//! field values; the core logs only IDs, sequence numbers, lengths and statuses.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_BYTES: u64 = 1024 * 1024;
const FILES: usize = 3;

struct Rotating {
    dir: PathBuf,
    file: Option<File>,
    size: u64,
}

impl Rotating {
    fn path(&self, n: usize) -> PathBuf {
        if n == 0 {
            self.dir.join("beepbridge.log")
        } else {
            self.dir.join(format!("beepbridge.{n}.log"))
        }
    }

    fn open(&mut self) -> io::Result<()> {
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path(0))?;
        self.size = f.metadata().map(|m| m.len()).unwrap_or(0);
        self.file = Some(f);
        Ok(())
    }

    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        for n in (0..FILES - 1).rev() {
            let from = self.path(n);
            if from.exists() {
                fs::rename(&from, self.path(n + 1))?;
            }
        }
        self.open()
    }
}

#[derive(Clone)]
struct Writer(Arc<Mutex<Rotating>>);

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut r = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if r.file.is_none() || r.size + buf.len() as u64 > MAX_BYTES {
            if r.file.is_some() {
                r.rotate()?;
            } else {
                r.open()?;
            }
        }
        let n = r.file.as_mut().expect("opened above").write(buf)?;
        r.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut r = self.0.lock().unwrap_or_else(|e| e.into_inner());
        r.file.as_mut().map_or(Ok(()), |f| f.flush())
    }
}

pub fn init(dir: &Path) {
    let writer = Writer(Arc::new(Mutex::new(Rotating {
        dir: dir.to_owned(),
        file: None,
        size: 0,
    })));
    let filter = tracing_subscriber::EnvFilter::try_from_env("BEEPBRIDGE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .try_init();
}
