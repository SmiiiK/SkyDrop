<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="">

# SkyDrop

**Envoie tes fichiers d'un appareil à l'autre, en direct sur ton Wi-Fi.**<br>
Mac, Windows, iPhone et Android. Sans compte, sans cloud, sans câble.

<img src="docs/ordinateur.png" width="860" alt="SkyDrop sur l'ordinateur : la liste des appareils, un envoi en cours et un colis reçu la nuit">

</div>

## En bref

- **Rapide** : les fichiers passent directement d'un appareil à l'autre, à la vitesse de ton réseau.
- **Simple** : glisse un fichier ou un dossier sur la fenêtre, il part aussitôt et arrive dans Téléchargements.
- **Une seule liaison** : un code à 6 chiffres la première fois, puis plus rien à faire.
- **Rien à installer sur le téléphone** : une page web, servie par ton ordinateur.
- **Les coupures ne gênent pas** : le transfert attend et reprend là où il en était.
- **Le texte aussi** : copie un lien ou un texte, il arrive sur l'autre appareil sans jamais être affiché.
- **Privé** : tout est chiffré et rien ne sort de ton réseau.

<div align="center">
<img src="docs/envoi.gif" width="300" alt="Animation : l'avion prend le colis et s'envole">
</div>

## Installer

| Appareil | Comment faire |
| --- | --- |
| **Windows** 10 ou 11 | Ouvre l’installateur (`…-setup.exe`) |
| **Mac** (puce Apple, macOS 12 ou plus) | Glisse SkyDrop dans Applications |
| **iPhone, iPad, Android** | Rien à installer, [une page suffit](#relier-un-téléphone) |

Au premier lancement, l'ordinateur pose une ou deux questions : tout est expliqué dans [En cas de souci](#en-cas-de-souci).

## Relier deux ordinateurs

1. Ouvre SkyDrop sur les deux ordinateurs, connectés au même réseau.
2. Sur l'un des deux, tape le code affiché par l'autre.

C'est tout. Ils se retrouvent ensuite tout seuls à chaque ouverture. Les deux doivent avoir la même version de SkyDrop.

## Relier un téléphone

<div align="center">
<img src="docs/telephone.png" width="860" alt="La page SkyDrop sur un téléphone : le code, l'accueil, un envoi et un colis reçu">
</div>

1. Connecte le téléphone au même Wi-Fi que l'ordinateur.
2. Regarde l'adresse affichée dans SkyDrop, par exemple `192.168.1.20:47821`. Si un appareil est déjà relié, clique sur son nom en haut puis sur **Relier un appareil**.
3. Ouvre cette adresse dans le navigateur du téléphone.
4. Une [alerte de sécurité](#alerte-telephone) apparaît : c'est normal, continue.
5. Tape le code à 6 chiffres, puis ajoute la page à tes favoris.

La page doit rester ouverte pendant un transfert. Chaque ordinateur a sa propre adresse : avec deux ordinateurs, garde un favori pour chacun.

## Utiliser SkyDrop

**Envoyer.** Glisse des fichiers ou des dossiers sur la fenêtre. Sur le téléphone, touche le grand « + ».

**Choisir l'appareil.** Clique sur le nom en haut. La liste accueille 4 appareils, et sert aussi à en ajouter ou à en retirer.

**Recevoir.** Sur l'ordinateur, tout arrive dans Téléchargements ; clique sur le colis pour l'ouvrir. Sur le téléphone, touche le colis pour l'enregistrer : plusieurs fichiers arrivent ensemble, dans un `.zip`.

**Envoyer un texte.** Copie-le, puis clique sur la petite feuille en bas à droite (ou Cmd+V / Ctrl+V dans la fenêtre). De l'autre côté, un clic sur la feuille reçue le copie. Limite : 1 Mo.

**Un seul transfert à la fois.** C'est voulu : les autres appareils voient « Occupé » et leur tour vient juste après.

**Si ça coupe.** Le transfert reprend tout seul. Si SkyDrop a été fermé sur l'ordinateur qui envoie, renvoie le même fichier : il continue où il en était, pendant 24 heures.

## En cas de souci

<a id="alerte-telephone"></a>

<details>
<summary><b>iPhone : « Cette connexion n'est pas privée »</b></summary>

<br>

C'est normal. La connexion est chiffrée, mais la page vient de ton ordinateur et non d'un site connu : Safari ne peut pas vérifier son identité.

Touche **Afficher les détails**, puis **visiter ce site web**, et confirme.

Fais-le chez toi, sur ton propre Wi-Fi.
</details>

<details>
<summary><b>Android : « Votre connexion n'est pas privée »</b></summary>

<br>

Même raison que sur iPhone. Dans Chrome, touche **Paramètres avancés**, puis **Continuer vers le site**.
</details>

<details>
<summary><b>iPhone : la page reste vide ou charge sans fin</b></summary>

<br>

- Utilise l'adresse en chiffres affichée par SkyDrop. Safari bloque la page sans rien dire si on l'ouvre par le nom de l'ordinateur (`….local`).
- Vérifie que le téléphone est sur le même Wi-Fi, sans VPN ni réseau « invité ».
</details>

<details>
<summary><b>Le favori du téléphone ne marche plus</b></summary>

<br>

Ta box a peut-être donné une nouvelle adresse à l'ordinateur. Ouvre celle affichée dans SkyDrop, retape un code et refais le favori.

Pour l'éviter, réserve l'adresse de l'ordinateur dans les réglages de ta box (souvent « bail DHCP statique »).
</details>

<details>
<summary><b>Windows : écran bleu « Windows a protégé votre ordinateur »</b></summary>

<br>

SkyDrop n'est pas signé par un certificat payant. Clique sur **Informations complémentaires**, puis **Exécuter quand même**.
</details>

<details>
<summary><b>Windows : le pare-feu demande une autorisation</b></summary>

<br>

Coche **Réseaux privés**, puis **Autoriser l'accès**. Sans cela, les autres appareils ne peuvent pas joindre le PC.

Vérifie aussi que ton réseau est bien **privé** : Paramètres → Réseau et Internet → ta connexion → Type de profil réseau.

Si la fenêtre n'est pas apparue ou a été refusée : Sécurité Windows → Pare-feu et protection du réseau → Autoriser une application via le pare-feu → SkyDrop → Privé.
</details>

<details>
<summary><b>Mac : macOS refuse d'ouvrir SkyDrop</b></summary>

<br>

Cela n'arrive qu'avec une version téléchargée, car SkyDrop n'est pas signé par un certificat payant.

Essaie de l'ouvrir une fois, puis va dans Réglages Système → Confidentialité et sécurité → **Ouvrir quand même**.
</details>

<details>
<summary><b>Mac : les autorisations à accepter</b></summary>

<br>

macOS peut demander l'accès au **réseau local** et au dossier **Téléchargements** : accepte les deux. SkyDrop n'est prêt qu'une fois la réponse donnée.

Pour revenir dessus : Réglages Système → Confidentialité et sécurité → Réseau local, ou Fichiers et dossiers.

Si le coupe-feu du Mac est activé : Réglages Système → Réseau → Coupe-feu → Options → ajoute SkyDrop avec « Autoriser les connexions entrantes ».
</details>

<details>
<summary><b>Les deux ordinateurs ne se trouvent pas</b></summary>

<br>

- Vérifie qu'ils sont sur le même réseau. Un VPN ou un Wi-Fi « invité » empêche souvent la détection.
- Clique sur **Saisir l'adresse IP** et tape celle affichée sous le code de l'autre ordinateur.
- Vérifie que les deux ont la même version.
</details>

## Sécurité

**Entre deux ordinateurs**
- Connexion TLS 1.3. Chaque ordinateur n'accepte que le certificat de l'autre, retenu lors de la liaison.
- La liaison utilise SPAKE2 avec le code à 6 chiffres. Trois erreurs détruisent le code. La bibliothèque `spake2` n'a pas eu d'audit indépendant ; elle ne sert que pendant la liaison.
- Chaque fichier est vérifié avec BLAKE3 avant d'apparaître dans Téléchargements. Rien n'est jamais écrasé.

**Avec un téléphone**
- Connexion TLS 1.3 aussi, et seul un téléphone relié avec un code peut échanger.
- Un cran en dessous, pourtant : le navigateur ne peut pas prouver qu'il parle bien à ton ordinateur, d'où l'alerte. Sur un Wi-Fi partagé (hôtel, café), une attaque ciblée est possible : évite d'y envoyer des mots de passe.

**Les textes**
- Ils ne sont ni affichés, ni écrits sur le disque, et un nouveau remplace le précédent.
- Sur Mac et Windows, ils sont marqués confidentiels pour que les historiques de presse-papiers les ignorent. Un navigateur ne le permet pas : sur téléphone, le texte reste dans le presse-papiers.

SkyDrop utilise les ports **TCP 47820** (ordinateurs) et **47821** (téléphones), et se fait connaître par mDNS (**UDP 5353**).

## Pour les curieux

SkyDrop est fait avec [Tauri 2](https://tauri.app), Rust et [Svelte](https://svelte.dev).

| Dossier | Contenu |
| --- | --- |
| `core/` | Réseau, fichiers, liaison et page du téléphone |
| `src-tauri/` | L'app de bureau |
| `src/` | L'interface de l'ordinateur et celle du téléphone |

<details>
<summary><b>Compiler SkyDrop</b></summary>

<br>

Il faut [Rust](https://rustup.rs), [Node.js](https://nodejs.org) (version LTS) et :
- sur Mac, les outils Apple : `xcode-select --install`
- sur Windows, les [outils Visual Studio](https://visualstudio.microsoft.com/fr/visual-cpp-build-tools/), en cochant « Développement Desktop en C++ »

```bash
npm install
npm run app:build
```

Le résultat est dans `target/release/bundle/`. Sur Windows, passe par l'installateur : les notifications ne s'affichent correctement que pour une app installée.

GitHub fabrique aussi l'installateur Windows à chaque envoi de code : onglet **Actions** → dernière exécution réussie → **Artifacts** → `SkyDrop-Windows`. Pour la version Mac : **Actions** → **Compiler** → **Run workflow**.
</details>

<details>
<summary><b>Développer et tester</b></summary>

<br>

| Commande | Effet |
| --- | --- |
| `npm run app` | Lance l'app en développement |
| `npm run dev` puis `/demo.html` | L'interface seule, avec de faux appareils |
| `cargo test -p skydrop-core` | Liaison, transferts, coupures, téléphone |
| `cargo test --release -p skydrop-core --test big -- --ignored --nocapture` | Fichier de 4,5 Go |
| `cargo run --release -p skydrop-core --example peer -- <dossier> [<adresse> <code>]` | Un second « ordinateur » dans le terminal |

</details>
