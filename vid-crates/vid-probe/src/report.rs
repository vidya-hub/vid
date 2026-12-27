//! The report file.

use std::fmt::Display;
use std::fs::File;
use std::io::{Result, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Instant;

pub type Outcome = std::result::Result<String, Box<dyn std::error::Error>>;

pub struct Report {
    file: File,
    passed: u32,
    failed: Vec<String>,
}

impl Report {
    pub fn create(path: &Path) -> Result<Report> {
        let mut file = File::create(path)?;
        writeln!(file, "vid-probe {}", env!("CARGO_PKG_VERSION"))?;
        Ok(Report { file, passed: 0, failed: Vec::new() })
    }

    /// Writes one line and makes sure it reaches storage.
    pub fn line(&mut self, text: impl Display) {
        println!("{text}");
        let _ = writeln!(self.file, "{text}");
        let _ = self.file.sync_data();
    }

    pub fn section(&mut self, title: &str) {
        self.line(format_args!("\n[{title}]"));
    }

    /// Runs one check, recording an error or a panic as a failure.
    pub fn check(&mut self, name: &str, check: impl FnOnce() -> Outcome) {
        self.line(format_args!("....  {name}"));
        let start = Instant::now();
        let outcome = catch_unwind(AssertUnwindSafe(check)).unwrap_or_else(|_| Err("panicked".into()));
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        match outcome {
            Ok(detail) => {
                self.passed += 1;
                self.line(format_args!("PASS  {name} ({ms:.1} ms) {detail}"));
            }
            Err(error) => {
                self.failed.push(name.to_owned());
                self.line(format_args!("FAIL  {name} ({ms:.1} ms) {error}"));
            }
        }
    }

    /// Writes the summary. True when nothing failed.
    pub fn finish(mut self) -> bool {
        self.section("result");
        let (passed, failed) = (self.passed, self.failed.join(", "));
        if failed.is_empty() {
            self.line(format_args!("ALL PASSED ({passed} checks)"));
        } else {
            self.line(format_args!("{passed} passed, FAILED: {failed}"));
        }
        self.failed.is_empty()
    }
}
