//! Pakete laden, prüfen, entpacken.

use crate::catalog::CatalogPackage;
use crate::runner::{RunResult, run};
use anyhow::{Context, anyhow};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use thiserror::Error;
use ureq::ResponseExt;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::PCWSTR;

pub const EXTRACT_TIMEOUT: Duration = Duration::from_secs(600);
const ATTEMPTS: u32 = 3;
/// SoftPaqs melden erfolgreiches Entpacken mit diesem Code.
const SOFTPAQ_EXTRACTED: i32 = 1168;

#[derive(Debug, Error)]
pub enum HttpError {
    #[error("{}", t!("nicht gefunden", "not found"))]
    NotFound,
    #[error("{0:#}")]
    Other(#[from] anyhow::Error),
}

/// Nutzt die Zertifikate von Windows, damit Firmen-Proxys mit eigener CA funktionieren.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
});

/// Mindestens fünf Minuten, bei großen Dateien so viel, wie 250 kB/s brauchen.
fn body_timeout(size: u64, deadline: Option<Instant>) -> Duration {
    let limit = Duration::from_secs((size / 250_000).max(300));
    deadline.map_or(limit, |d| limit.min(d.saturating_duration_since(Instant::now())))
}

pub fn expired(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|d| Instant::now() >= d)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

fn copy_hashed(mut from: impl Read, mut to: impl Write) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            to.flush()?;
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buf[..n]);
        to.write_all(&buf[..n])?;
    }
}

pub fn sha256_text(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub fn sha256_file(file: &Path) -> anyhow::Result<String> {
    let f = File::open(file).with_context(|| t!("{} nicht lesbar", "{} not readable", file.display()))?;
    Ok(copy_hashed(f, std::io::sink())?)
}

fn get_once(url: &str, file: &Path, size: u64, deadline: Option<Instant>) -> Result<String, HttpError> {
    let limit = body_timeout(size, deadline);
    let request = AGENT.get(url).config().timeout_recv_body(Some(limit)).build();
    let mut response = request.call().map_err(|e| anyhow!("{url}: {e}"))?;
    match response.status().as_u16() {
        200 => {}
        // So antwortet der HP-Dienst bei unbekannten Modellen.
        204 | 404 => return Err(HttpError::NotFound),
        code => return Err(anyhow!("{url}: HTTP {code}").into()),
    }
    let target = File::create(file).with_context(|| t!("{} nicht beschreibbar", "{} not writable", file.display()))?;
    copy_hashed(response.body_mut().as_reader(), target)
        .map_err(|e| error!("{url}: Übertragung abgebrochen: {e}", "{url}: transfer aborted: {e}").into())
}

/// Adresse nach allen Weiterleitungen
pub fn final_url(url: &str) -> anyhow::Result<String> {
    let response = AGENT.get(url).call().map_err(|e| anyhow!("{url}: {e}"))?;
    match response.status().as_u16() {
        200 => Ok(response.get_uri().to_string()),
        code => Err(anyhow!("{url}: HTTP {code}")),
    }
}

/// Antwortet der Server, auch mit einem Fehlercode? Nutzt denselben Weg wie der Download,
/// also auch einen Proxy.
pub fn reachable(url: &str) -> bool {
    AGENT.head(url).call().is_ok()
}

/// Lädt mit drei Versuchen und liefert die SHA-256-Summe.
pub fn get_to_file(
    url: &str,
    file: &Path,
    size: u64,
    deadline: Option<Instant>,
) -> Result<String, HttpError> {
    let mut attempt = 1;
    loop {
        match get_once(url, file, size, deadline) {
            Err(HttpError::Other(_)) if attempt < ATTEMPTS && !expired(deadline) => {
                std::thread::sleep(Duration::from_secs(u64::from(attempt)));
                attempt += 1;
            }
            result => return result,
        }
    }
}

/// Lädt nach `<dir>\<id>.exe`. Unter diesem Namen liegt nur eine geprüfte Datei.
pub fn download(pkg: &CatalogPackage, dir: &Path, deadline: Option<Instant>) -> anyhow::Result<PathBuf> {
    let expected = pkg.sha256.as_deref().with_context(|| t!("Prüfsumme fehlt im Katalog", "checksum missing in the catalog"))?;
    let target = dir.join(format!("{}.exe", pkg.id));
    if target.exists() && sha256_file(&target)? == expected {
        return Ok(target);
    }
    let part = dir.join(format!("{}.part", pkg.id));
    let sum = get_to_file(&pkg.url, &part, pkg.size, deadline).map_err(anyhow::Error::from);
    let result = sum.and_then(|sum| {
        if sum != expected {
            fail!("Prüfsumme stimmt nicht", "checksum mismatch");
        }
        std::fs::rename(&part, &target)?;
        Ok(target)
    });
    if result.is_err() {
        std::fs::remove_file(&part).ok();
    }
    result
}

/// Gültige Authenticode-Signatur und Organisation HP.
pub fn verify_hp_signature(file: &Path) -> anyhow::Result<()> {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        // Sperrlisten brauchen Internet, das fehlt Clients mit --source womöglich.
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    data.Anonymous.pFile = &raw mut info;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let window = HWND(-1isize as *mut _);
    let (status, organisation) = unsafe {
        let status = WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        let organisation = if status == 0 { signer_organisation(&data) } else { None };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        (status, organisation)
    };
    if status != 0 {
        fail!("{}: Signatur ungültig (0x{status:08X})", "{}: invalid signature (0x{status:08X})", file.display());
    }
    match organisation.as_deref() {
        Some("HP Inc." | "Hewlett-Packard" | "Hewlett-Packard Company") => Ok(()),
        other => fail!("{}: nicht von HP signiert ({})", "{}: not signed by HP ({})", file.display(), other.unwrap_or("?")),
    }
}

/// Setzt eine erfolgreiche Prüfung mit offenem Zustand voraus.
unsafe fn signer_organisation(data: &WINTRUST_DATA) -> Option<String> {
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() || (*signer).csCertChain == 0 {
            return None;
        }
        let cert = (*(*signer).pasCertChain).pCert;
        let mut name = [0u16; 256];
        let oid = c"2.5.4.10"; // Organisation
        let len =
            CertGetNameStringW(cert, CERT_NAME_ATTR_TYPE, 0, Some(oid.as_ptr().cast()), Some(&mut name));
        (len > 1).then(|| String::from_utf16_lossy(&name[..len as usize - 1]))
    }
}

/// Entpackt in einen neuen Ordner. Das HP-Setup startet dabei nicht.
pub fn extract(softpaq: &Path, dest: &Path, timeout: Duration) -> anyhow::Result<()> {
    std::fs::create_dir_all(dest)?;
    let args = ["/s".into(), "/e".into(), "/f".into(), dest.as_os_str().to_owned()];
    match run(softpaq, &args, timeout)? {
        RunResult::TimedOut => fail!("Entpacken nach {} s abgebrochen", "extraction aborted after {} s", timeout.as_secs()),
        RunResult::Exited(0 | SOFTPAQ_EXTRACTED) => {}
        RunResult::Exited(code) => fail!("Entpacken fehlgeschlagen (Code {code})", "extraction failed (code {code})"),
    }
    if std::fs::read_dir(dest)?.next().is_none() {
        fail!("Entpacken ergab keine Dateien", "extraction produced no files");
    }
    Ok(())
}
