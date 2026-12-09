//! Stockage des profils sauvegardés :
//! `<données de l'appli>/AccountSwitcher/profiles/<launcher>/<profil>/<fichiers>`
//!
//! TODO : chiffrer les fichiers avec DPAPI sous Windows, ils contiennent
//! des jetons de session.

use std::fs;
use std::path::{Path, PathBuf};

use crate::providers::{self, Provider};
use crate::{crypto, log, process, Error, Result};

pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Store dans le dossier de données par défaut de l'utilisateur.
    pub fn open_default() -> Result<Self> {
        let root = dirs::data_dir().ok_or(Error::NoDataDir)?.join("AccountSwitcher");
        Self::open(root)
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("profiles"))?;
        let store = Self { root };
        store.migrate();
        Ok(store)
    }

    /// Met à jour les profils des anciennes versions, une seule fois.
    ///
    /// Format actuel (1) : `<profil>/format.txt` contient "1", et chaque
    /// fichier de session est copié tel quel sous une clé fixe
    /// (`SessionItem::key`). Les clés ne changeront plus ; une future version
    /// qui change le format devra ajouter une étape ici, jamais casser les
    /// profils existants.
    fn migrate(&self) {
        let riot = self.root.join("profiles").join("riot");
        for name in self.list("riot").unwrap_or_default() {
            let dir = riot.join(&name);
            let old = dir.join("RiotGamesPrivateSettings.yaml");
            if old.is_file() && !dir.join("Data").exists() {
                let new_dir = dir.join("Data");
                let r = fs::create_dir_all(&new_dir)
                    .and_then(|_| fs::rename(&old, new_dir.join("RiotGamesPrivateSettings.yaml")))
                    .and_then(|_| write_format(&dir));
                log::line(format!("migration riot/{name} (v0.1 -> format 1) : {r:?}"));
            }
        }
        for provider in ["epic", "riot"] {
            for name in self.list(provider).unwrap_or_default() {
                let dir = self.root.join("profiles").join(provider).join(&name);
                if !dir.join(FORMAT_FILE).exists() && provider == "epic"
                    && (dir.join("Windows_GameUserSettings.ini").exists()
                        || dir.join("WindowsEditor_GameUserSettings.ini").exists())
                {
                    let _ = write_format(&dir);
                }
            }
        }
        // Format 2 : chiffrement des sauvegardes en clair (DPAPI).
        for provider in ["epic", "riot"] {
            for name in self.list(provider).unwrap_or_default() {
                let dir = self.root.join("profiles").join(provider).join(&name);
                match encrypt_in_place(&dir) {
                    Ok(0) => {}
                    Ok(n) => {
                        let _ = write_format(&dir);
                        log::line(format!("migration {provider}/{name} : {n} fichier(s) chiffré(s), copies en clair effacées"));
                    }
                    Err(e) => log::line(format!("migration {provider}/{name} : chiffrement impossible ({e}), sauvegarde laissée telle quelle")),
                }
            }
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Launchers affichés dans la barre latérale, dans l'ordre choisi.
    ///
    /// Stockés dans `launchers.txt` (un id par ligne). Si le fichier n'existe
    /// pas encore (ancienne version), on garde les launchers qui ont déjà des
    /// comptes sauvegardés, pour ne rien faire disparaître.
    pub fn enabled_launchers(&self) -> Vec<String> {
        let known: Vec<&str> = crate::all_providers().iter().map(|p| p.id()).collect();
        match fs::read_to_string(self.root.join(LAUNCHERS_FILE)) {
            Ok(text) => {
                let mut out: Vec<String> = Vec::new();
                for id in text.lines().map(str::trim) {
                    if known.contains(&id) && !out.iter().any(|o| o == id) {
                        out.push(id.to_string());
                    }
                }
                out
            }
            Err(_) => {
                let out: Vec<String> = known
                    .iter()
                    .filter(|id| !self.list(id).unwrap_or_default().is_empty())
                    .map(|id| id.to_string())
                    .collect();
                let _ = self.set_enabled_launchers(&out);
                out
            }
        }
    }

    /// Enregistre la liste des launchers affichés (les comptes ne sont jamais touchés).
    pub fn set_enabled_launchers(&self, ids: &[String]) -> Result<()> {
        let mut text = ids.join("\n");
        text.push('\n');
        fs::write(self.root.join(LAUNCHERS_FILE), text)?;
        Ok(())
    }

    /// Charge la langue enregistrée (anglais si rien n'est choisi).
    pub fn load_language(&self) {
        let fr = fs::read_to_string(self.root.join(LANG_FILE)).map(|t| t.trim() == "fr").unwrap_or(false);
        crate::lang::set_french(fr);
    }

    /// Change et enregistre la langue de l'interface.
    pub fn set_language(&self, french: bool) -> Result<()> {
        crate::lang::set_french(french);
        fs::write(self.root.join(LANG_FILE), if french { "fr\n" } else { "en\n" })?;
        Ok(())
    }

    fn profile_dir(&self, provider: &str, name: &str) -> PathBuf {
        self.root.join("profiles").join(provider).join(name)
    }

    /// Liste les profils sauvegardés pour un launcher.
    pub fn list(&self, provider: &str) -> Result<Vec<String>> {
        let dir = self.root.join("profiles").join(provider);
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut names: Vec<String> = fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names)
    }

    /// Écrit dans le journal l'état des fichiers de session d'un launcher.
    pub fn diagnose(&self, provider: &dyn Provider) {
        log::line(format!("--- Diagnostic {} ---", provider.display_name()));
        log::line(format!("profils : {}", log::describe(&self.root.join("profiles").join(provider.id()))));
        for d in provider.diagnostic_dirs() {
            log::line(format!("dossier : {}", log::describe(&d)));
            log::tree(&d, 0);
        }
        if provider.id() == "epic" {
            for it in provider.session_items().unwrap_or_default().iter().filter(|it| it.key.ends_with(".ini")) {
                log::line(format!("live {} : {}", it.key, providers::session_fingerprint(&it.path)));
            }
            for name in self.list("epic").unwrap_or_default() {
                for it in provider.session_items().unwrap_or_default().iter().filter(|it| it.key.ends_with(".ini")) {
                    let f = self.profile_dir("epic", &name).join(it.key);
                    if f.exists() {
                        log::line(format!("profil {name}/{} : {}", it.key, providers::session_fingerprint(&f)));
                    }
                }
            }
        }
        if provider.id() == "riot" {
            providers::riot_structure_log();
        }
        provider.diagnose_extra();
        log::line(format!("processus en cours : {:?}", process::which_running(provider.processes())));
    }

    /// Sauvegarde la session actuellement connectée sous `name`.
    pub fn save_current(&self, provider: &dyn Provider, name: &str) -> Result<()> {
        log::line(format!("=== SAUVEGARDE {} « {name} » ===", provider.id()));
        let r = self.save_inner(provider, name);
        log_result(&r);
        r
    }

    fn save_inner(&self, provider: &dyn Provider, name: &str) -> Result<()> {
        validate_name(name)?;
        if provider.account_based() {
            let account = provider
                .remembered_account()
                .ok_or_else(|| Error::NotLoggedIn(provider.display_name().into()))?;
            let dest = self.profile_dir(provider.id(), name);
            if dest.exists() {
                fs::remove_dir_all(&dest)?;
            }
            fs::create_dir_all(&dest)?;
            fs::write(dest.join(format!("{ACCOUNT_KEY}.{ENC_EXT}")), crypto::protect(account.as_bytes())?)?;
            write_format(&dest)?;
            log::line(format!("  compte {} retenu (chiffré)", providers::mask(&account)));
            self.set_current(provider.id(), Some(name))?;
            return Ok(());
        }
        provider.before_save()?;
        let r = self.save_files(provider, name);
        provider.after_save();
        r
    }

    fn save_files(&self, provider: &dyn Provider, name: &str) -> Result<()> {
        let items = provider.session_items()?;
        for it in &items {
            log::line(format!("  source : {}", log::describe(&it.path)));
            if it.required && !it.path.exists() {
                return Err(Error::SessionFileMissing(it.path.clone()));
            }
        }
        if !items.iter().any(|it| it.path.exists()) {
            return Err(Error::SessionFileMissing(items[0].path.clone()));
        }
        let dest = self.profile_dir(provider.id(), name);
        if dest.exists() {
            fs::remove_dir_all(&dest)?;
        }
        fs::create_dir_all(&dest)?;
        for it in items.iter().filter(|it| it.path.exists()) {
            save_encrypted(&it.path, &dest.join(it.key))?;
            log::line(format!("  copié et chiffré -> {}", log::describe(&stored(&dest, it.key))));
        }
        write_format(&dest)?;
        self.set_current(provider.id(), Some(name))?;
        Ok(())
    }

    /// Profil actuellement chargé dans le launcher (d'après la dernière
    /// sauvegarde ou bascule faite avec l'appli).
    pub fn current(&self, provider: &str) -> Option<String> {
        fs::read_to_string(self.root.join("current").join(format!("{provider}.txt")))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && self.profile_dir(provider, s).exists())
    }

    fn set_current(&self, provider: &str, name: Option<&str>) -> Result<()> {
        let dir = self.root.join("current");
        fs::create_dir_all(&dir)?;
        let f = dir.join(format!("{provider}.txt"));
        match name {
            Some(n) => fs::write(f, n)?,
            None => {
                let _ = fs::remove_file(f);
            }
        }
        Ok(())
    }

    /// Les launchers renouvellent leur jeton pendant qu'on joue : avant de
    /// quitter un compte, on recopie ses fichiers actuels dans son profil
    /// pour que la copie sauvegardée reste valide. Le launcher doit être fermé.
    fn refresh_current(&self, provider: &dyn Provider) -> Result<()> {
        if provider.account_based() {
            // Le launcher garde lui-même la session de chaque compte.
            return Ok(());
        }
        let Some(cur) = self.current(provider.id()) else {
            log::line("  aucun profil actif connu, pas de mise à jour");
            return Ok(());
        };
        if !provider.has_session() {
            log::line(format!("  « {cur} » semble déconnecté, profil non mis à jour"));
            return Ok(());
        }
        let dest = self.profile_dir(provider.id(), &cur);
        provider.before_save()?;
        let r = (|| -> Result<()> {
            for it in provider.session_items()?.iter().filter(|it| it.path.exists()) {
                remove_stored(&dest, it.key)?;
                save_encrypted(&it.path, &dest.join(it.key))?;
            }
            Ok(())
        })();
        provider.after_save();
        r?;
        log::line(format!("  profil « {cur} » mis à jour avec la session actuelle"));
        Ok(())
    }

    /// Ferme le launcher, garde le compte actuel, efface la session locale et
    /// relance : le launcher affiche l'écran de connexion pour un autre compte.
    pub fn new_account(&self, provider: &dyn Provider) -> Result<()> {
        log::line(format!("=== NOUVEAU COMPTE {} ===", provider.id()));
        let r = (|| {
            if !process::kill_all(provider.processes()) {
                return Err(Error::LauncherStillRunning(provider.display_name().into()));
            }
            self.refresh_current(provider)?;
            provider.clear_session()?;
            self.set_current(provider.id(), None)?;
            let (target, args) = provider.launch_target();
            process::launch(&target, &args)?;
            Ok(())
        })();
        log_result(&r);
        r
    }

    /// Ferme le launcher, restaure le profil `name`, puis relance le launcher.
    pub fn switch_to(&self, provider: &dyn Provider, name: &str) -> Result<()> {
        log::line(format!("=== BASCULE {} -> « {name} » ===", provider.id()));
        let r = self.switch_inner(provider, name);
        log_result(&r);
        r
    }

    fn switch_inner(&self, provider: &dyn Provider, name: &str) -> Result<()> {
        let src = self.profile_dir(provider.id(), name);
        log::line(format!("  profil : {}", log::describe(&src)));
        if !src.exists() {
            return Err(Error::ProfileNotFound { provider: provider.id().into(), name: name.into() });
        }
        if provider.account_based() {
            let account = String::from_utf8(crypto::unprotect(&fs::read(src.join(format!("{ACCOUNT_KEY}.{ENC_EXT}")))?)?)
                .map_err(|_| Error::OutdatedProfile(name.into()))?;
            log::line("  fermeture du launcher…");
            if !process::kill_all(provider.processes()) {
                return Err(Error::LauncherStillRunning(provider.display_name().into()));
            }
            provider.select_account(&account)?;
            self.set_current(provider.id(), Some(name))?;
            let (target, args) = provider.launch_target();
            process::launch(&target, &args)?;
            return Ok(());
        }
        let items = provider.session_items()?;
        if !items.iter().any(|it| stored(&src, it.key).exists())
            || items.iter().any(|it| it.required && !stored(&src, it.key).exists())
        {
            return Err(Error::OutdatedProfile(name.into()));
        }
        log::line("  fermeture du launcher…");
        if !process::kill_all(provider.processes()) {
            return Err(Error::LauncherStillRunning(provider.display_name().into()));
        }
        if self.current(provider.id()).as_deref() != Some(name) {
            self.refresh_current(provider)?;
        }
        for it in items {
            let saved = stored(&src, it.key);
            if !saved.exists() {
                log::line(format!("  (pas de copie pour {}, ignoré)", it.key));
                continue;
            }
            log::line(format!("  avant : {}", log::describe(&it.path)));
            if it.path.is_dir() {
                fs::remove_dir_all(&it.path)?;
            }
            restore_decrypted(&saved, &it.path)?;
            log::line(format!("  après : {}", log::describe(&it.path)));
        }
        provider.after_restore()?;
        self.set_current(provider.id(), Some(name))?;
        let (target, args) = provider.launch_target();
        process::launch(&target, &args)?;
        Ok(())
    }

    // ---------- Mot de passe (optionnel) ----------

    pub fn has_password(&self) -> bool {
        self.root.join(PASSWORD_FILE).is_file()
    }

    /// Vérifie le mot de passe et, s'il est bon, déverrouille les sauvegardes.
    pub fn unlock(&self, password: &str) -> Result<bool> {
        let v: serde_json::Value = serde_json::from_slice(&fs::read(self.root.join(PASSWORD_FILE))?)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let field = |k: &str| v.get(k).and_then(|x| x.as_str()).and_then(from_hex).ok_or_else(|| std::io::Error::other("password.json invalide"));
        let (salt, check) = (field("salt")?, field("check")?);
        let key = crypto::derive_key(password, &salt)?;
        if crypto::open(&key, &check).ok().as_deref() != Some(PASSWORD_CHECK) {
            log::line("mot de passe : refusé");
            return Ok(false);
        }
        crypto::set_key(Some(key));
        log::line("mot de passe : déverrouillé");
        self.save_session();
        Ok(true)
    }

    /// Reverrouille (oublie la clé en mémoire).
    pub fn lock(&self) {
        crypto::set_key(None);
        self.forget_session();
    }

    pub fn is_locked(&self) -> bool {
        self.has_password() && !crypto::has_key()
    }

    /// Définit, change (`Some`) ou retire (`None`) le mot de passe, et
    /// rechiffre toutes les sauvegardes en conséquence. Il faut être
    /// déverrouillé.
    pub fn set_password(&self, password: Option<&str>) -> Result<()> {
        if self.is_locked() {
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "locked").into());
        }
        // 1. Tout déchiffrer en mémoire (avec la clé actuelle).
        let mut files = Vec::new();
        collect_enc(&self.root.join("profiles"), &mut files);
        let mut plain = Vec::with_capacity(files.len());
        for f in &files {
            plain.push(crypto::unprotect(&fs::read(f)?)?);
        }
        // 2. Nouvelle clé.
        let new_key = match password {
            Some(pw) => {
                let salt = crypto::random_bytes(16)?;
                let key = crypto::derive_key(pw, &salt)?;
                let check = crypto::seal(&key, PASSWORD_CHECK)?;
                let json = serde_json::json!({ "v": 1, "salt": to_hex(&salt), "check": to_hex(&check) });
                // Écrit d'abord le fichier du mot de passe : les sauvegardes
                // pas encore rechiffrées restent lisibles en cas de coupure.
                let tmp = self.root.join(format!("{PASSWORD_FILE}.tmp"));
                fs::write(&tmp, json.to_string())?;
                Some((key, tmp))
            }
            None => None,
        };
        // Changement de mot de passe : on écrit le nouveau fichier avant de
        // rechiffrer, sinon les sauvegardes déjà rechiffrées seraient perdues.
        if let Some((_, tmp)) = &new_key {
            fs::rename(tmp, self.root.join(PASSWORD_FILE))?;
        }
        crypto::set_key(new_key.as_ref().map(|(k, _)| *k));
        // 3. Rechiffrer chaque fichier.
        for (f, data) in files.iter().zip(plain) {
            let tmp = f.with_extension("tmp");
            fs::write(&tmp, crypto::protect(&data)?)?;
            fs::rename(&tmp, f)?;
        }
        if password.is_none() {
            let p = self.root.join(PASSWORD_FILE);
            if p.exists() {
                fs::remove_file(p)?;
            }
            self.forget_session();
        } else {
            self.save_session();
        }
        log::line(format!("mot de passe : {} ({} fichier(s) rechiffré(s))", if password.is_some() { "défini" } else { "retiré" }, files.len()));
        Ok(())
    }

    // ---------- « Rester déverrouillé jusqu'au redémarrage du PC » ----------

    /// Journal de diagnostic activé (désactivé par défaut).
    pub fn diagnostic_log(&self) -> bool {
        fs::read_to_string(self.root.join(LOG_FILE)).map(|s| s.trim() == "1").unwrap_or(false)
    }

    pub fn set_diagnostic_log(&self, on: bool) -> Result<()> {
        fs::write(self.root.join(LOG_FILE), if on { "1" } else { "0" })?;
        log::set_enabled(on);
        if on {
            log::line(format!("##### Journal de diagnostic activé (AccountSwitcher {})", env!("CARGO_PKG_VERSION")));
        } else {
            let _ = fs::remove_file(self.root.join("log.txt"));
            let _ = fs::remove_file(self.root.join("log.old.txt"));
        }
        Ok(())
    }

    /// Vérifier les mises à jour sur GitHub (activé par défaut).
    pub fn update_check(&self) -> bool {
        fs::read_to_string(self.root.join(UPDATE_FILE)).map(|s| s.trim() != "0").unwrap_or(true)
    }

    pub fn set_update_check(&self, on: bool) -> Result<()> {
        fs::write(self.root.join(UPDATE_FILE), if on { "1" } else { "0" })?;
        Ok(())
    }

    pub fn keep_unlocked(&self) -> bool {
        fs::read_to_string(self.root.join(KEEP_FILE)).map(|s| s.trim() == "1").unwrap_or(false)
    }

    pub fn set_keep_unlocked(&self, on: bool) -> Result<()> {
        fs::write(self.root.join(KEEP_FILE), if on { "1" } else { "0" })?;
        if on {
            self.save_session();
        } else {
            self.forget_session();
        }
        Ok(())
    }

    /// Garde la clé (chiffrée avec DPAPI, liée au démarrage actuel du PC et à
    /// l'ouverture de session Windows en cours) pour ne pas redemander le mot
    /// de passe avant le prochain arrêt, redémarrage ou déconnexion.
    pub fn save_session(&self) {
        if !self.keep_unlocked() || !self.has_password() {
            return;
        }
        let Some(k) = crypto::current_key() else { return };
        let mut blob = crypto::boot_time().to_le_bytes().to_vec();
        blob.extend_from_slice(&crypto::logon_id().to_le_bytes());
        blob.extend_from_slice(&k);
        match crypto::protect_local(&blob) {
            Ok(enc) => {
                let _ = fs::write(self.root.join(SESSION_FILE), enc);
            }
            Err(e) => log::line(format!("session : enregistrement impossible ({e})")),
        }
    }

    pub fn forget_session(&self) {
        let p = self.root.join(SESSION_FILE);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
    }

    /// Au démarrage : déverrouille sans mot de passe si l'option est active
    /// et que le PC n'a pas redémarré depuis le dernier déverrouillage.
    pub fn resume_session(&self) -> bool {
        if !self.keep_unlocked() || !self.has_password() {
            self.forget_session();
            return false;
        }
        let ok = (|| {
            let blob = crypto::unprotect_local(&fs::read(self.root.join(SESSION_FILE)).ok()?).ok()?;
            // 48 octets : démarrage (8) + session Windows (8) + clé (32).
            // L'ancien format (40, sans session Windows) est refusé.
            if blob.len() != 48 {
                return None;
            }
            let boot = u64::from_le_bytes(blob[..8].try_into().ok()?);
            // L'heure de démarrage calculée peut varier de quelques secondes.
            if boot.abs_diff(crypto::boot_time()) > 120 {
                log::line("session : le PC a redémarré, mot de passe demandé");
                return None;
            }
            let logon = u64::from_le_bytes(blob[8..16].try_into().ok()?);
            if logon != crypto::logon_id() {
                log::line("session : nouvelle ouverture de session Windows (arrêt ou déconnexion), mot de passe demandé");
                return None;
            }
            let key: [u8; 32] = blob[16..].try_into().ok()?;
            let v: serde_json::Value = serde_json::from_slice(&fs::read(self.root.join(PASSWORD_FILE)).ok()?).ok()?;
            let check = from_hex(v.get("check")?.as_str()?)?;
            (crypto::open(&key, &check).ok()?.as_slice() == PASSWORD_CHECK).then_some(key)
        })();
        match ok {
            Some(key) => {
                crypto::set_key(Some(key));
                log::line("session : déverrouillé sans mot de passe (même session Windows)");
                true
            }
            None => {
                self.forget_session();
                false
            }
        }
    }

    /// Mot de passe oublié : efface toutes les sauvegardes et le mot de passe.
    /// Les comptes eux-mêmes ne sont pas touchés.
    pub fn reset_password(&self) -> Result<()> {
        let profiles = self.root.join("profiles");
        if profiles.exists() {
            fs::remove_dir_all(&profiles)?;
        }
        fs::create_dir_all(&profiles)?;
        let p = self.root.join(PASSWORD_FILE);
        if p.exists() {
            fs::remove_file(p)?;
        }
        crypto::set_key(None);
        self.forget_session();
        log::line("mot de passe oublié : sauvegardes effacées");
        Ok(())
    }

    /// Contenu déchiffré d'un fichier de session sauvegardé (`key`) du profil.
    pub fn saved_file(&self, provider: &str, name: &str, key: &str) -> Result<Vec<u8>> {
        let dir = self.profile_dir(provider, name);
        if !dir.exists() {
            return Err(Error::ProfileNotFound { provider: provider.into(), name: name.into() });
        }
        let src = stored(&dir, key);
        if !src.is_file() {
            return Err(Error::OutdatedProfile(name.into()));
        }
        if src.extension().is_some_and(|x| x == ENC_EXT) {
            Ok(crypto::unprotect(&fs::read(&src)?)?)
        } else {
            Ok(fs::read(&src)?)
        }
    }

    pub fn delete(&self, provider: &str, name: &str) -> Result<()> {
        validate_name(name)?;
        let dir = self.profile_dir(provider, name);
        if !dir.exists() {
            return Err(Error::ProfileNotFound { provider: provider.into(), name: name.into() });
        }
        fs::remove_dir_all(dir)?;
        if self.current(provider).is_none() {
            self.set_current(provider, None)?;
        }
        log::line(format!("profil supprimé : {provider}/{name}"));
        Ok(())
    }

    /// Raccourci : retrouve le provider par son identifiant.
    pub fn provider(id: &str) -> Result<Box<dyn Provider>> {
        providers::find(id)
    }
}

const FORMAT_FILE: &str = "format.txt";
const FORMAT_VERSION: &str = "2";
/// Profils des launchers `account_based` : nom du compte (chiffré).
const ACCOUNT_KEY: &str = "account.txt";
const LAUNCHERS_FILE: &str = "launchers.txt";
const LANG_FILE: &str = "lang.txt";
const ENC_EXT: &str = "dpapi";
const PASSWORD_FILE: &str = "password.json";
const KEEP_FILE: &str = "keep_unlocked.txt";
const LOG_FILE: &str = "diagnostic_log.txt";
const UPDATE_FILE: &str = "update_check.txt";
const SESSION_FILE: &str = "session.dpapi";
const PASSWORD_CHECK: &[u8] = b"AccountSwitcher password check";

fn collect_enc(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_enc(&p, out);
        } else if p.extension().is_some_and(|x| x == ENC_EXT) {
            out.push(p);
        }
    }
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Emplacement d'un élément dans un profil : dossier `key`, fichier chiffré
/// `key.dpapi`, ou ancien fichier en clair `key`.
fn stored(profile: &Path, key: &str) -> PathBuf {
    let plain = profile.join(key);
    let enc = profile.join(format!("{key}.{ENC_EXT}"));
    if plain.is_dir() || !enc.exists() { plain } else { enc }
}

fn remove_stored(profile: &Path, key: &str) -> std::io::Result<()> {
    let plain = profile.join(key);
    if plain.is_dir() {
        fs::remove_dir_all(&plain)?;
    } else if plain.exists() {
        fs::remove_file(&plain)?;
    }
    let enc = profile.join(format!("{key}.{ENC_EXT}"));
    if enc.exists() {
        fs::remove_file(enc)?;
    }
    Ok(())
}

/// Copie `src` (fichier ou dossier) vers `dst` en chiffrant chaque fichier
/// (`nom` -> `nom.dpapi`).
fn save_encrypted(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            save_encrypted(&e.path(), &dst.join(e.file_name()))?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = fs::read(src).map_err(|e| {
            log::line(format!("  lecture impossible {} : {e}", src.display()));
            e
        })?;
        fs::write(with_enc_ext(dst), crypto::protect(&data)?)?;
    }
    Ok(())
}

/// Restaure `src` (dossier, fichier `.dpapi` ou ancien fichier en clair) vers `dst`.
fn restore_decrypted(src: &Path, dst: &Path) -> Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let target = name.strip_suffix(&format!(".{ENC_EXT}")).unwrap_or(&name).to_string();
            restore_decrypted(&e.path(), &dst.join(target))?;
        }
    } else {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if src.extension().is_some_and(|x| x == ENC_EXT) {
            let data = crypto::unprotect(&fs::read(src)?).map_err(|e| {
                log::line(format!("  déchiffrement impossible {} : {e}", src.display()));
                e
            })?;
            fs::write(dst, data)?;
        } else {
            fs::copy(src, dst)?;
        }
    }
    Ok(())
}

fn with_enc_ext(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(format!(".{ENC_EXT}"));
    PathBuf::from(s)
}

/// Chiffre sur place tous les fichiers en clair d'un profil, vérifie qu'ils
/// se déchiffrent à l'identique, puis efface la version en clair.
/// Renvoie le nombre de fichiers chiffrés.
fn encrypt_in_place(dir: &Path) -> std::io::Result<usize> {
    let mut n = 0;
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            n += encrypt_in_place(&p)?;
            continue;
        }
        let name = p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        if name == FORMAT_FILE || p.extension().is_some_and(|x| x == ENC_EXT) {
            continue;
        }
        let data = fs::read(&p)?;
        let enc = crypto::protect(&data)?;
        if crypto::unprotect(&enc)? != data {
            return Err(std::io::Error::other("vérification du chiffrement échouée"));
        }
        fs::write(with_enc_ext(&p), enc)?;
        fs::remove_file(&p)?;
        n += 1;
    }
    Ok(n)
}

fn write_format(dir: &Path) -> std::io::Result<()> {
    fs::write(dir.join(FORMAT_FILE), FORMAT_VERSION)
}

fn log_result(r: &Result<()>) {
    match r {
        Ok(()) => log::line("  OK"),
        Err(e) => log::line(format!("  ÉCHEC : {e} ({e:?})")),
    }
}

fn validate_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'))
        && name != "."
        && name != "..";
    if ok { Ok(()) } else { Err(Error::InvalidName(name.into())) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionItem;

    struct Fake(PathBuf);
    impl Provider for Fake {
        fn id(&self) -> &'static str { "fake" }
        fn display_name(&self) -> &'static str { "Fake" }
        fn session_items(&self) -> Result<Vec<SessionItem>> {
            Ok(vec![
                SessionItem { key: "session.ini", path: self.0.join("session.ini"), required: false },
                SessionItem { key: "Data", path: self.0.join("Data"), required: false },
            ])
        }
        fn diagnostic_dirs(&self) -> Vec<PathBuf> { vec![] }
        fn processes(&self) -> &'static [&'static str] { &[] }
        fn launch_target(&self) -> (String, Vec<String>) { ("true".into(), vec![]) }
        fn clear_session(&self) -> Result<()> { Ok(()) }
    }

    struct FakeAccounts(std::cell::RefCell<Option<String>>);
    impl Provider for FakeAccounts {
        fn id(&self) -> &'static str { "fakeacc" }
        fn display_name(&self) -> &'static str { "FakeAcc" }
        fn session_items(&self) -> Result<Vec<SessionItem>> { Ok(vec![]) }
        fn diagnostic_dirs(&self) -> Vec<PathBuf> { vec![] }
        fn processes(&self) -> &'static [&'static str] { &[] }
        fn launch_target(&self) -> (String, Vec<String>) { ("true".into(), vec![]) }
        fn clear_session(&self) -> Result<()> { *self.0.borrow_mut() = None; Ok(()) }
        fn account_based(&self) -> bool { true }
        fn remembered_account(&self) -> Option<String> { self.0.borrow().clone() }
        fn select_account(&self, a: &str) -> Result<()> { *self.0.borrow_mut() = Some(a.into()); Ok(()) }
    }

    #[test]
    fn account_based_save() {
        let tmp = std::env::temp_dir().join(format!("as-test-acc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let store = Store::open(&tmp).unwrap();
        let p = FakeAccounts(std::cell::RefCell::new(None));
        assert!(matches!(store.save_current(&p, "a"), Err(Error::NotLoggedIn(_))));
        *p.0.borrow_mut() = Some("compte_a".into());
        store.save_current(&p, "a").unwrap();
        let prof = store.profile_dir("fakeacc", "a");
        assert!(prof.join("account.txt.dpapi").exists());
        assert!(!fs::read(prof.join("account.txt.dpapi")).unwrap().windows(8).any(|w| w == b"compte_a"));
        *p.0.borrow_mut() = Some("compte_b".into());
        store.save_current(&p, "b").unwrap();
        let acc = |name: &str| {
            let dir = store.profile_dir("fakeacc", name);
            String::from_utf8(crypto::unprotect(&fs::read(dir.join("account.txt.dpapi")).unwrap()).unwrap()).unwrap()
        };
        assert_eq!(acc("a"), "compte_a");
        // la bascule choisit le bon compte (lancement factice ignoré)
        let _ = store.switch_inner(&p, "a");
        assert_eq!(p.0.borrow().as_deref(), Some("compte_a"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enabled_launchers_list() {
        let tmp = std::env::temp_dir().join(format!("as-test-launchers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        // Ancienne version avec des comptes Riot : Riot reste affiché.
        fs::create_dir_all(tmp.join("profiles/riot/moi")).unwrap();
        let store = Store::open(&tmp).unwrap();
        assert_eq!(store.enabled_launchers(), vec!["riot"]);
        store.set_enabled_launchers(&["epic".into(), "riot".into(), "inconnu".into()]).unwrap();
        assert_eq!(store.enabled_launchers(), vec!["epic", "riot"]);
        store.set_enabled_launchers(&[]).unwrap();
        assert!(store.enabled_launchers().is_empty());
        // Première utilisation : rien.
        let fresh = Store::open(tmp.join("neuf")).unwrap();
        assert!(fresh.enabled_launchers().is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn save_and_restore() {
        let tmp = std::env::temp_dir().join(format!("as-test-{}", std::process::id()));
        let live = tmp.join("live");
        fs::create_dir_all(live.join("Data")).unwrap();
        fs::write(live.join("session.ini"), "compte1").unwrap();
        fs::write(live.join("Data/a.yaml"), "c1").unwrap();

        let store = Store::open(tmp.join("store")).unwrap();
        let p = Fake(live.clone());
        store.save_current(&p, "compte1").unwrap();
        assert_eq!(store.list("fake").unwrap(), vec!["compte1"]);
        // rien en clair dans la sauvegarde
        let prof = store.profile_dir("fake", "compte1");
        assert!(!prof.join("session.ini").exists());
        assert!(prof.join("session.ini.dpapi").exists());
        assert!(prof.join("Data/a.yaml.dpapi").exists());
        assert!(!prof.join("Data/a.yaml").exists());

        fs::write(live.join("session.ini"), "compte2").unwrap();
        fs::write(live.join("Data/a.yaml"), "c2").unwrap();
        fs::write(live.join("Data/extra"), "x").unwrap();
        let saved = store.profile_dir("fake", "compte1");
        // restauration sans relancer quoi que ce soit
        for it in p.session_items().unwrap() {
            if it.path.is_dir() { fs::remove_dir_all(&it.path).unwrap(); }
            restore_decrypted(&stored(&saved, it.key), &it.path).unwrap();
        }
        assert_eq!(fs::read_to_string(live.join("session.ini")).unwrap(), "compte1");
        assert_eq!(fs::read_to_string(live.join("Data/a.yaml")).unwrap(), "c1");
        assert!(!live.join("Data/extra").exists());

        store.delete("fake", "compte1").unwrap();

        // migration d'un ancien profil Riot (v0.1)
        let old = tmp.join("store/profiles/riot/ancien");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("RiotGamesPrivateSettings.yaml"), "tok").unwrap();
        Store::open(tmp.join("store")).unwrap();
        // migré puis chiffré : plus de copie en clair
        assert!(!old.join("Data/RiotGamesPrivateSettings.yaml").exists());
        let enc = fs::read(old.join("Data/RiotGamesPrivateSettings.yaml.dpapi")).unwrap();
        assert_ne!(enc, b"tok");
        assert_eq!(crypto::unprotect(&enc).unwrap(), b"tok");
        assert!(old.join("format.txt").exists());
        assert!(store.save_current(&p, "../evil").is_err());
        fs::remove_dir_all(tmp).ok();
    }
}
