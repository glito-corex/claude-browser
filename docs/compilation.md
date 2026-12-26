# Compilation de Claude Browser

Le workflow `build-browser` (lancement manuel) compile Chromium depuis ses
sources sur les runners Windows gratuits de GitHub.

1. 16 jobs enchaines : chacun compile quelques heures puis transmet le dossier
   de build au suivant (limite de 6 h par job). Compter environ une journee.
2. `brand/apply.py` applique le nom, l'icone (`icon/icon.png`) et un dossier de
   profil separe, apres les correctifs amont.
3. `scripts/package.ps1` produit `claude-browser.exe` et lance les tests Rust
   avec ce navigateur.
4. Resultat : l'artefact `claude-browser-windows-x64` (conserve 30 jours).

La base est [ungoogled-chromium-windows](https://github.com/ungoogled-software/ungoogled-chromium-windows)
(BSD-3-Clause), epinglee par son commit dans `brand/generate_workflow.py`. Elle
retire les services Google : pas de synchronisation ni de Safe Browsing.

Limites : quelques pictogrammes vectoriels gardent le logo Chromium ; aucun
programme d'installation (dossier portable) ; binaires non signes ; le serveur
MCP n'est pas encore inclus. La version de Chromium ne se met pas a jour seule.
