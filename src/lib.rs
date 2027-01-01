//! drivercli: HP-Treiber finden, laden und mit pnputil installieren.

// Zuerst, damit die Textmakros in allen Modulen gelten.
#[macro_use]
pub mod lang;

pub mod bitlocker;
pub mod cache;
pub mod catalog;
pub mod choose;
pub mod cli;
pub mod components;
pub mod devices;
pub mod firmware;
pub mod history;
pub mod inf;
pub mod install;
pub mod manifest;
pub mod outcome;
pub mod package;
pub mod report;
pub mod runner;
pub mod select;
pub mod service;
pub mod system;
pub mod update;
pub mod wmi;
