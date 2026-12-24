//! One tracing setup for every binary.
//!
//! Filter with `LARP_LOG` (falls back to `RUST_LOG`), e.g.
//! `LARP_LOG=larp_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too. Set `LARP_LOG_FILE` to an absolute path to mirror the same
//! events to a plain-text file, replacing the previous run's log.
//!
//! Set `LARP_SYNC_LOG=1` to write each event synchronously for debugging.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `LARP_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `LARP_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `larp`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,larp=debug"
} else {
    "info"
};

const LOG_QUEUE_CAP: usize = 1024;
const LOG_BATCH_LIMIT: usize = 64;
const LOG_FLUSH_TIMEOUT: Duration = Duration::from_millis(500);

static ASYNC_LOG: OnceLock<Arc<LogQueue>> = OnceLock::new();

enum LogEvent {
    Line(Vec<u8>),
    Flush(SyncSender<()>),
    Stop,
}

struct LogQueue {
    tx: SyncSender<LogEvent>,
    sync_mode: bool,
    dropped: AtomicU64,
    submitted: AtomicU64,
    drained: AtomicU64,
    closed: AtomicBool,
}

impl LogQueue {
    fn spawn(file: Option<File>, sync_mode: bool) -> Arc<Self> {
        let (tx, rx) = mpsc::sync_channel::<LogEvent>(LOG_QUEUE_CAP);
        let queue = Arc::new(Self {
            tx,
            sync_mode,
            dropped: AtomicU64::new(0),
            submitted: AtomicU64::new(0),
            drained: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        });
        if !sync_mode {
            let worker_queue = Arc::clone(&queue);
            let _ = thread::Builder::new()
                .name("larp-log".into())
                .spawn(move || drain_loop(rx, file, worker_queue));
        }
        queue
    }

    fn enqueue(&self, buf: Vec<u8>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        self.submitted.fetch_add(1, Ordering::Relaxed);
        if let Err(TrySendError::Full(_)) = self.tx.try_send(LogEvent::Line(buf)) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            self.drained.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn flush(&self, timeout: Duration) {
        if self.sync_mode || self.closed.load(Ordering::Acquire) {
            return;
        }
        let (done_tx, done_rx) = mpsc::sync_channel(0);
        if self.tx.send(LogEvent::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv_timeout(timeout);
        }
    }

    fn shutdown(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) && !self.sync_mode {
            let _ = self.tx.try_send(LogEvent::Stop);
            self.wait_drained(LOG_FLUSH_TIMEOUT);
        }
    }

    fn wait_drained(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while self.drained.load(Ordering::Acquire) < self.submitted.load(Ordering::Acquire) {
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

fn write_batch(
    stderr: &mut BufWriter<io::Stderr>,
    file: &mut Option<BufWriter<File>>,
    batch: &mut Vec<Vec<u8>>,
    dropped: u64,
) {
    if dropped > 0 {
        let note = format!("logging: dropped {dropped} line(s) while writer was behind\n");
        let _ = stderr.write_all(note.as_bytes());
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(note.as_bytes());
        }
    }
    for line in batch.drain(..) {
        let _ = stderr.write_all(&line);
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(&line);
        }
    }
    let _ = stderr.flush();
    if let Some(f) = file.as_mut() {
        let _ = f.flush();
    }
}

fn drain_loop(rx: Receiver<LogEvent>, file: Option<File>, queue: Arc<LogQueue>) {
    let mut stderr = BufWriter::with_capacity(16 * 1024, io::stderr());
    let mut file = file.map(|f| BufWriter::with_capacity(32 * 1024, f));
    let mut batch = Vec::with_capacity(LOG_BATCH_LIMIT);
    let mut count_done = 0u64;

    loop {
        let first = match rx.recv() {
            Ok(ev) => ev,
            Err(_) => break,
        };
        let mut flush_ack = None;
        let mut stop = false;
        match first {
            LogEvent::Line(line) => {
                batch.push(line);
                count_done += 1;
            }
            LogEvent::Flush(ack) => flush_ack = Some(ack),
            LogEvent::Stop => stop = true,
        }
        while batch.len() < LOG_BATCH_LIMIT && !stop && flush_ack.is_none() {
            match rx.try_recv() {
                Ok(LogEvent::Line(line)) => {
                    batch.push(line);
                    count_done += 1;
                }
                Ok(LogEvent::Flush(ack)) => {
                    flush_ack = Some(ack);
                    break;
                }
                Ok(LogEvent::Stop) => {
                    stop = true;
                    break;
                }
                Err(_) => break,
            }
        }
        let dropped = queue.dropped.swap(0, Ordering::AcqRel);
        if !batch.is_empty() || dropped > 0 {
            write_batch(&mut stderr, &mut file, &mut batch, dropped);
        }
        queue.drained.fetch_add(count_done, Ordering::Release);
        count_done = 0;
        if let Some(ack) = flush_ack {
            let _ = ack.send(());
        }
        if stop {
            break;
        }
    }
}

struct AsyncWriter {
    queue: Arc<LogQueue>,
    buf: Vec<u8>,
}

impl Write for AsyncWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for AsyncWriter {
    fn drop(&mut self) {
        if !self.buf.is_empty() {
            let line = std::mem::take(&mut self.buf);
            self.queue.enqueue(line);
        }
    }
}

#[derive(Clone)]
struct AsyncMakeWriter {
    queue: Arc<LogQueue>,
}

impl<'a> MakeWriter<'a> for AsyncMakeWriter {
    type Writer = AsyncWriter;

    fn make_writer(&'a self) -> Self::Writer {
        AsyncWriter {
            queue: Arc::clone(&self.queue),
            buf: Vec::with_capacity(256),
        }
    }
}

/// Drain events submitted before this call without trapping exit on a stalled pipe.
pub fn flush() {
    if let Some(q) = ASYNC_LOG.get() {
        q.flush(LOG_FLUSH_TIMEOUT);
    }
}

/// Close admission and give the background logger a bounded window to finish.
pub fn shutdown() {
    if let Some(q) = ASYNC_LOG.get() {
        q.shutdown();
    }
}

/// Allocation-free best-effort drain wait suitable for native crash handlers.
pub fn wait_drained_lockfree(max_ms: u64) {
    if let Some(q) = ASYNC_LOG.get() {
        q.wait_drained(Duration::from_millis(max_ms.min(150)));
    }
}

fn sync_log_enabled() -> bool {
    std::env::var("LARP_SYNC_LOG").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

pub fn init() {
    let filter = std::env::var("LARP_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(v).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let path = std::env::var_os("LARP_LOG_FILE");
    let sync_mode = sync_log_enabled();
    if sync_mode {
        let _ = subscriber(filter, path.as_deref().map(Path::new)).try_init();
        return;
    }
    let file = path
        .as_deref()
        .map(Path::new)
        .filter(|p| !p.as_os_str().is_empty())
        .and_then(|p| match open_log(p) {
            Ok(f) => Some(f),
            Err(error) => {
                eprintln!("logging: cannot open {p:?}: {error}, continuing with stderr");
                None
            }
        });
    let queue = LogQueue::spawn(file, false);
    let sub = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_target(true)
                .with_writer(AsyncMakeWriter {
                    queue: Arc::clone(&queue),
                }),
        );
    if sub.try_init().is_ok() {
        let _ = ASYNC_LOG.set(queue);
    } else {
        queue.shutdown();
    }
}

fn open_log(path: &Path) -> anyhow::Result<File> {
    anyhow::ensure!(path.is_absolute(), "expected an absolute log path");
    crate::ensure_outside_repo(path)?;
    Ok(File::create(path)?)
}

fn subscriber(filter: EnvFilter, path: Option<&Path>) -> impl tracing::Subscriber + Send + Sync {
    use std::sync::Mutex;
    // Proton can lose stderr. Keep both outputs under the same level and target filters.
    let file_layer =
        path.filter(|path| !path.as_os_str().is_empty())
            .and_then(|path| match open_log(path) {
                Ok(file) => Some(
                    tracing_subscriber::fmt::layer()
                        .with_ansi(false)
                        .with_writer(Mutex::new(file)),
                ),
                Err(error) => {
                    eprintln!("logging: cannot open {path:?}: {error}, continuing with stderr");
                    None
                }
            });
    tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(std::io::stderr),
        )
        .with(file_layer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scratch;
    use std::fs;

    #[test]
    fn log_mirrors_filtered_events_as_plain_text_for_the_current_run() {
        let dir = Scratch::new("log");
        let path = dir.0.join("last run.log");
        fs::write(&path, "previous run").unwrap();
        let sub = subscriber(EnvFilter::new("warn"), Some(&path));
        tracing::subscriber::with_default(sub, || {
            tracing::info!("filtered out");
            tracing::warn!("current run");
        });
        let log = fs::read_to_string(&path).unwrap();
        assert!(log.contains("current run"));
        assert!(!log.contains("previous run"));
        assert!(!log.contains("filtered out"));
        assert!(!log.contains('\x1b'));
    }

    #[test]
    fn disabled_or_unavailable_log_keeps_stderr_enabled() {
        let dir = Scratch::new("log-fallback");
        let path = dir.0.join("last-run.log");
        fs::write(&path, "keep").unwrap();
        for dest in [None, Some(Path::new("")), Some(dir.0.as_path())] {
            let sub = subscriber(EnvFilter::new("info"), dest);
            tracing::subscriber::with_default(sub, || {
                assert!(tracing::enabled!(tracing::Level::INFO))
            });
        }
        fs::write(dir.0.join(crate::policy::ROOT_MARKER), "").unwrap();
        assert!(open_log(&path).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "keep");
    }

    #[test]
    fn async_logger_drains_and_flushes_to_file() {
        let dir = Scratch::new("log-async");
        let path = dir.0.join("async.log");
        let file = open_log(&path).unwrap();
        let queue = LogQueue::spawn(Some(file), false);
        let sub = tracing_subscriber::registry()
            .with(CAP)
            .with(EnvFilter::new("info"))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(AsyncMakeWriter {
                        queue: Arc::clone(&queue),
                    }),
            );
        tracing::subscriber::with_default(sub, || {
            for i in 0..16 {
                tracing::info!("async event {i}");
            }
        });
        queue.flush(Duration::from_secs(2));
        queue.shutdown();
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("async event 0"));
        assert!(content.contains("async event 15"));
    }
}
