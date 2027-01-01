//! Ergebnis je Treiber und Gesamtcode.

use thiserror::Error;

pub const REBOOT_REQUIRED: i32 = 3010;
/// Nur `scan` und `firmware` ohne Schalter: Es gibt Updates.
pub const UPDATES_AVAILABLE: i32 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverResult {
    Installed,
    InstalledRebootRequired,
    /// Kein passendes Gerät, oder der vorhandene Treiber ist besser.
    NotNeeded,
    /// Nicht versucht, mit Grund. Kein Fehler.
    Skipped(String),
    Failed(String),
}

/// Fehler, die den ganzen Lauf beenden.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{}", t!("Kein HP-Gerät (Hersteller: {0})", "Not an HP device (manufacturer: {0})", .0))]
    NotHp(String),
    #[error("{0}")]
    UnknownPlatform(String),
    #[error("{0}")]
    Source(String),
    #[error("{}", t!("drivercli läuft auf diesem Rechner bereits", "drivercli is already running on this computer"))]
    AlreadyRunning,
    #[error("{}", t!("Adminrechte erforderlich", "Administrator rights required"))]
    NotAdmin,
}

impl AppError {
    pub fn exit_code(&self) -> i32 {
        match self {
            AppError::NotHp(_) | AppError::UnknownPlatform(_) => 3,
            AppError::Source(_) => 4,
            AppError::AlreadyRunning => 5,
            AppError::NotAdmin => 6,
        }
    }
}

/// Ein Fehler hat Vorrang vor einem nötigen Neustart.
pub fn overall_exit_code(results: &[DriverResult]) -> i32 {
    if results.iter().any(|r| matches!(r, DriverResult::Failed(_))) {
        1
    } else if results.contains(&DriverResult::InstalledRebootRequired) {
        REBOOT_REQUIRED
    } else {
        0
    }
}
