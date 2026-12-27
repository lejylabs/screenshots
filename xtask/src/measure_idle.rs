//! Exploratory idle resource probe for the release build (`cargo xtask measure-idle`).
//! It owns only the process it starts and never force-kills it.
use anyhow::{Context, Result, bail, ensure};
use screenshots_install::sha_bytes;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, INVALID_HANDLE_VALUE, LPARAM},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX},
        Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        Threading::{CREATE_NO_WINDOW, GetProcessHandleCount, GetProcessTimes},
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_HIDE,
        ShowWindowAsync, WM_CLOSE,
    },
};

const USAGE: &str =
    "usage: cargo xtask measure-idle [--seconds 10..600] [--mode normal|empty|headless|resident|resident-after-ui]";

struct Options {
    seconds: u64,
    mode: String,
}

fn parse(args: &[String]) -> Result<Options> {
    let mut options = Options { seconds: 30, mode: "normal".into() };
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let value = args.next().context(USAGE)?;
        match name.as_str() {
            "--seconds" => options.seconds = value.parse().context(USAGE)?,
            "--mode" => options.mode = value.clone(),
            _ => bail!(USAGE),
        }
    }
    ensure!((10..=600).contains(&options.seconds), USAGE);
    ensure!(
        ["normal", "empty", "headless", "resident", "resident-after-ui"].contains(&options.mode.as_str()),
        USAGE
    );
    Ok(options)
}

/// Visit running processes as (id, executable name, thread count).
fn processes(mut visit: impl FnMut(u32, &str, u32)) -> Result<()> {
    // SAFETY: the snapshot is checked and closed; the entry is plain data with its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(snapshot != INVALID_HANDLE_VALUE, "Process list is unavailable");
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            visit(entry.th32ProcessID, &String::from_utf16_lossy(&entry.szExeFile[..end]), entry.cntThreads);
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    Ok(())
}

struct Search {
    process: u32,
    found: HWND,
}

unsafe extern "system" fn match_window(window: HWND, data: LPARAM) -> i32 {
    // SAFETY: `data` is the exclusive Search borrowed for the duration of EnumWindows.
    unsafe {
        let search = &mut *(data as *mut Search);
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner != search.process {
            return 1;
        }
        let mut title = [0u16; 256];
        let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&title[..length]).starts_with("screenshots") {
            search.found = window;
            return 0;
        }
    }
    1
}

fn find_control(process: u32) -> Option<HWND> {
    let mut search = Search { process, found: std::ptr::null_mut() };
    // SAFETY: the callback only uses `search` while this call is running.
    unsafe { EnumWindows(Some(match_window), &raw mut search as LPARAM) };
    (!search.found.is_null()).then_some(search.found)
}

fn visible(window: HWND) -> bool {
    // SAFETY: a stale handle is allowed and reports false.
    unsafe { IsWindowVisible(window) != 0 }
}

fn close(window: HWND) -> bool {
    // SAFETY: posts a plain WM_CLOSE without pointers.
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) != 0 }
}

fn cpu_seconds(child: &Child) -> Result<f64> {
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: owned process handle and four writable FILETIMEs.
    let ok = unsafe { GetProcessTimes(child.as_raw_handle(), &mut created, &mut exited, &mut kernel, &mut user) };
    ensure!(ok != 0, "Process times are unavailable");
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Ok((ticks(kernel) + ticks(user)) as f64 / 1e7)
}

fn sample(child: &Child, elapsed: f64) -> Result<Value> {
    // SAFETY: plain data; `cb` tells the system the size of the extended structure.
    let mut memory: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    memory.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let size = memory.cb;
    let mut handles = 0;
    // SAFETY: owned process handle and correctly sized writable outputs.
    let ok = unsafe {
        GetProcessMemoryInfo(child.as_raw_handle(), (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(), size) != 0
            && GetProcessHandleCount(child.as_raw_handle(), &mut handles) != 0
    };
    ensure!(ok, "Process counters are unavailable");
    let mut threads = 0;
    processes(|id, _, count| {
        if id == child.id() {
            threads = count;
        }
    })?;
    Ok(json!({
        "elapsedSeconds": elapsed, "threads": threads, "handles": handles,
        "privateBytes": memory.PrivateUsage, "workingSetBytes": memory.WorkingSetSize,
        "cpuSeconds": cpu_seconds(child)?,
    }))
}

fn registry(key: &str, value: &str) -> Option<String> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 256];
    let mut bytes = size_of_val(&buffer) as u32;
    // SAFETY: terminated names and a writable buffer with its exact byte size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (status == 0)
        .then(|| String::from_utf16_lossy(&buffer[..bytes as usize / 2]).trim_end_matches('\0').trim().to_owned())
}

fn git(workspace: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new("git").arg("-C").arg(workspace).args(args).output()?;
    ensure!(result.status.success(), "git {args:?} failed");
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

fn wait_exit(child: &mut Child, limit: Duration) -> Result<bool> {
    let deadline = Instant::now() + limit;
    while child.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            return Ok(false);
        }
        sleep(Duration::from_millis(50));
    }
    Ok(true)
}

fn measure(child: &mut Child, window: &mut Option<HWND>, options: &Options) -> Result<Value> {
    let windowed = !matches!(options.mode.as_str(), "headless" | "resident");
    if windowed {
        let startup = Instant::now();
        let control = loop {
            ensure!(
                child.try_wait()?.is_none() && startup.elapsed() < Duration::from_secs(15),
                "Release app did not open its control window."
            );
            if let Some(found) = find_control(child.id()) {
                break found;
            }
            sleep(Duration::from_millis(50));
        };
        *window = Some(control);
        sleep(Duration::from_secs(1));
        if options.mode == "resident-after-ui" {
            ensure!(close(control), "Could not close resident control window.");
        } else {
            // SAFETY: asynchronous request on the owned process's window; no pointers.
            ensure!(unsafe { ShowWindowAsync(control, SW_HIDE) } != 0, "Could not request hidden control window.");
        }
    }
    sleep(Duration::from_secs(5));
    ensure!(!window.is_some_and(visible), "Control window is still visible.");
    let before = cpu_seconds(child)?;
    let timer = Instant::now();
    let mut samples = Vec::new();
    for _ in 0..options.seconds {
        sleep(Duration::from_secs(1));
        ensure!(child.try_wait()?.is_none(), "App exited during measurement.");
        ensure!(!window.is_some_and(visible), "Control window became visible; run invalid.");
        samples.push(sample(child, timer.elapsed().as_secs_f64())?);
    }
    let elapsed = timer.elapsed().as_secs_f64();
    let cpu = cpu_seconds(child)? - before;
    let max = |name: &str| samples.iter().filter_map(|sample| sample[name].as_u64()).max();
    Ok(json!({
        "warmupSeconds": 5, "visibleSettleSeconds": u8::from(windowed),
        "durationSeconds": elapsed, "cpuSeconds": cpu, "cpuPercentOneLogicalCore": 100.0 * cpu / elapsed,
        "privateBytesMax": max("privateBytes"), "workingSetBytesMax": max("workingSetBytes"),
        "threadsMax": max("threads"), "handlesMax": max("handles"), "samples": samples,
    }))
}

pub fn main(args: &[String]) -> Result<()> {
    let options = parse(args)?;
    let mode = options.mode.as_str();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().context("Workspace is missing")?;
    let binary = workspace.join("target/release/screenshots.exe");
    ensure!(binary.is_file(), "Build cargo build --release -p screenshots first.");
    let mut running = false;
    processes(|_, name, _| running |= name.eq_ignore_ascii_case("screenshots.exe"))?;
    ensure!(!running, "Close the running screenshots instance first.");
    let output = workspace.join("target/performance");
    fs::create_dir_all(&output)?;

    let deadline = options.seconds + 15;
    let mut command = Command::new(&binary);
    match mode {
        "empty" | "headless" => {
            command.arg(format!("--resource-probe={mode}")).arg(format!("--probe-seconds={deadline}"))
        }
        "resident" => command.arg("--tray").arg(format!("--exit-after={deadline}")),
        _ => command.arg("--show").arg(format!("--exit-after={deadline}")),
    };
    let mut child = command
        .current_dir(workspace)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(File::create(output.join(format!("idle-{mode}.stdout.log")))?)
        .stderr(File::create(output.join(format!("idle-{mode}.stderr.log")))?)
        .spawn()?;
    let mut window = None;
    let measured = measure(&mut child, &mut window, &options);
    if matches!(mode, "headless" | "resident" | "resident-after-ui")
        && !wait_exit(&mut child, Duration::from_secs(20))?
    {
        eprintln!("warning: probe did not exit on its deadline");
    }
    if child.try_wait()?.is_none()
        && let Some(window) = window
    {
        close(window);
        if !wait_exit(&mut child, Duration::from_secs(10))? {
            eprintln!("warning: measured process did not quit; close it manually. It was not force-killed.");
        }
    }

    let mut report = measured?;
    let fields = json!({
        "capturedAtUtc": jiff::Timestamp::now().to_string(),
        "scenario": format!("release resource probe: {mode}"),
        "executableSha256": sha_bytes(&fs::read(&binary)?).to_uppercase(),
        "logicalProcessors": std::thread::available_parallelism()?.get(),
        "cpuModel": registry(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString"),
        "osBuild": registry(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber"),
        "sourceCommit": git(workspace, &["rev-parse", "HEAD"])?,
        "sourceDirty": !git(workspace, &["status", "--porcelain"])?.is_empty(),
        "limitations": "Single development-PC run; not reference-hardware acceptance. No GPU memory, wakeup, energy, cold-launch or post-capture measurement.",
    });
    if let (Some(report), Value::Object(fields)) = (report.as_object_mut(), fields) {
        report.extend(fields);
    }
    fs::write(output.join(format!("idle-{mode}.json")), serde_json::to_vec_pretty(&report)?)?;
    for name in ["durationSeconds", "cpuPercentOneLogicalCore", "privateBytesMax", "workingSetBytesMax"] {
        println!("{name}: {}", report[name]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_bounded() {
        let args = |values: &[&str]| values.iter().map(|value| (*value).to_owned()).collect::<Vec<_>>();
        let options = parse(&args(&["--seconds", "300", "--mode", "resident"])).unwrap();
        assert_eq!((options.seconds, options.mode.as_str()), (300, "resident"));
        assert_eq!(parse(&[]).unwrap().seconds, 30);
        for bad in [&["--seconds", "9"][..], &["--seconds", "601"], &["--mode", "other"], &["--seconds"], &["x", "y"]] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn child_counters_are_plausible() {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "measure_idle::tests::counter_child", "--ignored"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let value = sample(&child, 1.0);
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        let value = value.unwrap();
        for name in ["threads", "handles", "privateBytes", "workingSetBytes"] {
            assert!(value[name].as_u64().unwrap() > 0, "{name}");
        }
    }

    #[test]
    #[ignore = "child process of child_counters_are_plausible"]
    fn counter_child() {
        std::io::stdin().read_line(&mut String::new()).unwrap();
    }
}
