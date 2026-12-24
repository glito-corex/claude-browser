//! Communication avec Chromium via le Chrome DevTools Protocol (CDP).
//!
//! Une seule connexion WebSocket vers le point d'entrée "browser". Les onglets
//! sont adressés par leur `sessionId` (mode "flat" de `Target.attachToTarget`),
//! ce qui permet de piloter plusieurs cibles sur la même connexion.

mod client;

pub use client::{CdpClient, CdpError, CdpEvent, DEFAULT_TIMEOUT};
