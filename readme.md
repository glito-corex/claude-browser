# Claude-Nav

Navigateur autonome pilotable par une IA compatible MCP, ecrit en Rust au-dessus
d'un Chromium officiel.

**En developpement : le serveur MCP n'existe pas encore.** Voir
[docs/architecture.md](docs/architecture.md) et [docs/compilation.md](docs/compilation.md).

## Compiler et tester (Windows)

```powershell
.\scripts\fetch-chromium.ps1
$env:CLAUDE_NAV_CHROME = "$PWD\.chromium\chrome-win64\chrome.exe"
cargo test -- --include-ignored
```

Sans les outils de compilation Microsoft (`link.exe` introuvable), utiliser la
toolchain GNU : `cargo +stable-x86_64-pc-windows-gnu test -- --include-ignored`.
