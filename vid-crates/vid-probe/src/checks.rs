//! What vid needs from Rust's standard library, SQLite and the kernel.

use crate::report::{Outcome, Report};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub fn run(report: &mut Report, folder: &Path) {
    report.section("rust on this kernel");
    report.check("clocks", clocks);
    report.check("sleep", sleep);
    report.check("threads and channels", threads);
    report.check("condition variable timeout", condvar_timeout);
    report.check("panic recovery", panic_recovery);
    report.check("random numbers", random);
    report.check("run a program", run_program);
    report.check("local network socket", socket);
    report.check("files on the drive", || files(folder));
    report.check("files in memory", || files(Path::new("/tmp")));
    report.check("SQLite on the drive", || sqlite(folder));
    report.check("SQLite in memory storage", || sqlite(Path::new("/tmp")));
}

fn ensure(condition: bool, message: &str) -> Result<(), Box<dyn std::error::Error>> {
    if condition { Ok(()) } else { Err(message.into()) }
}

fn clocks() -> Outcome {
    let mut last = Instant::now();
    for _ in 0..10_000 {
        let now = Instant::now();
        ensure(now >= last, "the monotonic clock went backwards")?;
        last = now;
    }
    let unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_secs();
    Ok(format!("unix time {unix}"))
}

fn sleep() -> Outcome {
    let start = Instant::now();
    thread::sleep(Duration::from_millis(50));
    let slept = start.elapsed();
    ensure(slept >= Duration::from_millis(50), "woke too early")?;
    ensure(slept < Duration::from_millis(500), "woke far too late")?;
    Ok(format!("50 ms took {:.1} ms", slept.as_secs_f64() * 1000.0))
}

fn threads() -> Outcome {
    let total = Arc::new(Mutex::new(0u64));
    let (sender, receiver) = mpsc::channel();
    let workers: Vec<_> = (0..4u64)
        .map(|id| {
            let (total, sender) = (Arc::clone(&total), sender.clone());
            thread::spawn(move || {
                for _ in 0..5_000 {
                    *total.lock().unwrap() += 1;
                }
                sender.send(id).unwrap();
            })
        })
        .collect();
    drop(sender);
    let mut ids: Vec<u64> = receiver.iter().collect();
    for worker in workers {
        worker.join().map_err(|_| "a worker panicked")?;
    }
    ids.sort_unstable();
    ensure(ids == [0, 1, 2, 3], "a message was lost")?;
    ensure(*total.lock().unwrap() == 20_000, "a locked update was lost")?;
    Ok(String::new())
}

fn condvar_timeout() -> Outcome {
    let (lock, wake) = (Mutex::new(()), Condvar::new());
    let start = Instant::now();
    let guard = lock.lock().unwrap();
    let limit = Duration::from_millis(50);
    let (_guard, result) = wake.wait_timeout_while(guard, limit, |_| true).unwrap();
    ensure(result.timed_out(), "did not time out")?;
    ensure(start.elapsed() >= limit, "timed out too early")?;
    Ok(String::new())
}

fn panic_recovery() -> Outcome {
    let result = thread::spawn(|| std::panic::resume_unwind(Box::new("expected"))).join();
    ensure(result.is_err(), "the panic was not reported")?;
    Ok(String::new())
}

fn random() -> Outcome {
    // HashMap seeds itself from the kernel, the usual trouble spot on old ones.
    let map: HashMap<u32, u32> = (0..1000).map(|n| (n, n * 2)).collect();
    ensure(map.len() == 1000 && map[&500] == 1000, "wrong map contents")?;
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    ensure(bytes.iter().any(|&b| b != 0), "only zeros")?;
    Ok(String::new())
}

fn run_program() -> Outcome {
    let output = Command::new("/bin/sh").args(["-c", "echo vid; exit 3"]).output()?;
    ensure(output.stdout == b"vid\n", "wrong output")?;
    ensure(output.status.code() == Some(3), "wrong exit code")?;
    Ok(String::new())
}

fn socket() -> Outcome {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let client = thread::spawn(move || -> std::io::Result<()> {
        let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))?;
        stream.write_all(b"hello")
    });
    let (mut stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    client.join().map_err(|_| "the client panicked")??;
    ensure(text == "hello", "wrong data")?;
    Ok(String::new())
}

fn files(folder: &Path) -> Outcome {
    let (new, old) = (folder.join("probe-new.tmp"), folder.join("probe-old.tmp"));
    let data: Vec<u8> = (0..4u32 << 20).map(|n| ((n * 31) >> 3) as u8).collect();
    fs::write(&old, b"old")?;
    let start = Instant::now();
    let mut file = fs::File::create(&new)?;
    file.write_all(&data)?;
    file.sync_all()?;
    let written = start.elapsed();
    drop(file);
    fs::rename(&new, &old)?;
    let same = fs::read(&old)? == data;
    let listed = fs::read_dir(folder)?.flatten().any(|entry| entry.path() == old);
    let size = fs::metadata(&old)?.len();
    fs::remove_file(&old)?;
    ensure(same, "read back different data")?;
    ensure(listed && size == data.len() as u64, "the folder listing is wrong")?;
    Ok(format!("wrote 4 MB at {:.1} MB/s", 4.0 / written.as_secs_f64()))
}

fn sqlite(folder: &Path) -> Outcome {
    let path = folder.join("probe.db");
    let _ = fs::remove_file(&path);
    let result = (|| -> Outcome {
        let mut db = rusqlite::Connection::open(&path)?;
        db.execute_batch("CREATE TABLE page (book TEXT, number INTEGER, PRIMARY KEY (book, number));")?;
        let batch = db.transaction()?;
        for number in 0..500 {
            batch.execute("INSERT INTO page VALUES ('పుస్తకం', ?1)", [number])?;
        }
        batch.commit()?;
        // What a page turn costs: one small durable write.
        let start = Instant::now();
        for number in 500..505 {
            db.execute("INSERT INTO page VALUES ('పుస్తకం', ?1)", [number])?;
        }
        let save = start.elapsed().as_secs_f64() * 1000.0 / 5.0;
        drop(db);
        let db = rusqlite::Connection::open(&path)?;
        let count: u32 =
            db.query_row("SELECT count(*) FROM page WHERE book = 'పుస్తకం'", [], |row| row.get(0))?;
        let health: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        ensure(count == 505, "rows were lost")?;
        ensure(health == "ok", &health)?;
        Ok(format!("{save:.1} ms per saved position"))
    })();
    let _ = fs::remove_file(&path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_passes_here() {
        let folder = std::env::temp_dir().join(format!("vid-probe-test-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut report = Report::create(&folder.join("report.txt")).unwrap();
        run(&mut report, &folder);
        let passed = report.finish();
        let text = fs::read_to_string(folder.join("report.txt")).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert!(passed, "{text}");
        assert!(text.contains("ALL PASSED (12 checks)"));
    }

    #[test]
    fn failures_and_panics_are_reported() {
        let path = std::env::temp_dir().join(format!("vid-probe-fail-{}.txt", std::process::id()));
        let mut report = Report::create(&path).unwrap();
        report.check("errors", || Err("broken".into()));
        report.check("panics", || panic!("expected in this test"));
        assert!(!report.finish());
        let text = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(text.contains("FAILED: errors, panics"), "{text}");
    }
}
