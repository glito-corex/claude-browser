# Architecture de Claude-Nav

## Processus

    Client IA (compatible MCP)
          |  MCP sur stdio
    serveur claude-nav (Rust)          <- reste en vie si Chromium plante
          |  CDP sur WebSocket, 127.0.0.1, port aleatoire
    Chromium officiel (processus separes)

## Organisation

| Dossier    | Paquet       | Modules du cahier des charges     | Etat          |
|------------|--------------|-----------------------------------|---------------|
| `com/`     | nav-com      | cdp, communication                | fait, teste   |
| `browser/` | nav-browser  | browser ; puis tabs, downloads, sessions | processus fait, teste |
| `core/`    | nav-core     | security (permissions), types communs | a faire   |
| `mcp/`     | nav-mcp      | mcp (serveur et outils)           | a faire       |
| `windows/` | nav-windows  | specifique Windows (Job Object, puis interface) | a faire |

`tabs`, `downloads` et `sessions` restent des modules de `nav-browser` : ils
partagent la meme connexion et le meme cycle de vie. Ils pourront devenir des
paquets separes si besoin. Un dossier n'entre dans le workspace que lorsqu'il
contient du code reel. Le nom `core` seul est reserve par Rust, d'ou `nav-core`.

## Choix techniques

- **Moteur : Chrome for Testing, canal Stable.** Distribution officielle de
  Google, versionnee, sans mise a jour automatique. Les builds "Chromium" bruts
  sont des instantanes de developpement, pas des versions stables. Ce sont des
  binaires Google Chrome : verifier leurs conditions avant de les redistribuer
  dans un artefact public.
- **Moteur remplacable** : `BrowserConfig::executable` accepte tout Chromium
  compatible CDP.
- **Client CDP ecrit maison** (`nav-com`) plutot qu'une bibliotheque complete :
  petit, sans code genere, et toutes les methodes CDP restent accessibles.
- **Serveur MCP : SDK Rust officiel `rmcp`** (prevu). Le protocole evolue vite,
  le reimplementer n'apporterait rien.
- **Independance de l'interface** : le serveur MCP lancera Chromium lui-meme,
  avec ou sans fenetre.

## Fonctionnement des composants

### nav-com
Une tache ecrit sur le WebSocket, une autre lit. Chaque appel a un identifiant
et recoit sa reponse par un canal dedie : les appels simultanes sont permis.
Les evenements sont diffuses aux abonnes. A la deconnexion, tous les appels en
attente echouent avec `Disconnected`. Chaque appel a un delai maximal.

### nav-browser
Lance Chromium avec un profil dedie et `--remote-debugging-port=0`, lit le port
dans `DevToolsActivePort`, puis se connecte. Une tache surveille le processus et
distingue un arret demande d'un crash. `shutdown` ferme proprement,
`restart` relance avec la meme configuration (les onglets ne sont pas
restaures).

## Limites connues

- Le port CDP n'a pas d'authentification : un autre programme local peut s'y
  connecter. Piste : `--remote-debugging-pipe`.
- Si le serveur est tue brutalement, Chromium peut rester ouvert. Un Job Object
  Windows (`windows/`) reglera ce point.
- Pas encore de surveillance memoire, ni de gestion du crash d'un seul onglet.
- La reconnexion passe par `restart` ; se reconnecter a un Chromium encore
  vivant n'est pas encore gere.

## Etapes suivantes

1. `browser` : gestion des onglets, navigation, DOM, clics, clavier, captures.
2. `mcp` : serveur et outils au-dessus de ces fonctions.
3. Workflow GitHub Actions Windows.
4. Telechargements, sessions et cookies.
5. Securite, Job Object, surveillance memoire.
