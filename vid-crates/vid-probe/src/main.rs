//! Proves that everything vid needs from Rust and the kernel works on this
//! Kindle, and times the screen. Usage: `vid-probe <output folder>`.
//!
//! The report is written line by line, so if the program is killed the last
//! line names the check that did it.

mod checks;
#[cfg(target_os = "linux")]
mod device;
mod report;

use report::Report;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(folder) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: vid-probe <output folder>");
        return ExitCode::from(2);
    };
    let mut report = match Report::create(&folder.join("report.txt")) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("vid-probe: cannot write the report: {error}");
            return ExitCode::from(2);
        }
    };

    #[cfg(target_os = "linux")]
    device::describe(&mut report);
    checks::run(&mut report, &folder);
    #[cfg(target_os = "linux")]
    device::time_screen(&mut report);

    if report.finish() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
