//! Lancement et surveillance du processus Chromium.
//!
//! Chromium tourne dans un processus séparé : son crash est observé ici et
//! signalé à l'appelant, sans entraîner celui du programme hôte.

mod process;

pub use process::{Browser, BrowserConfig, BrowserError, ExitInfo};
