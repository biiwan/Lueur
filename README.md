# Lueur

*Spotify, repensé, redesigné, et plus optimisé.*

Un client Spotify pour Windows, écrit en Rust, sans navigateur intégré. Il faut un compte Spotify Premium.

[English](README.en.md)

![La page d'une playlist, avec la pochette du morceau à droite](docs/accueil.png)

| Paroles synchronisées | Style « Karaoké », animation « Néon » |
|---|---|
| ![](docs/paroles.png) | ![](docs/karaoke.png) |
| **Choix du style** | **Barre des playlists réduite** |
| ![](docs/styles.png) | ![](docs/barre-reduite.png) |

Les captures montrent une bibliothèque inventée.

## Installer

Télécharge `Lueur-Setup.zip` dans les [versions](../../releases), ouvre-le et lance `Lueur-Setup.exe`. Le
programme n'est pas signé : Windows peut afficher un avertissement au premier lancement.

## Ce qu'il fait

- Titres likés, playlists, albums, artistes (titres populaires) et recherche de titres
- Lecture sans blanc entre les morceaux, file d'attente, aléatoire, répétition
- Égaliseur 10 bandes, qui baisse le niveau tout seul pour ne pas saturer
- Interface qui prend les couleurs de la pochette en cours, ou d'un thème Spicetify
- Paroles plein cadre, mot à mot quand LRCLIB a les temps, sinon ligne à ligne ; un clic déplace la lecture.
  Le plein écran laisse la barre des tâches visible (F11 couvre tout) ; la barre de lecture n'y sort que si
  la souris descend en bas
- Cinq styles de paroles (Classique, Paroles seules, Karaoké, Géant, Cinéma) et six animations, avec taille,
  alignement et côté de la pochette au choix
- Pochette du morceau dans un panneau à droite ; barre des playlists qu'on rétrécit à la souris jusqu'aux
  pochettes seules
- Changements en douceur quand on passe un morceau, met en pause ou se déplace ; fondu réglable entre les
  morceaux qui s'enchaînent, en les mêlant avec Soloist
- Logo qui bat avec la musique, d'après le son du PC ; rien n'est enregistré ni envoyé
- Taille de l'affichage réglable, de 80 à 130 % (Ctrl + et Ctrl -)
- Statut Discord
- En français, anglais, allemand, italien ou espagnol, au choix à l'installation ou dans les réglages

Il ne modifie pas ton compte : pour créer une playlist ou liker un titre, passe par Spotify.

## Les deux moteurs

| | Intégré (librespot) | Soloist |
|---|---|---|
| Installation | aucune | programme de Spotify, clé API, association avec l'appli Spotify |
| Égaliseur | oui | non |
| Officiel | non | oui |

Spotify refuse la lecture par librespot sur certains comptes. Lueur le détecte et propose
Soloist ; il ne cherche pas à contourner ce refus. Quel que soit le moteur, la bibliothèque passe
par librespot, qui n'est pas une interface officielle de Spotify : à utiliser en connaissance de cause.

Pour passer à Soloist, Lueur ouvre un assistant : il télécharge le programme chez Spotify, demande
ta clé API (à créer sur https://developer.spotify.com/dashboard/soloist), puis se relie à ton compte : il
ouvre l'appli Spotify du PC et y choisit « Lueur » dans la liste des appareils, par l'accessibilité de
Windows. Sans Spotify sur le PC, ce choix se fait depuis un téléphone sur le même Wi-Fi. Chaque version de
Soloist expire au bout de 90 jours ; Lueur prend alors la suivante tout seul. Soloist n'est pas fourni ici.

## Thèmes Spicetify

Une centaine de palettes sont fournies. Pour en ajouter une, au choix :

- colle le lien GitHub du thème dans Thèmes ;
- glisse le dossier du thème, ou son `color.ini`, sur la fenêtre ;
- si Spicetify est installé, ses thèmes apparaissent tout seuls.

Seules les couleurs (`color.ini`) sont reprises. `user.css` et `theme.js` modifient la page web de
l'appli Spotify et n'ont pas d'équivalent ici. Les contrastes trop faibles sont corrigés.

## Raccourcis

| Touche | Action |
|---|---|
| Espace | lecture / pause |
| Ctrl + → / ← | suivant / précédent |
| Ctrl + ↑ / ↓ | volume de Lueur |
| Touches multimédia du clavier | lecture, suivant, précédent, même fenêtre réduite |
| Ctrl + F ou Ctrl + K | rechercher |
| Alt + ← / →, boutons latéraux de la souris | page précédente / suivante |
| V | style de paroles suivant |
| F11 | plein écran |
| Échap | fermer le panneau |

## Statut Discord

1. Sur https://discord.com/developers/applications, crée une application. Son nom s'affiche après « Écoute ».
2. Copie son « Application ID » dans Réglages, Discord.

## Compiler

Sous Windows : installe Rust (https://rustup.rs) avec les outils C++ de Visual Studio, puis

    cargo build --release

L'exécutable est dans `target\release\lueur.exe`. Renommé `Lueur-Setup.exe`, il devient l'installateur : il se
copie dans `%LOCALAPPDATA%\Programs\Lueur`, sans droits d'administrateur. Sous Linux, il faut aussi les paquets
de développement d'ALSA et d'OpenSSL.

Sur GitHub, chaque envoi lance les tests et la compilation. Un tag `v0.5.3` crée en plus la version à
télécharger.

    cargo test                       # tests unitaires
    cargo run --features demo        # interface avec une bibliothèque inventée, sans compte

Le test de la chaîne audio complète demande une sortie audio et un dossier contenant trois MP3 de
4 secondes (artiste `A`, album `B`, titres `T1`, `T2`, `T3`) :

    LUEUR_TEST_DIR=/chemin cargo test plays_pauses -- --ignored

Le parcours Soloist se teste sans compte grâce à `tests/faux_soloist.py` (Python et `websockets`) :

    cargo test denied_key -- --ignored

## Le code

| Fichier | Rôle |
|---|---|
| `engine.rs` | session, commandes, enchaînement des morceaux, choix du moteur |
| `spotify.rs` | playlists, contextes, recherche, métadonnées |
| `audio.rs` | sortie audio, égaliseur, volume, rééchantillonnage |
| `soloist.rs` | lancement et pilotage de Soloist |
| `link.rs` | choix de « Lueur » dans l'appli Spotify du PC |
| `art.rs`, `spicetify.rs` | pochettes et leurs couleurs ; thèmes |
| `media.rs` | touches multimédia et panneau de volume de Windows |
| `fader.rs` | fondus, dans la sortie de Lueur ou le mélangeur de Windows |
| `pulse.rs` | écoute de la sortie son pour le logo |
| `queue.rs`, `lyrics.rs`, `discord.rs`, `config.rs` | ce que leur nom indique |
| `lang.rs` | traductions ; un test vérifie qu'aucun texte n'est oublié |
| `ui/frame.rs` | cadre de la fenêtre : coins arrondis, boutons, déplacement, bords |
| `install.rs`, `win.rs` | installation et désinstallation ; fenêtres de Windows |
| `ui/` | l'interface (egui) ; `karaoke.rs` anime les paroles, `looks.rs` en choisit le style, `now.rs` est le panneau de droite, `ambient.rs` le fond, `installer.rs` l'installateur |

La session Spotify est gardée dans le Gestionnaire d'identification de Windows. Le mot de passe
n'est jamais vu par Lueur. Réglages : `%APPDATA%\Lueur`. Journal : `%LOCALAPPDATA%\Lueur\data`.

L'appli s'est d'abord appelée Sourdine ; au premier lancement, réglages et session sont repris.

Projet indépendant, sans lien avec Spotify AB. Licence MIT. Police Hanken Grotesk (OFL) et icônes
Phosphor (MIT), palettes spicetify-themes (MIT), voir `licenses/`.
