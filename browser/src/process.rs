use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use nav_com::{CdpClient, CdpError};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, timeout};

/// Fichier écrit par Chromium dans son profil : port puis chemin WebSocket.
const PORT_FILE: &str = "DevToolsActivePort";
const CLOSE_GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct BrowserConfig {
    pub executable: PathBuf,
    /// Profil dédié (cookies, sessions). Un seul navigateur par profil.
    pub user_data_dir: PathBuf,
    pub headless: bool,
    /// Ajoutés tels quels à la ligne de commande de Chromium.
    pub extra_args: Vec<String>,
    pub startup_timeout: Duration,
}

impl BrowserConfig {
    pub fn new(executable: impl Into<PathBuf>, user_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            user_data_dir: user_data_dir.into(),
            headless: false,
            extra_args: Vec::new(),
            startup_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
    #[error("impossible de lancer Chromium : {0}")]
    Spawn(#[source] std::io::Error),
    #[error("profil inutilisable : {0}")]
    Profile(#[source] std::io::Error),
    #[error("Chromium s'est arrêté au démarrage ({0}) ; profil déjà utilisé ?")]
    ExitedEarly(ExitStatus),
    #[error("Chromium n'a pas ouvert son port de contrôle à temps")]
    StartupTimeout,
    #[error(transparent)]
    Cdp(#[from] CdpError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitInfo {
    /// `None` si le système n'a pas fourni de code.
    pub code: Option<i32>,
    /// `true` si l'arrêt a été demandé par `shutdown` ou `kill`.
    pub requested: bool,
}

/// Un Chromium en cours d'exécution et sa connexion CDP.
pub struct Browser {
    config: BrowserConfig,
    cdp: CdpClient,
    pid: Option<u32>,
    kill: mpsc::Sender<()>,
    exit: watch::Receiver<Option<ExitInfo>>,
}

impl Browser {
    pub async fn launch(config: BrowserConfig) -> Result<Self, BrowserError> {
        std::fs::create_dir_all(&config.user_data_dir).map_err(BrowserError::Profile)?;
        // Un fichier laissé par un arrêt brutal désignerait un port mort.
        match std::fs::remove_file(config.user_data_dir.join(PORT_FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(BrowserError::Profile(e));
            }
            _ => {}
        }

        let mut command = Command::new(&config.executable);
        let mut profile = std::ffi::OsString::from("--user-data-dir=");
        profile.push(std::path::absolute(&config.user_data_dir).map_err(BrowserError::Profile)?);
        command
            .arg(profile)
            // Port aléatoire, à l'écoute sur la boucle locale uniquement.
            .arg("--remote-debugging-port=0")
            .arg("--no-first-run")
            .arg("--no-default-browser-check");
        if config.headless {
            command.arg("--headless=new");
        }
        command
            .args(&config.extra_args)
            // stdout est réservé au protocole MCP : Chromium ne doit rien y écrire.
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = command.spawn().map_err(BrowserError::Spawn)?;
        let url =
            wait_for_endpoint(&mut child, &config.user_data_dir, config.startup_timeout).await?;
        let cdp = CdpClient::connect(&url).await?;

        let pid = child.id();
        let (kill, kill_rx) = mpsc::channel(1);
        let (exit_tx, exit) = watch::channel(None);
        tokio::spawn(supervise(child, kill_rx, exit_tx));

        Ok(Self {
            config,
            cdp,
            pid,
            kill,
            exit,
        })
    }

    pub fn cdp(&self) -> &CdpClient {
        &self.cdp
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// `None` tant que le processus tourne.
    pub fn exit_info(&self) -> Option<ExitInfo> {
        *self.exit.borrow()
    }

    /// Se termine quand le processus Chromium s'arrête, quelle qu'en soit la cause.
    pub async fn exited(&self) -> ExitInfo {
        let mut rx = self.exit.clone();
        match rx.wait_for(Option::is_some).await {
            Ok(info) => info.expect("vérifié par wait_for"),
            // La tâche de surveillance a disparu (arrêt du runtime).
            Err(_) => ExitInfo {
                code: None,
                requested: false,
            },
        }
    }

    /// Arrêt immédiat du processus principal.
    pub async fn kill(&self) -> ExitInfo {
        let _ = self.kill.try_send(());
        self.exited().await
    }

    /// Fermeture propre (cookies écrits sur disque), puis arrêt forcé si besoin.
    pub async fn shutdown(&self) -> ExitInfo {
        if let Some(info) = self.exit_info() {
            return info;
        }
        // La connexion peut tomber avant la réponse : l'erreur est attendue.
        let close =
            self.cdp
                .call_with_timeout(None, "Browser.close", Default::default(), CLOSE_GRACE);
        let accepted = !matches!(close.await, Err(CdpError::Protocol { .. }));
        if accepted && let Ok(info) = timeout(CLOSE_GRACE, self.exited()).await {
            return ExitInfo {
                requested: true,
                ..info
            };
        }
        self.kill().await
    }

    /// Arrête ce navigateur et en relance un avec la même configuration.
    pub async fn restart(self) -> Result<Self, BrowserError> {
        self.shutdown().await;
        Self::launch(self.config.clone()).await
    }
}

async fn supervise(
    mut child: Child,
    mut kill: mpsc::Receiver<()>,
    exit: watch::Sender<Option<ExitInfo>>,
) {
    let (status, requested) = tokio::select! {
        status = child.wait() => (status, false),
        // `None` : le `Browser` a été détruit, on ne laisse pas d'orphelin.
        _ = kill.recv() => {
            let _ = child.start_kill();
            (child.wait().await, true)
        }
    };
    exit.send_replace(Some(ExitInfo {
        code: status.ok().and_then(|s| s.code()),
        requested,
    }));
}

async fn wait_for_endpoint(
    child: &mut Child,
    profile: &Path,
    limit: Duration,
) -> Result<String, BrowserError> {
    let file = profile.join(PORT_FILE);
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(content) = std::fs::read_to_string(&file)
            && let Some(url) = parse_endpoint(&content)
        {
            return Ok(url);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(BrowserError::ExitedEarly(status));
        }
        if Instant::now() >= deadline {
            return Err(BrowserError::StartupTimeout);
        }
        sleep(Duration::from_millis(50)).await;
    }
}

/// Retourne `None` tant que le fichier est incomplet.
fn parse_endpoint(content: &str) -> Option<String> {
    let mut lines = content.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim();
    path.starts_with("/devtools/browser/")
        .then(|| format!("ws://127.0.0.1:{port}{path}"))
}

#[cfg(test)]
mod tests {
    use super::parse_endpoint;

    #[test]
    fn parses_complete_port_file_only() {
        assert_eq!(
            parse_endpoint("9222\n/devtools/browser/abc"),
            Some("ws://127.0.0.1:9222/devtools/browser/abc".to_owned())
        );
        assert_eq!(parse_endpoint(""), None);
        assert_eq!(parse_endpoint("9222\n"), None);
        assert_eq!(parse_endpoint("9222\n/devtools/br"), None);
    }
}
