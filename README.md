# Account Switcher

Application Windows en Rust pour changer de profil local. L’interface et la ligne de commande partagent le même stockage. L’application n’effectue aucune authentification réseau. Chaque launcher reste responsable de la connexion et peut redemander une authentification.

| Launcher | Fonctionnement |
|---|---|
| Epic Games | Sauvegarde chiffrée des configurations de session Windows et WindowsEditor. Quand une configuration manque, les préférences locales sont conservées sans son ancienne session. |
| Riot Games | Sauvegarde du dossier Data. Une bascule est refusée si League of Legends ou Valorant est détecté. |
| Ubisoft Connect | Stockage principal requis. Le fichier optionnel du compte précédent est retiré s’il manque dans la sauvegarde choisie. |
| Steam | Choix du compte mémorisé par Steam. Les préférences de connexion automatique et de mémorisation sont conservées. |
| Battle.net | Réorganisation des noms mémorisés. Pour ajouter un compte, utiliser le sélecteur intégré à Battle.net. |

## Utilisation

1. Fermer les jeux. Lancer Account Switcher avec les droits habituels de l’utilisateur. Si le launcher résiste à une fermeture normale, le quitter manuellement avant de réessayer.
2. Ajouter un launcher, puis choisir **Ajouter un compte**. Pour conserver le compte déjà connecté, choisir **Déjà connecté** et l’enregistrer avant d’en ouvrir un autre.
3. Vérifier le compte dans le launcher et lui donner un nom unique. Un nom déjà utilisé nécessite une confirmation de remplacement.
4. Choisir **Basculer**. Le dernier profil sélectionné est une indication locale. Vérifier le compte ouvert dans le launcher.

Se déconnecter explicitement dans un launcher peut invalider ses sessions enregistrées. Si une session locale a changé depuis la sélection d’un profil et que l’application détecte une connexion, elle conserve une copie chiffrée distincte nommée **Secours** avant de la remplacer. Vérifier l’identité dans le launcher avant de réenregistrer ce profil sous le nom voulu. Supprimer les anciennes copies de secours devenues inutiles.

## Protection des données

- Les profils sont dans `%APPDATA%\AccountSwitcher\profiles`. Les fichiers sensibles sont chiffrés avec DPAPI, dans le contexte de l’utilisateur Windows. Les noms de profils et le dernier choix restent lisibles. Un programme exécuté sous le même compte Windows peut aussi accéder à DPAPI.
- Au premier démarrage, les anciens fichiers en clair pris en charge sont migrés sous verrou. Les profils chiffrés au format 2 restent lisibles. Les nouvelles copies de sessions utilisent le format 3 avec une empreinte chiffrée de l’ensemble des fichiers. Les profils Steam et Battle.net conservent le format 2.
- Les nouveaux fichiers sont préparés et vérifiés avant remplacement. Les profils interrompus sont récupérés à la prochaine ouverture du stockage. Pour les fichiers du launcher, la récupération se fait lors de l’opération suivante sur ce launcher, une fois fermé. Laisser en place les dossiers de transaction en cas d’erreur. Les copies de travail du launcher peuvent temporairement contenir des données en clair à côté de ses fichiers.
- Taille maximale par profil de session de 256 Mio et 10 000 entrées. Les noms Windows réservés, liens et jonctions sont refusés. Une erreur de migration est signalée à l’ouverture.
- Aucun exécutable de mise à jour voisin n’est installé automatiquement. Fermer le programme et remplacer manuellement l’exécutable depuis une source de confiance.
- **Diagnostic local** génère un rapport agrégé à la demande dans `%LOCALAPPDATA%\AccountSwitcher\diagnostics`. Le rapport précédent est conservé. Les anciens journaux `log.txt` ne sont pas modifiés.

## Compilation et vérification

Utiliser Rust stable récent et les outils de compilation MSVC sous Windows. Depuis la racine du dépôt, ces commandes compilent les deux exécutables dans `target\release` et exécutent les contrôles.

```powershell
cargo build --workspace --release --locked
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --release --locked -p switcher-core --example mesures
```

Le programme de mesure utilise des profils fictifs dans un répertoire temporaire. Il compare le coût de quatre ouvertures et d’une seule ouverture, puis celui de simples lectures. Les tests de bascule utilisent une cible simulée.

## Ligne de commande

```powershell
switcher.exe list
switcher.exe save epic Principal
switcher.exe save epic Principal --replace
switcher.exe switch epic Principal
switcher.exe diagnose
```

Les identifiants disponibles sont `epic`, `riot`, `steam`, `battlenet` et `ubisoft`. La commande `delete` supprime uniquement la sauvegarde locale sélectionnée. L’option `--replace` confirme le remplacement d’une copie existante. Les builds hors Windows refusent les opérations réelles sur le stockage.
