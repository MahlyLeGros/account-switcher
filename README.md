# Account Switcher

Application Windows écrite en Rust pour basculer entre plusieurs comptes
**Epic Games** et **Riot Games** en un clic.

## Principe

Chaque launcher garde la session « se souvenir de moi » dans un fichier local :

| Launcher | Fichier de session | Processus fermés |
|---|---|---|
| Epic Games | `%LOCALAPPDATA%\EpicGamesLauncher\Saved\Config\Windows\GameUserSettings.ini` | `EpicGamesLauncher.exe`, `EpicWebHelper.exe` |
| Riot Games | `%LOCALAPPDATA%\Riot Games\Riot Client\Data\RiotGamesPrivateSettings.yaml` | Riot Client, League, Valorant |

1. **Sauvegarder** : on se connecte normalement (en cochant « rester connecté »), puis on copie ce fichier dans un profil nommé.
2. **Basculer** : on ferme le launcher, on remet le fichier du profil voulu, on relance le launcher.

Les profils sont stockés dans `%APPDATA%\AccountSwitcher\profiles\<launcher>\<profil>\`.

L'appli est 100 % locale : elle ne contacte jamais les serveurs d'Epic ou de Riot,
ne se connecte jamais à ta place et ne touche pas aux jeux. Elle copie des fichiers
locaux et ferme / relance les launchers.

> Ne clique jamais sur « Se déconnecter » dans un launcher : ça invalide le compte
> sauvegardé. Utilise « Ajouter un compte » dans l'appli.

## Architecture

```
crates/
  core/   switcher-core : logique indépendante de l'interface
          providers/    un fichier par launcher (trait Provider)
          store.rs      sauvegarde / bascule / suppression des profils
          process.rs    fermeture et relance des launchers
  gui/    AccountSwitcher.exe : interface egui (eframe), icône, mise à jour locale
  cli/    switcher.exe : même chose en ligne de commande, pratique pour tester
```

Ajouter un launcher = créer un fichier dans `core/src/providers/` qui implémente `Provider`.

## Compiler l'exe Windows depuis Linux

```
rustup target add x86_64-pc-windows-gnu
sudo apt install gcc-mingw-w64-x86-64
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
RUSTFLAGS="-C target-feature=+crt-static" \
cargo build --release --target x86_64-pc-windows-gnu
```

## Lancer

```
cargo run -p switcher-gui --release   # l'appli graphique
cargo run -p switcher-cli -- list     # la ligne de commande
cargo test
```

## Prochaines étapes

- Chiffrer les profils avec DPAPI (ils contiennent des jetons de session).
