//! Les lectures ne migrent rien. Une seule opération d'écriture par stockage,
//! entre processus et entre fenêtres, y compris pendant une migration.
use crate::{
    crypto, files, log, process,
    providers::{self, Provider},
    snapshot::Snapshot,
    transaction::Batch,
    Error, Result, SessionItem,
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const ACCOUNT: &str = "account.txt.dpapi";
const LAUNCHERS: &str = "launchers.txt";

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn open_default() -> Result<Self> {
        let root = dirs::data_dir()
            .ok_or(Error::NoDataDir)?
            .join("AccountSwitcher");
        Self::open(root)
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        if cfg!(all(not(windows), not(test))) {
            return Err(io::Error::other("Windows et DPAPI sont indispensables").into());
        }
        let root = std::path::absolute(root.into())?;
        files::mkdir(&root.join("profiles"))?;
        let store = Self { root };
        let _guard = store.lock()?;
        store.recover_profiles()?;
        store.migrate()?;
        Ok(store)
    }

    fn lock(&self) -> Result<fs::File> {
        let p = self.root.join("store.lock");
        files::check(&p)?;
        let f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(p)?;
        match f.try_lock() {
            Ok(()) => Ok(f),
            Err(fs::TryLockError::WouldBlock) => Err(Error::Busy),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn provider(id: &str) -> Result<Box<dyn Provider>> {
        providers::find(id)
    }

    fn profiles(&self, id: &str) -> Result<PathBuf> {
        Self::provider(id)?;
        let dir = self.root.join("profiles").join(id);
        files::check(&dir)?;
        Ok(dir)
    }

    fn profile_dir(&self, id: &str, name: &str) -> Result<PathBuf> {
        validate_name(name)?;
        let path = self.profiles(id)?.join(name);
        files::entry(&path)?;
        Ok(path)
    }

    fn profile_batch(&self, id: &str, name: &str) -> Result<Batch> {
        let target = self.profile_dir(id, name)?;
        Ok(Batch::new(
            self.root.join("pending").join(id).join(name),
            vec![target],
        ))
    }

    fn recover_profiles(&self) -> Result<()> {
        let pending = self.root.join("pending");
        if !files::entry(&pending)? {
            return Ok(());
        }
        for p in crate::all_providers() {
            let dir = pending.join(p.id());
            if !files::entry(&dir)? {
                continue;
            }
            for e in fs::read_dir(dir)? {
                let name = e?
                    .file_name()
                    .into_string()
                    .map_err(|_| Error::InvalidSnapshot)?;
                if name.starts_with(".as-") {
                    continue;
                }
                self.profile_batch(p.id(), &name)?.recover()?;
            }
        }
        Ok(())
    }

    // Les versions précédentes écrivaient parfois le marqueur 2 avant la fin
    // de la migration. Ce contrôle unique reprend aussi ces copies mixtes.
    fn migrate(&self) -> Result<()> {
        let marker = self.root.join("migration-v3.complete");
        files::check(&marker)?;
        if marker.try_exists()? && fs::read(&marker)? == b"3" {
            return Ok(());
        }
        for id in ["epic", "riot", "ubisoft"] {
            for name in self.list(id)? {
                let dir = self.profile_dir(id, &name)?;
                let version = dir.join("format.txt");
                files::check(&version)?;
                if version.try_exists()? {
                    match fs::read(version)?.as_slice() {
                        b"3" => continue,
                        b"2" if !has_plain_files(&dir, true, 0)? => continue,
                        b"1" | b"2" => (),
                        _ => return Err(Error::OutdatedProfile(name)),
                    }
                }
                let data = Snapshot::legacy(&dir, id == "riot")?;
                self.profile_batch(id, &name)?
                    .run(|tx| data.save(&tx.staged(0)))?;
            }
        }
        files::write(&marker, b"3")?;
        Ok(())
    }

    pub fn enabled_launchers(&self) -> Result<Vec<String>> {
        let file = self.root.join(LAUNCHERS);
        files::check(&file)?;
        let mut ids = Vec::new();
        if file.try_exists()? {
            for id in fs::read_to_string(file)?.lines().map(str::trim) {
                if Self::provider(id).is_ok() && !ids.iter().any(|i| i == id) {
                    ids.push(id.to_owned());
                }
            }
        } else {
            for p in crate::all_providers() {
                if !self.list(p.id())?.is_empty() {
                    ids.push(p.id().to_owned());
                }
            }
        }
        Ok(ids)
    }

    pub fn set_enabled_launchers(&self, ids: &[String]) -> Result<()> {
        let _guard = self.lock()?;
        let mut text = String::new();
        for id in ids {
            Self::provider(id)?;
            text.push_str(id);
            text.push('\n');
        }
        files::write(&self.root.join(LAUNCHERS), text)?;
        Ok(())
    }

    pub fn list(&self, id: &str) -> Result<Vec<String>> {
        let path = self.profiles(id)?;
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        let mut names = vec![];
        for item in fs::read_dir(path)? {
            let item = item?;
            files::entry(&item.path())?;
            if !item.file_type()?.is_dir() {
                continue;
            }
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| Error::InvalidSnapshot)?;
            validate_name(&name)?;
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    pub fn diagnose(&self) -> Result<PathBuf> {
        let _guard = self.lock()?;
        log::report(self)
    }

    fn marker(&self, id: &str) -> Result<PathBuf> {
        Self::provider(id)?;
        let path = self.root.join("current").join(format!("{id}.txt"));
        files::check(&path)?;
        Ok(path)
    }

    /// Indication du dernier choix local uniquement, jamais une preuve d'identité.
    pub fn current(&self, id: &str) -> Option<String> {
        if !files::entry(&self.root.join("current")).ok()? {
            return None;
        }
        let name = fs::read_to_string(self.marker(id).ok()?).ok()?;
        self.profile_dir(id, &name).ok()?.is_dir().then_some(name)
    }

    fn set_current(&self, id: &str, name: Option<&str>) -> Result<()> {
        let path = self.marker(id)?;
        if let Some(name) = name {
            validate_name(name)?;
            files::write(&path, name)?;
        } else if path.try_exists()? {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    pub fn save_current(&self, p: &dyn Provider, name: &str) -> Result<()> {
        self.save(p, name, false)
    }

    /// Réservé au remplacement explicitement confirmé dans l'interface ou la CLI.
    pub fn replace_current(&self, p: &dyn Provider, name: &str) -> Result<()> {
        self.save(p, name, true)
    }

    fn save(&self, p: &dyn Provider, name: &str, replace: bool) -> Result<()> {
        let _guard = self.lock()?;
        let dest = self.profile_dir(p.id(), name)?;
        let tx = self.profile_batch(p.id(), name)?;
        tx.recover()?;
        if dest.try_exists()? && !replace {
            return Err(Error::AlreadyExists(name.into()));
        }
        let disconnected = || Error::NotLoggedIn(p.display_name().into());
        if p.account_based() {
            let account = Zeroizing::new(p.remembered_account().ok_or_else(disconnected)?);
            tx.run(|batch| {
                let tmp = batch.staged(0);
                fs::create_dir(&tmp)?;
                files::create(&tmp.join(ACCOUNT), crypto::protect(account.as_bytes())?)?;
                files::create(&tmp.join("format.txt"), b"2")?;
                if read_account(&tmp)? != account {
                    return Err(Error::InvalidSnapshot);
                }
                Ok(())
            })?;
        } else {
            let items = p.session_items()?;
            let live = live_batch(p, &items)?;
            if live.pending()? {
                process::ensure_closed(p.processes())?;
                live.recover()?;
            }
            let data = Snapshot::capture(&items)?;
            data.require_files(p.required_files())?;
            if !p.has_session() {
                return Err(disconnected());
            }
            tx.run(|batch| data.save(&batch.staged(0)))?;
        }
        self.set_current(p.id(), Some(name))
    }

    /// Une modification peut être un renouvellement de session ou un autre compte.
    /// Ne jamais l'attribuer automatiquement au dernier nom sélectionné.
    fn keep_changes(&self, p: &dyn Provider, items: &[SessionItem], live: &Snapshot) -> Result<()> {
        let Some(cur) = self.current(p.id()) else {
            return Ok(());
        };
        if !p.has_session() {
            return Ok(());
        }
        live.validate(items)?;
        live.require_files(p.required_files())?;
        let old = self.profile_dir(p.id(), &cur)?;
        if Snapshot::load(&old, items).is_ok_and(|s| &s == live) {
            return Ok(());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let name = format!("Secours {stamp}");
        if self.profile_dir(p.id(), &name)?.try_exists()? {
            return Err(Error::AlreadyExists(name));
        }
        self.profile_batch(p.id(), &name)?
            .run(|tx| live.save(&tx.staged(0)))
    }

    pub fn switch_to(&self, p: &dyn Provider, name: &str) -> Result<()> {
        self.change(p, Some(name))
    }
    pub fn new_account(&self, p: &dyn Provider) -> Result<()> {
        self.change(p, None)
    }

    fn change(&self, p: &dyn Provider, name: Option<&str>) -> Result<()> {
        let _guard = self.lock()?;
        let src = name
            .map(|name| {
                self.profile_batch(p.id(), name)?.recover()?;
                let src = self.profile_dir(p.id(), name)?;
                if !src.is_dir() {
                    return Err(Error::ProfileNotFound {
                        provider: p.id().into(),
                        name: name.into(),
                    });
                }
                Ok(src)
            })
            .transpose()?;
        let (target, args) = p.launch_target();
        process::validate_target(p.id(), &target, &args)?;
        if p.account_based() {
            let account = src.as_deref().map(read_account).transpose()?;
            process::close(p)?;
            if let Some(account) = account {
                p.select_account(&account)?;
            } else {
                p.clear_session()?;
            }
        } else {
            let items = p.session_items()?;
            let next = src
                .as_deref()
                .map(|dir| Snapshot::load(dir, &items))
                .transpose()?;
            if let Some(data) = &next {
                data.require_files(p.required_files())?;
            }
            let batch = live_batch(p, &items)?;
            process::close(p)?;
            batch.recover()?;
            let live = Snapshot::live(&items)?;
            self.keep_changes(p, &items, &live)?;
            batch.run(|tx| {
                for (i, it) in items.iter().enumerate() {
                    let stage = tx.staged(i);
                    next.as_ref().unwrap_or(&live).stage(it.key, &stage)?;
                    if next.is_some() && p.preserve_settings() && !stage.try_exists()? {
                        live.stage(it.key, &stage)?;
                        if stage.try_exists()? {
                            p.prepare_login(&stage)?;
                        }
                    } else if next.is_none() && stage.try_exists()? {
                        p.prepare_login(&stage)?;
                    }
                }
                process::ensure_closed(p.processes())?;
                if !p.games().is_empty() {
                    process::ensure_closed(p.games())?;
                }
                Ok(())
            })?;
        }
        self.set_current(p.id(), name)?;
        process::launch(p.id(), &target, &args).map_err(|e| {
            io::Error::other(format!(
            "session préparée, mais lancement impossible ({e}). Ouvre le launcher manuellement."
        ))
        })?;
        Ok(())
    }

    pub fn delete(&self, id: &str, name: &str) -> Result<()> {
        let _guard = self.lock()?;
        let tx = self.profile_batch(id, name)?;
        tx.recover()?;
        let dir = self.profile_dir(id, name)?;
        if !dir.is_dir() {
            return Err(Error::ProfileNotFound {
                provider: id.into(),
                name: name.into(),
            });
        }
        tx.run(|_| Ok(()))?;
        if self.current(id).is_none() {
            self.set_current(id, None)?;
        }
        Ok(())
    }
}

fn live_batch(p: &dyn Provider, items: &[SessionItem]) -> Result<Batch> {
    let parent = items
        .first()
        .and_then(|it| it.path.parent())
        .ok_or(Error::InvalidSnapshot)?;
    let dir = parent.join(format!(".account-switcher-{}", p.id()));
    Ok(Batch::new(
        dir,
        items.iter().map(|it| it.path.clone()).collect(),
    ))
}

fn read_account(dir: &Path) -> Result<Zeroizing<String>> {
    let file = dir.join(ACCOUNT);
    files::check(&file)?;
    if fs::metadata(&file)?.len() > 65536 {
        return Err(Error::InvalidSnapshot);
    }
    let account = String::from_utf8(crypto::unprotect(&fs::read(file)?)?)
        .map_err(|_| Error::InvalidSnapshot)?;
    if account.trim().is_empty() || account.chars().any(char::is_control) {
        return Err(Error::InvalidSnapshot);
    }
    Ok(Zeroizing::new(account))
}

fn validate_name(name: &str) -> Result<()> {
    if name.starts_with(".as-")
        || files::component(name).is_err()
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.'))
    {
        return Err(Error::InvalidName(name.to_owned()));
    }
    Ok(())
}

fn has_plain_files(dir: &Path, root: bool, depth: u32) -> io::Result<bool> {
    if depth > 64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    for child in fs::read_dir(dir)? {
        let path = child?.path();
        files::entry(&path)?;
        if path.is_dir() {
            if has_plain_files(&path, false, depth + 1)? {
                return Ok(true);
            }
        } else if !(root && path.file_name().is_some_and(|n| n == "format.txt"))
            && !path.extension().is_some_and(|n| n == "dpapi")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SessionItem;

    struct Fake(PathBuf);
    impl Provider for Fake {
        fn id(&self) -> &'static str {
            "epic"
        }
        fn display_name(&self) -> &'static str {
            "Fake"
        }
        fn session_items(&self) -> Result<Vec<SessionItem>> {
            Ok(vec![
                SessionItem {
                    key: "session.ini",
                    path: self.0.join("session.ini"),
                    required: false,
                },
                SessionItem {
                    key: "Data",
                    path: self.0.join("Data"),
                    required: false,
                },
            ])
        }

        fn processes(&self) -> &'static [&'static str] {
            &[]
        }
        fn launch_target(&self) -> (String, Vec<String>) {
            ("simulation".into(), vec![])
        }
        fn clear_session(&self) -> Result<()> {
            Ok(())
        }
    }

    struct FakeAccounts(std::cell::RefCell<Option<String>>);
    impl Provider for FakeAccounts {
        fn id(&self) -> &'static str {
            "steam"
        }
        fn display_name(&self) -> &'static str {
            "FakeAcc"
        }
        fn session_items(&self) -> Result<Vec<SessionItem>> {
            Ok(vec![])
        }

        fn processes(&self) -> &'static [&'static str] {
            &[]
        }
        fn launch_target(&self) -> (String, Vec<String>) {
            ("simulation".into(), vec![])
        }
        fn clear_session(&self) -> Result<()> {
            *self.0.borrow_mut() = None;
            Ok(())
        }
        fn account_based(&self) -> bool {
            true
        }
        fn remembered_account(&self) -> Option<String> {
            self.0.borrow().clone()
        }
        fn select_account(&self, a: &str) -> Result<()> {
            *self.0.borrow_mut() = Some(a.into());
            Ok(())
        }
    }

    #[test]
    fn account_based_save() {
        let tmp = std::env::temp_dir().join(format!("as-test-acc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let store = Store::open(&tmp).unwrap();
        let p = FakeAccounts(std::cell::RefCell::new(None));
        assert!(matches!(
            store.save_current(&p, "a"),
            Err(Error::NotLoggedIn(_))
        ));
        *p.0.borrow_mut() = Some("compte_a".into());
        store.save_current(&p, "a").unwrap();
        let prof = store.profile_dir("steam", "a").unwrap();
        assert!(prof.join("account.txt.dpapi").exists());
        assert!(!fs::read(prof.join("account.txt.dpapi"))
            .unwrap()
            .windows(8)
            .any(|w| w == b"compte_a"));
        *p.0.borrow_mut() = Some("compte_b".into());
        store.save_current(&p, "b").unwrap();
        let acc = |name: &str| {
            let dir = store.profile_dir("steam", name).unwrap();
            String::from_utf8(
                crypto::unprotect(&fs::read(dir.join("account.txt.dpapi")).unwrap()).unwrap(),
            )
            .unwrap()
        };
        assert_eq!(acc("a"), "compte_a");
        // la bascule choisit le bon compte (lancement factice ignoré)
        store.switch_to(&p, "a").unwrap();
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
        assert_eq!(store.enabled_launchers().unwrap(), vec!["riot"]);
        store
            .set_enabled_launchers(&["epic".into(), "riot".into()])
            .unwrap();
        assert_eq!(store.enabled_launchers().unwrap(), vec!["epic", "riot"]);
        store.set_enabled_launchers(&[]).unwrap();
        assert!(store.enabled_launchers().unwrap().is_empty());
        // Première utilisation : rien.
        let fresh = Store::open(tmp.join("neuf")).unwrap();
        assert!(fresh.enabled_launchers().unwrap().is_empty());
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
        assert_eq!(store.list("epic").unwrap(), vec!["compte1"]);
        // rien en clair dans la sauvegarde
        let prof = store.profile_dir("epic", "compte1").unwrap();
        assert!(!prof.join("session.ini").exists());
        assert!(prof.join("session.ini.dpapi").exists());
        assert!(prof.join("Data/a.yaml.dpapi").exists());
        assert!(!prof.join("Data/a.yaml").exists());

        fs::write(live.join("session.ini"), "compte2").unwrap();
        fs::write(live.join("Data/a.yaml"), "c2").unwrap();
        fs::write(live.join("Data/extra"), "x").unwrap();
        store.switch_to(&p, "compte1").unwrap();
        assert_eq!(
            fs::read_to_string(live.join("session.ini")).unwrap(),
            "compte1"
        );
        assert_eq!(fs::read_to_string(live.join("Data/a.yaml")).unwrap(), "c1");
        assert!(!live.join("Data/extra").exists());

        store.delete("epic", "compte1").unwrap();

        // Simuler le tout premier démarrage sur ces profils.
        // migration d'un ancien profil Riot (v0.1)
        let old = tmp.join("store/profiles/riot/ancien");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("RiotGamesPrivateSettings.yaml"), "tok").unwrap();
        fs::remove_file(store.root().join("migration-v3.complete")).unwrap();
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
