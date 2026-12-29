#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;

use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, EXCEPTION_ILLEGAL_INSTRUCTION};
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
fn fault(code: i32) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: the handler has the thread go on behind the instruction, which changes nothing.
    unsafe {
        if code == EXCEPTION_BREAKPOINT { std::arch::asm!("int3") } else { std::arch::asm!("ud2") }
    }
    #[cfg(not(target_arch = "x86_64"))]
    // SAFETY: continuable, and without data.
    unsafe {
        RaiseException(code as u32, 0, 0, std::ptr::null())
    }
}

unsafe extern "system" fn go_on(info: *mut EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system passes valid exception pointers.
    let (record, context) = unsafe { (&*(*info).ExceptionRecord, &mut *(*info).ContextRecord) };
    let len = match record.ExceptionCode {
        EXCEPTION_BREAKPOINT => 1,
        EXCEPTION_ILLEGAL_INSTRUCTION => 2,
        _ => return EXCEPTION_CONTINUE_SEARCH,
    };
    if cfg!(target_arch = "x86_64") {
        context.Rip = record.ExceptionAddress as u64 + len;
    }
    EXCEPTION_CONTINUE_EXECUTION
}

/// In the child: three threads that hit a breakpoint in the same moment. How long it took is the last line.
fn fault_together(state: fn() -> Vec<String>) {
    winmac_loader::report_crashes();
    winmac_loader::call_witness(winmac_loader::Witness {
        at: |address| (address >> 32 != 0).then(|| "known above".into()),
        state,
    });
    // SAFETY: registered behind the loader's, so asked after it.
    unsafe { assert!(!AddVectoredExceptionHandler(0, Some(go_on)).is_null()) };
    let together = std::sync::Barrier::new(THREADS);
    let since = std::time::Instant::now();
    std::thread::scope(|s| {
        for i in 0..THREADS {
            let together = &together;
            let work = move || {
                together.wait();
                fault(EXCEPTION_BREAKPOINT);
            };
            std::thread::Builder::new().name(format!("worker {i}")).spawn_scoped(s, work).unwrap();
        }
    });
    eprintln!("took {} ms", since.elapsed().as_millis());
}

/// What the child that runs `test` said.
fn said_by_child(test: &str) -> String {
    let child = Command::new(std::env::current_exe().unwrap()).args(["--exact", test, "--nocapture"]).env(TEST_TOGETHER, "1").output();
    let output = child.unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{}\n{said}", output.status);
    said
}

/// Three threads that fault in the same moment: three whole reports, each with its thread's number and name, what the layers
/// above know, and no line of another's in between.
#[test]
fn threads_that_fault_together_report_one_after_the_other() {
    if std::env::var_os(TEST_TOGETHER).is_some() {
        return fault_together(|| vec!["all is well above".into()]);
    }
    let said = said_by_child("threads_that_fault_together_report_one_after_the_other");
    let reports: Vec<&str> = said.split("WinMac: first-chance exception 0x80000003 at ").skip(1).collect();
    assert_eq!(reports.len(), THREADS, "{said}");
    let mut names = Vec::new();
    for report in reports {
        let lines: Vec<&str> = report.lines().skip(1).filter(|l| l.starts_with("  ")).collect();
        let count = |start: &str| lines.iter().filter(|l| l.starts_with(start)).count();
        assert_eq!([count("  rax "), count("  r8 "), count("  #0 "), count("  thread "), count("  all is well above")], [1; 5], "{report}");
        // The frames are numbered from 0 on, one after the other.
        let frames = lines.iter().filter(|l| l.starts_with("  #")).enumerate();
        assert!(frames.clone().count() > 1 && frames.clone().all(|(i, l)| l.starts_with(&format!("  #{i:<2} "))), "{report}");
        let thread = lines.iter().find_map(|l| l.strip_prefix("  thread ")).unwrap();
        let (number, rest) = thread.split_once(" \"").unwrap();
        assert!(number.parse::<u32>().is_ok_and(|n| n != 0), "{thread}");
        let (name, rest) = rest.split_once("\", start ").unwrap();
        assert!(rest.contains(", last error "), "{thread}");
        names.push(name.to_owned());
        assert!(lines.iter().any(|l| l.contains("the host refused no request for memory")), "{report}");
    }
    names.sort();
    assert_eq!(names, ["worker 0", "worker 1", "worker 2"]);
}

/// The end of a title in one of Wine's own functions: the report names the function, and what every other thread did.
#[test]
fn the_report_names_wines_function_and_the_other_threads() {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    if let Some(log) = std::env::var_os(TEST_LOG) {
        winmac_loader::log_crashes_to(PathBuf::from(log));
        winmac_loader::report_crashes();
        let (tell, wait) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new().name("sleeper".into()).spawn(move || wait.recv()).unwrap();
        std::thread::Builder::new().name("worker".into()).spawn(|| loop { std::hint::spin_loop() }).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        // SAFETY: a function every ucrtbase has. It reads through the null pointer, and nobody handles that: this process ends here.
        unsafe {
            let library = GetModuleHandleA(c"ucrtbase.dll".as_ptr().cast());
            let function = GetProcAddress(library, c"wcslen".as_ptr().cast()).unwrap();
            let length = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn(*const u16) -> usize>(function);
            println!("{}", length(std::hint::black_box(std::ptr::null())));
        }
        drop(tell);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("crash.log");
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_report_names_wines_function_and_the_other_threads", "--nocapture"])
        .env(TEST_LOG, &log)
        .output()
        .unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    let kept = std::fs::read_to_string(&log).unwrap();
    for text in [said.split("WinMac: unhandled exception ").nth(1).expect(&said), kept.as_str()] {
        assert!(text.contains("0xc0000005 at ucrtbase.dll+0x"), "{text}");
        assert!(text.contains(" [wcslen+0x"), "{text}");
        assert_eq!(text.matches("  in brackets: ").count(), 1, "{text}");
        let (_, others) = text.split_once(" other threads, the innermost place first").expect(text);
        let place = |name: &str| others.lines().position(|l| l.contains(name)).unwrap_or_else(|| panic!("no {name}: {text}"));
        assert!(place("\"worker\"") < place("\"sleeper\""), "{text}");
        assert!(others.lines().any(|l| l.contains("\"sleeper\"") && l.contains("ntdll.dll+0x") && l.contains(" < ")), "{text}");
        assert!(!others.contains("\"the_report_names"), "the thread that fell is none of the others: {text}");
    }
}

/// A fault in a report (here in what a layer above says) is reported too, and nobody waits for the report it broke off.
#[test]
fn a_fault_in_a_report_holds_up_nobody() {
    if std::env::var_os(TEST_TOGETHER).is_some() {
        return fault_together(|| {
            fault(EXCEPTION_ILLEGAL_INSTRUCTION);
            vec!["all is well above".into()]
        });
    }
    let said = said_by_child("a_fault_in_a_report_holds_up_nobody");
    for (what, times) in [("exception 0x80000003 at ", 1), ("exception 0xc000001d at ", 1), ("  thread ", 1), ("  all is well above", 1)] {
        assert_eq!(said.matches(what).count(), times * THREADS, "{what}: {said}");
    }
    let took = said.lines().rev().find_map(|l| l.strip_prefix("took ")?.strip_suffix(" ms")?.parse::<u32>().ok()).unwrap();
    assert!(took < 1900, "waited for a turn: {said}");
}
