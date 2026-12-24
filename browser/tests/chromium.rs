//! Tests avec un vrai Chromium. Ignorés par défaut ; pour les lancer :
//! `$env:CLAUDE_NAV_CHROME = "...\chrome.exe"; cargo test -- --ignored`

use std::path::PathBuf;
use std::time::Duration;

use nav_browser::{Browser, BrowserConfig, BrowserError};
use nav_com::{CdpClient, CdpError};
use serde_json::{Value, json};
use tokio::time::timeout;

struct Profile(PathBuf);

impl Profile {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("claude-nav-{name}-{}", std::process::id()));
        Self(dir)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        // Chromium peut relâcher ses fichiers avec un léger retard.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn config(profile: &Profile) -> BrowserConfig {
    let exe = std::env::var_os("CLAUDE_NAV_CHROME").expect("CLAUDE_NAV_CHROME non défini");
    let mut config = BrowserConfig::new(exe, &profile.0);
    config.headless = true;
    config
}

/// Ouvre un onglet et retourne sa session CDP.
async fn open_tab(cdp: &CdpClient) -> String {
    let target = cdp
        .call(None, "Target.createTarget", json!({"url": "about:blank"}))
        .await
        .unwrap();
    let attached = cdp
        .call(
            None,
            "Target.attachToTarget",
            json!({"targetId": target["targetId"], "flatten": true}),
        )
        .await
        .unwrap();
    attached["sessionId"].as_str().unwrap().to_owned()
}

async fn eval(cdp: &CdpClient, session: &str, expression: &str) -> Value {
    let reply = cdp
        .call(
            Some(session),
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true}),
        )
        .await
        .unwrap();
    reply["result"]["value"].clone()
}

#[tokio::test]
#[ignore = "nécessite Chromium"]
async fn navigates_reads_dom_and_captures() {
    let profile = Profile::new("nav");
    let browser = Browser::launch(config(&profile)).await.unwrap();
    let cdp = browser.cdp();
    let session = open_tab(cdp).await;

    let mut events = cdp.subscribe().unwrap();
    cdp.call(Some(&session), "Page.enable", json!({}))
        .await
        .unwrap();
    let url = "data:text/html,<title>nav</title><h1 id=t>bonjour</h1>";
    cdp.call(Some(&session), "Page.navigate", json!({"url": url}))
        .await
        .unwrap();
    timeout(Duration::from_secs(10), async {
        loop {
            let event = events.recv().await.unwrap();
            if event.method == "Page.loadEventFired" {
                break;
            }
        }
    })
    .await
    .expect("page non chargée");

    let (title, text) = tokio::join!(
        eval(cdp, &session, "document.title"),
        eval(cdp, &session, "document.querySelector('#t').textContent"),
    );
    assert_eq!(title, "nav");
    assert_eq!(text, "bonjour");

    let shot = cdp
        .call(Some(&session), "Page.captureScreenshot", json!({}))
        .await
        .unwrap();
    // Signature PNG encodée en base64.
    assert!(shot["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));

    assert!(browser.shutdown().await.requested);
    timeout(Duration::from_secs(5), cdp.closed()).await.unwrap();
}

#[tokio::test]
#[ignore = "nécessite Chromium"]
async fn detects_crash_and_can_relaunch() {
    let profile = Profile::new("crash");
    let browser = Browser::launch(config(&profile)).await.unwrap();
    assert!(browser.exit_info().is_none());

    // Arrêt extérieur au programme, comme un crash.
    let pid = browser.pid().unwrap().to_string();
    let status = if cfg!(windows) {
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid])
            .output()
    } else {
        std::process::Command::new("kill")
            .args(["-9", &pid])
            .output()
    };
    assert!(status.unwrap().status.success());

    let info = timeout(Duration::from_secs(10), browser.exited())
        .await
        .expect("crash non détecté");
    assert!(!info.requested);
    timeout(Duration::from_secs(10), browser.cdp().closed())
        .await
        .expect("déconnexion non détectée");
    let after = browser
        .cdp()
        .call(None, "Browser.getVersion", json!({}))
        .await;
    assert!(matches!(after, Err(CdpError::Disconnected)));

    let browser = browser.restart().await.unwrap();
    let version = browser
        .cdp()
        .call(None, "Browser.getVersion", json!({}))
        .await
        .unwrap();
    println!("{}", version["product"]);
    browser.shutdown().await;
}

#[tokio::test]
async fn missing_executable_is_an_error() {
    let profile = Profile::new("missing");
    let result = Browser::launch(BrowserConfig::new("inexistant.exe", &profile.0)).await;
    assert!(matches!(result, Err(BrowserError::Spawn(_))));
}
