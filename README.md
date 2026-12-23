# SkyDrop

Envoie des fichiers et des dossiers entre un Mac (Apple Silicon) et un PC Windows, en direct sur le réseau local. Pas de compte, pas de cloud.

## Installer sans rien compiler

À chaque envoi de code, GitHub prépare l'installateur Windows : onglet **Actions** → dernière exécution réussie → **Artifacts** en bas de page → `SkyDrop-Windows`. Pour obtenir aussi la version Mac : **Actions** → **Compiler** → **Run workflow**.

L'app n'est pas signée par un certificat payant. Au premier lancement d'une version téléchargée :

- **Mac** : si macOS la bloque, ouvre Réglages Système → Confidentialité et sécurité → « Ouvrir quand même ».
- **Windows** : dans l'écran bleu SmartScreen, clique sur « Informations complémentaires » → « Exécuter quand même ».

## Compiler sur le Mac

Une seule fois :

1. Outils Apple : `xcode-select --install`
2. Rust : <https://rustup.rs>
3. Node.js (version LTS) : <https://nodejs.org>

Puis, dans le dossier du projet :

```bash
npm install
npm run app:build -- --bundles app
```

L'app est dans `target/release/bundle/macos/SkyDrop.app`. Glisse-la dans Applications.

## Compiler sur le PC Windows

Une seule fois :

1. [Outils de build Visual Studio](https://visualstudio.microsoft.com/fr/visual-cpp-build-tools/), en cochant « Développement Desktop en C++ »
2. Rust : <https://rustup.rs>
3. Node.js (version LTS) : <https://nodejs.org>
4. Git : <https://git-scm.com>

Puis, dans le dossier du projet :

```powershell
npm install
npm run app:build
```

L'installateur est dans `target\release\bundle\nsis\`. Passe par lui plutôt que par l'exécutable seul : Windows n'affiche correctement les notifications que d'une app installée.

## Autoriser SkyDrop

SkyDrop écoute sur le port **TCP 47820** et se fait connaître par mDNS (**UDP 5353**).

### Mac

- « SkyDrop souhaite rechercher des appareils sur le réseau local » → **Autoriser**. Pour revenir dessus : Réglages Système → Confidentialité et sécurité → Réseau local.
- « Accéder au dossier Téléchargements » → **Autoriser**.
- Si le coupe-feu est activé : Réglages Système → Réseau → Coupe-feu → Options → ajoute SkyDrop avec « Autoriser les connexions entrantes ».

Après une nouvelle compilation, macOS peut reposer ces questions.

### Windows

- Au premier lancement, coche **Réseaux privés** puis « Autoriser l'accès ».
- Vérifie que ta connexion est bien **privée** : Paramètres → Réseau et Internet → ta connexion → Type de profil réseau → Réseau privé.
- Si la fenêtre n'est pas apparue ou a été refusée : Sécurité Windows → Pare-feu et protection du réseau → Autoriser une application via le pare-feu → SkyDrop → Privé.

## Relier les deux ordinateurs

Ouvre SkyDrop des deux côtés, puis tape sur l'un le code affiché par l'autre. S'ils ne se trouvent pas, clique sur « Saisir l'adresse IP » : elle est affichée sous le code de l'autre ordinateur. Un VPN actif ou un Wi-Fi « invité » empêche souvent la détection.

Pour changer d'ordinateur : icône SkyDrop → Relier un autre ordinateur → Oublier l'ordinateur actuel.

## Envoyer un texte

Copie un texte, puis clique sur la petite feuille en bas à droite de SkyDrop (ou Cmd+V / Ctrl+V dans la fenêtre). Sur l'autre ordinateur, clique sur la feuille reçue : le texte est copié. Il n'est affiché nulle part, au cas où ce serait un mot de passe, et les historiques de presse-papiers sont priés de l'ignorer. Il n'est jamais écrit sur le disque, et un nouveau texte remplace le précédent. Limite : 1 Mo.

## Si la connexion coupe

Le transfert attend et reprend tout seul là où il en était. Si SkyDrop a été fermé sur l'ordinateur qui envoie, renvoie le même fichier : il reprend aussi. Le début reçu reste caché, et s'efface au bout de 24 heures ou si tu annules.

## Ce qui protège les fichiers

- Connexion TLS 1.3 (rustls). Chaque ordinateur n'accepte que le certificat de l'autre, retenu lors de la liaison.
- Liaison par SPAKE2 avec le code à 6 chiffres. Trois erreurs détruisent le code. La bibliothèque `spake2` n'a pas eu d'audit indépendant ; elle ne sert que pendant la liaison.
- Chaque fichier est vérifié avec BLAKE3, écrit dans un dossier caché, puis déplacé d'un coup dans Téléchargements. Rien n'est jamais écrasé.
- Les raccourcis (liens symboliques) contenus dans un dossier ne sont pas envoyés, pas plus que les `.DS_Store`.

## Développer

| Commande | Effet |
| --- | --- |
| `npm run app` | Lance l'app en développement |
| `npm run dev` puis `/demo.html` | L'animation seule, avec de faux transferts |
| `cargo test -p skydrop-core` | Coupures, doublons, annulations, liaison |
| `cargo test --release -p skydrop-core --test big -- --ignored --nocapture` | Fichier de 4,5 Go |
| `cargo run --release -p skydrop-core --example peer -- <dossier> <adresse> <code>` | Un second « ordinateur » dans le terminal |

`core/` contient tout le réseau et les fichiers, `src-tauri/` l'app de bureau, `src/` l'interface.
