use std::io::{self, IsTerminal, Write};
use std::process;
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

const BLOCK: usize = 8_192;
const LONGEST: Duration = Duration::from_millis(100);

static GATHERED: Mutex<Gathered> = Mutex::new(Gathered { bytes: Vec::new(), ended: false });
static GATHERING: Condvar = Condvar::new();
static SCREEN: OnceLock<bool> = OnceLock::new();

struct Gathered {
    bytes: Vec<u8>,
    ended: bool,
}

impl Gathered {
    fn add(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() >= BLOCK {
            self.write();
        }
    }

    fn write(&mut self) {
        if !self.bytes.is_empty() {
            written(&mut io::stdout().lock(), &self.bytes);
            self.bytes.clear();
        }
    }
}

pub(crate) struct Output;

pub(crate) struct Errors;

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        print(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        settle();
        Ok(())
    }
}

impl Write for Errors {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        tell(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn print(bytes: &[u8]) {
    if *SCREEN.get_or_init(|| io::stdout().is_terminal()) {
        written(&mut io::stdout().lock(), bytes);
    } else {
        gathered().add(bytes);
    }
}

pub(crate) fn last(bytes: &[u8]) {
    let mut gathered = gathered();
    gathered.bytes.extend_from_slice(bytes);
    gathered.write();
}

pub(crate) fn tell(bytes: &[u8]) {
    settle();
    written(&mut io::stderr().lock(), bytes);
}

pub(crate) fn settle() {
    gathered().write();
}

pub(crate) fn abandon() {
    if let Ok(mut gathered) = GATHERED.try_lock() {
        let _ = io::stdout().write_all(&gathered.bytes).and_then(|()| io::stdout().flush());
        gathered.bytes.clear();
    }
}

fn gathered() -> MutexGuard<'static, Gathered> {
    GATHERED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn watch() {
    let mut gathered = gathered();
    while !gathered.ended {
        gathered = waited(GATHERING.wait_timeout_while(gathered, LONGEST, |gathered| !gathered.ended)).0;
        gathered.write();
    }
}

pub(crate) fn end() {
    let mut gathered = gathered();
    gathered.write();
    gathered.ended = true;
    GATHERING.notify_all();
}

fn waited<T>(result: Result<T, PoisonError<T>>) -> T {
    result.unwrap_or_else(PoisonError::into_inner)
}

fn written(stream: &mut impl Write, bytes: &[u8]) {
    if stream.write_all(bytes).and_then(|()| stream.flush()).is_err() {
        process::exit(1);
    }
}
