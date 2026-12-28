#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::Foundation::EXCEPTION_BREAKPOINT;
use windows_sys::Win32::System::Diagnostics::Debug::{
    AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH,
    EXCEPTION_POINTERS, RaiseException,
};

const TEST_LOG: &str = "WINMAC_TEST_CRASH_LOG";

#[test]
fn first_chance_breakpoint_logging() {
    if let Some(log) = std::env::var_os(TEST_LOG) {
        winmac_loader::log_crashes_to(PathBuf::from(log));
        winmac_loader::note_title_output("synthetic title output");
        winmac_loader::report_crashes();

        unsafe extern "system" fn handle_breakpoint(info: *mut EXCEPTION_POINTERS) -> i32 {
            // SAFETY: the system passes valid exception pointers.
            if unsafe { (*(*info).ExceptionRecord).ExceptionCode } == EXCEPTION_BREAKPOINT {
                EXCEPTION_CONTINUE_EXECUTION
            } else {
                EXCEPTION_CONTINUE_SEARCH
            }
        }

        // SAFETY: register after WinMac's vectored handler. This synthetic
        // breakpoint is continuable and the handler needs no extra data.
        unsafe {
            assert!(!AddVectoredExceptionHandler(0, Some(handle_breakpoint)).is_null());
            RaiseException(EXCEPTION_BREAKPOINT as u32, 0, 0, std::ptr::null());
        }
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    for opt_in in [false, true] {
        let log = dir.path().join(format!("breakpoint-{opt_in}.log"));
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "first_chance_breakpoint_logging", "--nocapture"])
            .env(TEST_LOG, &log)
            .env_remove("WINMAC_CRASH_BREAKPOINTS");
        if opt_in {
            child.env("WINMAC_CRASH_BREAKPOINTS", "1");
        }
        let output = child.output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{}\n{stderr}", output.status);
        assert!(stderr.contains("first-chance exception 0x80000003"));

        if cfg!(feature = "diagnostics") && opt_in {
            let report = std::fs::read_to_string(&log).unwrap();
            assert!(report.contains("first-chance exception 0x80000003 at "));
            assert!(report.contains("  #0 "));
            assert!(report.contains("  title said: synthetic title output"));
            assert!(!report.contains("unhandled exception"));
        } else {
            assert!(!log.exists());
        }
    }
}

const TEST_TOGETHER: &str = "WINMAC_TEST_FAULT_TOGETHER";
const THREADS: usize = 3;

/// A fault the thread goes on behind ([`go_on`]). A real instruction: the x86-64 Wine does not come back from a raised exception.
fn fault() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: the handler has the thread go on behind the instruction, which changes nothing.
    unsafe {
        std::arch::asm!("int3")
    }
    #[cfg(not(target_arch = "x86_64"))]
    // SAFETY: continuable, and without data.
    unsafe {
        RaiseException(EXCEPTION_BREAKPOINT as u32, 0, 0, std::ptr::null())
    }
}

unsafe extern "system" fn go_on(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system passes valid exception pointers.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    if record.ExceptionCode != EXCEPTION_BREAKPOINT {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    if cfg!(target_arch = "x86_64") {
        context.Rip = record.ExceptionAddress as u64 + 1;
    }
    EXCEPTION_CONTINUE_EXECUTION
}

/// In the child: three threads that hit a breakpoint in the same moment.
fn fault_together() {
    winmac_loader::report_crashes();
    // SAFETY: registered behind the loader's, so asked after it.
    unsafe { assert!(!AddVectoredExceptionHandler(0, Some(go_on)).is_null()) };
    let together = std::sync::Barrier::new(THREADS);
    std::thread::scope(|s| {
        for i in 0..THREADS {
            let together = &together;
            let work = move || {
                together.wait();
                fault();
            };
            std::thread::Builder::new().name(format!("worker {i}")).spawn_scoped(s, work).unwrap();
        }
    });
}

/// What the child that runs `test` said.
fn said_by_child(test: &str) -> String {
    let child = Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--nocapture"]).env(TEST_TOGETHER, "1").output();
    let output = child.unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{}\n{said}", output.status);
    said
}

/// Three threads that fault in the same moment: three whole reports, and in none a line of another's.
#[test]
fn threads_that_fault_together_report_one_after_the_other() {
    if std::env::var_os(TEST_TOGETHER).is_some() {
        return fault_together();
    }
    let said = said_by_child("threads_that_fault_together_report_one_after_the_other");
    let reports: Vec<&str> = said.split("WinMac: first-chance exception 0x80000003 at ").skip(1).collect();
    assert_eq!(reports.len(), THREADS, "{said}");
    for report in reports {
        let lines: Vec<&str> = report.lines().skip(1).filter(|l| l.starts_with("  ")).collect();
        let count = |start: &str| lines.iter().filter(|l| l.starts_with(start)).count();
        assert_eq!([count("  rax "), count("  r8 "), count("  #0 ")], [1; 3], "{report}");
        // The frames are numbered from 0 on, one after the other.
        let frames = lines.iter().filter(|l| l.starts_with("  #")).enumerate();
        assert!(frames.clone().count() > 1 && frames.clone().all(|(i, l)| l.starts_with(&format!("  #{i:<2} "))), "{report}");
    }
}
