//! Prozesse mit Zeitlimit. Jeder externe Aufruf läuft hierüber.

use anyhow::Context;
use std::ffi::OsString;
use std::io::{Read, Seek};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    WaitForSingleObject,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunResult {
    Exited(i32),
    TimedOut,
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) }.ok();
    }
}

/// Job, der beim Schließen alle enthaltenen Prozesse beendet.
fn kill_on_close_job() -> anyhow::Result<OwnedHandle> {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        let job = OwnedHandle(CreateJobObjectW(None, None)?);
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )?;
        Ok(job)
    }
}

fn resume(pid: u32) -> anyhow::Result<()> {
    unsafe {
        let snapshot = OwnedHandle(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?);
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut next = Thread32First(snapshot.0, &mut entry);
        while next.is_ok() {
            if entry.th32OwnerProcessID == pid {
                let thread = OwnedHandle(OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)?);
                ResumeThread(thread.0);
                return Ok(());
            }
            next = Thread32Next(snapshot.0, &mut entry);
        }
    }
    fail!("Prozess {pid} hat keinen Thread", "process {pid} has no thread")
}

/// Läuft ein Prozess mit einem dieser Namen?
pub fn process_exists(names: &[&str]) -> anyhow::Result<bool> {
    unsafe {
        let snapshot = OwnedHandle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(snapshot.0, &mut entry);
        while next.is_ok() {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                return Ok(true);
            }
            next = Process32NextW(snapshot.0, &mut entry);
        }
    }
    Ok(false)
}

/// Wie `run`, beendet das Programm aber nie: Ein Abbruch mitten im Schreiben der
/// Firmware wäre gefährlicher als langes Warten. Es startet in seinem eigenen Ordner.
pub fn run_uninterrupted(exe: &Path, args: &[OsString], patience: Duration) -> anyhow::Result<RunResult> {
    let mut child = Command::new(exe)
        .args(args)
        .current_dir(exe.parent().with_context(|| t!("Programm ohne Ordner", "program without folder"))?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .with_context(|| t!("{} lässt sich nicht starten", "{} cannot be started", exe.display()))?;
    let millis = patience.as_millis().min(u128::from(u32::MAX - 1)) as u32;
    if unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), millis) } == WAIT_OBJECT_0 {
        Ok(RunResult::Exited(child.wait()?.code().with_context(|| t!("kein Exitcode", "no exit code"))?))
    } else {
        Ok(RunResult::TimedOut)
    }
}

/// Startet ohne Fenster und Ein-/Ausgabe. Bei Zeitüberschreitung wird der ganze
/// Prozessbaum beendet, ebenso Kindprozesse, die nach dem Ende übrig sind.
pub fn run(exe: &Path, args: &[OsString], timeout: Duration) -> anyhow::Result<RunResult> {
    run_to(exe, args, timeout, Stdio::null())
}

/// Wie `run`, liefert zusätzlich die Ausgabe. Sie geht in eine Datei, damit eine volle
/// Pipe das Programm nicht anhalten kann.
pub fn run_with_output(exe: &Path, args: &[OsString], timeout: Duration) -> anyhow::Result<(RunResult, String)> {
    let mut file = tempfile::tempfile()?;
    let result = run_to(exe, args, timeout, file.try_clone()?.into())?;
    file.rewind()?;
    let mut output = Vec::new();
    file.read_to_end(&mut output)?;
    Ok((result, String::from_utf8_lossy(&output).into_owned()))
}

fn run_to(exe: &Path, args: &[OsString], timeout: Duration, stdout: Stdio) -> anyhow::Result<RunResult> {
    let job = kill_on_close_job()?;
    // Angehalten starten, damit kein Kindprozess vor der Job-Zuordnung entsteht.
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0)
        .spawn()
        .with_context(|| t!("{} lässt sich nicht starten", "{} cannot be started", exe.display()))?;
    let handle = HANDLE(child.as_raw_handle());
    let started = unsafe { AssignProcessToJobObject(job.0, handle) }
        .map_err(anyhow::Error::from)
        .and_then(|()| resume(child.id()));
    if let Err(e) = started {
        child.kill().ok();
        return Err(e);
    }
    let millis = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
    if unsafe { WaitForSingleObject(handle, millis) } == WAIT_OBJECT_0 {
        let status = child.wait()?;
        Ok(RunResult::Exited(status.code().with_context(|| t!("kein Exitcode", "no exit code"))?))
    } else {
        unsafe { TerminateJobObject(job.0, 1) }?;
        Ok(RunResult::TimedOut)
    }
}
