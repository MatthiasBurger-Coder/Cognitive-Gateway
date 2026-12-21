use super::LocalInferenceError as Error;
use flate2::read::MultiGzDecoder;
use std::io::{Read, Write};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const HEADER_LIMIT: usize = 32768;
const POLL: Duration = Duration::from_millis(25);
static ACTIVE: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

pub(super) struct Permit;

impl Permit {
    pub fn acquire(limit: usize) -> Result<Self, Error> {
        let mut active = ACTIVE.lock().map_err(|_| Error::Unavailable)?;
        if *active >= limit {
            return Err(Error::Busy);
        }
        *active += 1;
        Ok(Self)
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
    }
}

pub(super) struct Budget<'a> {
    deadline: Instant,
    cancelled: &'a AtomicBool,
}

impl<'a> Budget<'a> {
    pub fn new(seconds: u32, cancelled: &'a AtomicBool) -> Self {
        Self {
            deadline: Instant::now() + Duration::from_secs(seconds.into()),
            cancelled,
        }
    }
    pub fn check(&self) -> Result<(), Error> {
        if self.cancelled.load(Ordering::Acquire) {
            Err(Error::Cancelled)
        } else if Instant::now() >= self.deadline {
            Err(Error::Timeout)
        } else {
            Ok(())
        }
    }
}

pub(super) struct Limits {
    pub connect: usize,
    idle: usize,
    pub encoded: usize,
    decoded: usize,
    pub concurrent: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: 10,
            idle: 180,
            encoded: 2097152,
            decoded: 2097152,
            concurrent: 4,
        }
    }
}

pub(super) fn setting(key: &str, default: usize, max: usize) -> Result<usize, Error> {
    match std::env::var_os(format!("CG_LOCAL_INFERENCE_{key}")) {
        None => Ok(default),
        Some(value) => value
            .to_str()
            .and_then(|v| v.parse().ok())
            .filter(|v| (1..=max).contains(v))
            .ok_or(Error::InvalidRequest),
    }
}

impl Limits {
    pub fn from_environment() -> Result<Self, Error> {
        let d = Self::default();
        Ok(Self {
            connect: setting("CONNECT_TIMEOUT", d.connect, 3600)?,
            idle: setting("READ_TIMEOUT", d.idle, 3600)?,
            encoded: setting("MAX_ENCODED_BYTES", d.encoded, 16 << 20)?,
            decoded: setting("MAX_DECODED_BYTES", d.decoded, 16 << 20)?,
            concurrent: setting("MAX_CONCURRENT", d.concurrent, 32)?,
        })
    }

    pub fn read(
        &self,
        mut command: Command,
        config: String,
        budget: &Budget,
    ) -> Result<Vec<u8>, Error> {
        let mut child = command.spawn().map_err(|_| Error::Unavailable)?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let mut stdout = child.stdout.take().expect("piped stdout");
        // A bounded handoff lets the supervisor interrupt even a blocked pipe.
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new().spawn(move || {
            stdin.write_all(config.as_bytes())?;
            drop(stdin);
            let mut chunk = [0; 8192];
            loop {
                let n = stdout.read(&mut chunk)?;
                if n == 0 || tx.send(chunk[..n].to_vec()).is_err() {
                    return Ok::<_, std::io::Error>(());
                }
            }
        });
        let mut response = Response::default();
        let mut last = Instant::now();
        let result = (|| {
            loop {
                budget.check()?;
                if last.elapsed() >= Duration::from_secs(self.idle as u64) {
                    return Err(Error::Timeout);
                }
                match rx.recv_timeout(POLL) {
                    Ok(bytes) => {
                        last = Instant::now();
                        response.push(&bytes, self)?;
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => {
                        if let Some(status) = child.try_wait().map_err(|_| Error::Unavailable)? {
                            return match status.code() {
                                Some(0) => Ok(()),
                                Some(28) => Err(Error::Timeout),
                                Some(63) => Err(Error::ResponseTooLarge),
                                _ => Err(Error::Unavailable),
                            };
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        })();
        drop(rx);
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let io = worker.ok().and_then(|w| w.join().ok()).and_then(Result::ok);
        result?;
        io.ok_or(Error::Unavailable)?;
        response.decode(self.decoded, budget)
    }
}

#[derive(Default)]
struct Response {
    header: Vec<u8>,
    gzip: Option<bool>,
    body: Vec<u8>,
}

impl Response {
    fn push(&mut self, mut bytes: &[u8], limits: &Limits) -> Result<(), Error> {
        while self.gzip.is_none() {
            let Some((&byte, rest)) = bytes.split_first() else {
                return Ok(());
            };
            if self.header.len() == HEADER_LIMIT {
                return Err(Error::ResponseTooLarge);
            }
            self.header.push(byte);
            bytes = rest;
            if self.header.ends_with(b"\r\n\r\n") {
                self.gzip = Some(headers(&self.header)?);
            }
        }
        let size = self.body.len() + bytes.len();
        if size > limits.encoded || (self.gzip == Some(false) && size > limits.decoded) {
            return Err(Error::ResponseTooLarge);
        }
        self.body.extend_from_slice(bytes);
        Ok(())
    }

    fn decode(self, limit: usize, budget: &Budget) -> Result<Vec<u8>, Error> {
        if !self.gzip.ok_or(Error::InvalidProposal)? {
            return Ok(self.body);
        }
        let mut decoder = MultiGzDecoder::new(self.body.as_slice());
        let mut body = Vec::new();
        let mut chunk = [0; 8192];
        loop {
            budget.check()?;
            let n = decoder
                .read(&mut chunk)
                .map_err(|_| Error::InvalidProposal)?;
            if n == 0 {
                return Ok(body);
            }
            if body.len() + n > limit {
                return Err(Error::ResponseTooLarge);
            }
            body.extend_from_slice(&chunk[..n]);
        }
    }
}

fn headers(bytes: &[u8]) -> Result<bool, Error> {
    let mut lines = std::str::from_utf8(bytes)
        .map_err(|_| Error::UnsupportedResponse)?
        .lines();
    if lines.next().and_then(|line| line.split_whitespace().nth(1)) != Some("200") {
        return Err(Error::Unavailable);
    }
    let mut json = false;
    let mut gzip = None;
    for line in lines.take_while(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':').ok_or(Error::UnsupportedResponse)?;
        if name.trim() != name {
            return Err(Error::UnsupportedResponse);
        }
        if name.eq_ignore_ascii_case("content-type") {
            if json
                || !value
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            {
                return Err(Error::UnsupportedResponse);
            }
            json = true;
        } else if name.eq_ignore_ascii_case("content-encoding") {
            let compressed = value.trim().eq_ignore_ascii_case("gzip");
            if gzip.is_some() || !(compressed || value.trim().eq_ignore_ascii_case("identity")) {
                return Err(Error::UnsupportedResponse);
            }
            gzip = Some(compressed);
        }
    }
    json.then_some(gzip.unwrap_or(false))
        .ok_or(Error::UnsupportedResponse)
}
