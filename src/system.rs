//! Rechner erkennen, Adminrechte, Sperre.

use crate::outcome::AppError;
use anyhow::Context;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::ErrorKind;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_OPTION_VOLATILE, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::{HSTRING, PCWSTR};

/// Windows-Version, z. B. `win11-24H2`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsId {
    pub major: u8,
    pub release: String,
}

impl FromStr for OsId {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let fehler = || t!("Ungültige Windows-Version „{s}“, erwartet z. B. win11-24H2", "Invalid Windows version \"{s}\", expected e.g. win11-24H2");
        let klein = s.to_ascii_lowercase();
        let (major, release) = klein.split_once('-').ok_or_else(fehler)?;
        let major = match major {
            "win10" => 10,
            "win11" => 11,
            _ => return Err(fehler()),
        };
        if release.is_empty() || !release.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(fehler());
        }
        Ok(OsId { major, release: release.to_ascii_uppercase() })
    }
}

impl fmt::Display for OsId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "win{}-{}", self.major, self.release)
    }
}

#[derive(Debug, Clone)]
pub struct SystemInfo {
    pub manufacturer: String,
    pub model: String,
    pub platform_id: String,
    pub os: OsId,
}

impl SystemInfo {
    pub fn require_hp(&self) -> Result<(), AppError> {
        let m = self.manufacturer.trim().to_ascii_lowercase();
        if m == "hp" || m.starts_with("hp ") || m.starts_with("hewlett-packard") {
            Ok(())
        } else {
            Err(AppError::NotHp(self.manufacturer.clone()))
        }
    }
}

fn reg_string(key: &str, value: &str) -> anyhow::Result<String> {
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    let mut buf = [0u16; 512];
    let mut size = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &k,
            &v,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .with_context(|| t!("Registrywert {key}\\{value} nicht lesbar", "registry value {key}\\{value} not readable"))?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok(String::from_utf16_lossy(&buf[..len]).trim().to_string())
}

/// Merker, der nur bis zum nächsten Neustart besteht.
pub struct UntilReboot {
    pub root: HKEY,
    pub key: &'static str,
}

/// Ein geschriebenes BIOS-Update wartet auf den Neustart.
pub const BIOS_PENDING: UntilReboot =
    UntilReboot { root: HKEY_LOCAL_MACHINE, key: r"SOFTWARE\drivercli-bios-pending" };

impl UntilReboot {
    pub fn set(&self) -> anyhow::Result<()> {
        let mut handle = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                self.root,
                &HSTRING::from(self.key),
                None,
                None,
                REG_OPTION_VOLATILE,
                KEY_READ,
                None,
                &mut handle,
                None,
            )
            .ok()?;
            RegCloseKey(handle).ok()?;
        }
        Ok(())
    }

    pub fn is_set(&self) -> bool {
        let mut handle = HKEY::default();
        unsafe {
            let found = RegOpenKeyExW(self.root, &HSTRING::from(self.key), None, KEY_READ, &mut handle).is_ok();
            if found {
                RegCloseKey(handle).ok().ok();
            }
            found
        }
    }
}

const BIOS: &str = r"HARDWARE\DESCRIPTION\System\BIOS";

/// Bei HP z. B. `U23 Ver. 02.24.01`
pub fn read_bios_version() -> anyhow::Result<String> {
    reg_string(BIOS, "BIOSVersion")
}

pub fn read_system() -> anyhow::Result<SystemInfo> {
    const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build: u32 = reg_string(NT, "CurrentBuild")?.parse().with_context(|| t!("Buildnummer", "build number"))?;
    let release = reg_string(NT, "DisplayVersion")?;
    if release.is_empty() {
        fail!("Windows-Version nicht erkannt", "Windows version not detected");
    }
    Ok(SystemInfo {
        manufacturer: reg_string(BIOS, "SystemManufacturer")?,
        model: reg_string(BIOS, "SystemProductName")?,
        platform_id: reg_string(BIOS, "BaseBoardProduct")?,
        os: OsId { major: if build >= 22000 { 11 } else { 10 }, release: release.to_ascii_uppercase() },
    })
}

pub fn require_admin() -> Result<(), AppError> {
    if unsafe { IsUserAnAdmin() }.as_bool() { Ok(()) } else { Err(AppError::NotAdmin) }
}

/// Hält einen benannten Mutex, bis der Wert verworfen wird.
#[derive(Debug)]
pub struct RunLock(HANDLE);

impl RunLock {
    pub fn acquire(name: &str) -> Result<RunLock, AppError> {
        let n = HSTRING::from(name);
        // Kein Zugriff auf einen vorhandenen Mutex heißt: Ein anderes Konto hält ihn.
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(n.as_ptr())) }
            .map_err(|_| AppError::AlreadyRunning)?;
        let wait = unsafe { WaitForSingleObject(handle, 0) };
        if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
            Ok(RunLock(handle))
        } else {
            unsafe { CloseHandle(handle) }.ok();
            Err(AppError::AlreadyRunning)
        }
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0).ok();
            CloseHandle(self.0).ok();
        }
    }
}

fn known_dir(get: impl Fn(&mut [u16]) -> u32) -> anyhow::Result<PathBuf> {
    let mut buf = [0u16; 260];
    let len = get(&mut buf) as usize;
    if len == 0 || len > buf.len() {
        fail!("Windows-Ordner nicht ermittelbar", "Windows folder not found");
    }
    Ok(std::ffi::OsString::from_wide(&buf[..len]).into())
}

// Bewusst nicht über Umgebungsvariablen, die ein Benutzer ändern kann.
pub fn system_dir() -> anyhow::Result<PathBuf> {
    known_dir(|b| unsafe { GetSystemDirectoryW(Some(b)) })
}

pub fn windows_dir() -> anyhow::Result<PathBuf> {
    known_dir(|b| unsafe { GetSystemWindowsDirectoryW(Some(b)) })
}

const WORK_PREFIX: &str = "drivercli-";
const WORK_LOCK: &str = ".lock";

/// Scheitert, solange ein anderer Prozess die Datei hält.
fn open_exclusive(file: &Path, create: bool) -> std::io::Result<File> {
    OpenOptions::new().write(true).create_new(create).share_mode(0).open(file)
}

/// Direkt nach der Installation hält Windows Dateien mitunter noch kurz fest.
fn remove_dir_patiently(dir: &Path) -> std::io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::remove_dir_all(dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) if attempt < 5 => {
                std::thread::sleep(Duration::from_secs(1));
                attempt += 1;
            }
            result => return result,
        }
    }
}

/// Löscht Arbeitsordner abgebrochener Läufe und liefert ihre Anzahl. Ordner ohne
/// Sperrdatei müssen älter als `min_age` sein, sie könnten gerade erst entstehen.
pub fn remove_leftovers(dir: &Path, min_age: Duration) -> usize {
    let mut removed = 0;
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(WORK_PREFIX);
        // Verknüpfungen sind hier keine Ordner und bleiben unberührt.
        if !ours || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let unused = match open_exclusive(&entry.path().join(WORK_LOCK), false) {
            Ok(_) => true,
            Err(e) if e.kind() == ErrorKind::NotFound => entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age >= min_age)),
            Err(_) => false,
        };
        if unused && fs::remove_dir_all(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Arbeitsordner, der am Ende gelöscht wird. Mit Adminrechten können ihn nur
/// Administratoren und SYSTEM ändern.
pub struct WorkDir {
    path: PathBuf,
    /// Zeigt anderen Läufen, dass der Ordner benutzt wird.
    lock: Option<File>,
}

impl WorkDir {
    pub fn create() -> anyhow::Result<WorkDir> {
        let path = Self::create_dir()?;
        let lock = open_exclusive(&path.join(WORK_LOCK), true);
        let mut dir = WorkDir { path, lock: None };
        dir.lock = Some(lock?);
        Ok(dir)
    }

    fn create_dir() -> anyhow::Result<PathBuf> {
        if require_admin().is_err() {
            return Ok(tempfile::Builder::new().prefix(WORK_PREFIX).tempdir()?.keep());
        }
        let random = RandomState::new().hash_one(std::process::id()) as u32;
        let path = windows_dir()?.join("Temp").join(format!("drivercli-{random:08x}"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let sddl = HSTRING::from("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, 1, &mut descriptor, None)?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            // Scheitert, falls der Ordner schon existiert.
            let created = CreateDirectoryW(&HSTRING::from(path.as_os_str()), Some(&attributes));
            LocalFree(Some(HLOCAL(descriptor.0)));
            created.with_context(|| t!("{} nicht anlegbar", "{} cannot be created", path.display()))?;
        }
        Ok(path)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn remove(mut self) -> std::io::Result<()> {
        self.lock = None;
        remove_dir_patiently(&self.path)
    }

    /// Lässt den Ordner stehen, weil ihn noch ein Programm braucht.
    pub fn keep(mut self) {
        self.lock = None;
        fs::remove_file(self.path.join(WORK_LOCK)).ok();
        std::mem::forget(self);
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        self.lock = None;
        fs::remove_dir_all(&self.path).ok();
    }
}
