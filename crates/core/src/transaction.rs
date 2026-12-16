//! Remplacement réversible d'un groupe de fichiers ou dossiers sur un même volume.
//! Aucune cible n'est lue depuis le disque : le provider fournit toujours les chemins.
use crate::{files, Result};
use sha2::{Digest, Sha256};
use std::{fs, io, path::PathBuf};

pub(crate) struct Batch {
    dir: PathBuf,
    targets: Vec<PathBuf>,
}

impl Batch {
    pub fn new(dir: PathBuf, targets: Vec<PathBuf>) -> Self {
        Self { dir, targets }
    }

    pub fn pending(&self) -> io::Result<bool> {
        files::check(&self.dir)?;
        self.dir.try_exists()
    }

    fn plan(&self) -> Vec<u8> {
        let mut digest = Sha256::new();
        for path in &self.targets {
            digest.update(path.as_os_str().as_encoded_bytes());
            digest.update([0]);
        }
        digest.finalize().to_vec()
    }

    pub fn staged(&self, i: usize) -> PathBuf {
        self.dir.join(format!("{i}.new"))
    }
    fn old(&self, i: usize) -> PathBuf {
        self.dir.join(format!("{i}.old"))
    }
    fn absent(&self, i: usize) -> PathBuf {
        self.dir.join(format!("{i}.absent"))
    }

    // Un retour arrière interrompu peut être repris sans effacer l'original déjà restauré.
    fn rollback(&self) -> io::Result<()> {
        for (i, dest) in self.targets.iter().enumerate().rev() {
            files::check(dest)?;
            let old = self.old(i);
            let staged = self.staged(i);
            if old.try_exists()? || self.absent(i).try_exists()? {
                if dest.try_exists()? {
                    if staged.try_exists()? {
                        return Err(io::Error::other(
                            "conflit de restauration, copie de secours préservée",
                        ));
                    }
                    fs::rename(dest, staged)?;
                }
                if old.try_exists()? {
                    fs::rename(old, dest)?;
                }
            }
        }
        Ok(())
    }

    pub fn recover(&self) -> io::Result<()> {
        if !self.pending()? {
            return Ok(());
        }
        files::tree(&self.dir)?;
        if fs::read(self.dir.join("plan"))? != self.plan() {
            return Err(io::Error::other("transaction inconnue, fichiers conservés"));
        }
        if self.dir.join("applying").try_exists()? && !self.dir.join("committed").try_exists()? {
            self.rollback()?;
        }
        // Détacher le journal avant nettoyage pour ne jamais rejouer un journal à moitié effacé.
        let parent = self.dir.parent().unwrap();
        let trash = tempfile::Builder::new()
            .prefix(".as-clean-")
            .tempdir_in(parent)?;
        fs::rename(&self.dir, trash.path().join("batch"))?;
        trash.close()
    }

    fn apply(&self) -> io::Result<()> {
        for dest in &self.targets {
            files::tree(dest)?;
        }
        files::create(&self.dir.join("applying"), [])?;
        for (i, dest) in self.targets.iter().enumerate() {
            let staged = self.staged(i);
            if dest.try_exists()? {
                fs::rename(dest, self.old(i))?;
            } else {
                files::create(&self.absent(i), [])?;
            }
            if staged.try_exists()? {
                files::mkdir(dest.parent().unwrap())?;
                fs::rename(staged, dest)?;
            }
        }

        Ok(())
    }

    pub fn run(&self, prepare: impl FnOnce(&Self) -> Result<()>) -> Result<()> {
        self.run_checked(prepare, || Ok(()))
    }

    pub fn run_checked(
        &self,
        prepare: impl FnOnce(&Self) -> Result<()>,
        finish: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.recover()?;
        let parent = self.dir.parent().unwrap();
        files::mkdir(parent)?;
        let tmp = tempfile::Builder::new()
            .prefix(".as-init-")
            .tempdir_in(parent)?;
        files::create(&tmp.path().join("plan"), self.plan())?;
        fs::rename(tmp.path(), &self.dir)?;
        let result = (|| -> Result<()> {
            prepare(self)?;
            self.apply()?;
            finish()?;
            files::create(&self.dir.join("committed"), [])?;
            Ok(())
        })();
        self.recover()?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_launcher_restores_original_riot_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("Data");
        fs::create_dir(&data).unwrap();
        fs::write(data.join("state"), "original").unwrap();
        let tx = Batch::new(tmp.path().join(".account-switcher-riot"), vec![data.clone()]);
        let result = tx.run_checked(
            |staging| {
                fs::create_dir(staging.staged(0))?;
                fs::write(staging.staged(0).join("state"), "replacement")?;
                Ok(())
            },
            || {
                assert_eq!(fs::read(data.join("state"))?, b"replacement");
                Err(io::Error::from_raw_os_error(1223).into())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(data.join("state")).unwrap(), b"original");
        assert!(!tx.pending().unwrap());
    }

    #[test]
    fn rollback_after_interruption_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let targets = vec![base.join("a"), base.join("b"), base.join("c")];
        let tx = Batch::new(base.join("pending"), targets.clone());
        fs::create_dir(&tx.dir).unwrap();
        fs::write(tx.dir.join("plan"), tx.plan()).unwrap();
        fs::write(tx.dir.join("applying"), []).unwrap();
        fs::write(tx.old(0), "original").unwrap();
        fs::write(&targets[0], "nouveau").unwrap();
        fs::write(tx.absent(1), []).unwrap();
        fs::write(&targets[1], "nouveau").unwrap();
        fs::write(tx.old(2), "ancien").unwrap();
        fs::write(tx.staged(2), "nouveau").unwrap();
        tx.rollback().unwrap();
        tx.recover().unwrap();
        tx.recover().unwrap();
        assert_eq!(fs::read(&targets[0]).unwrap(), b"original");
        assert!(!targets[1].exists());
        assert_eq!(fs::read(&targets[2]).unwrap(), b"ancien");
        assert!(!tx.dir.exists());
    }

    #[test]
    fn committed_change_survives_interrupted_cleanup() {
        let base = tempfile::tempdir().unwrap();
        let target = base.path().join("live");
        let tx = Batch::new(base.path().join("pending"), vec![target.clone()]);
        fs::create_dir(&tx.dir).unwrap();
        fs::write(tx.dir.join("plan"), tx.plan()).unwrap();
        fs::write(&target, "a").unwrap();
        fs::write(tx.staged(0), "b").unwrap();
        tx.apply().unwrap();
        fs::write(tx.dir.join("committed"), []).unwrap();
        tx.recover().unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"b");
    }

    #[test]
    fn unknown_journal_is_preserved() {
        let base = tempfile::tempdir().unwrap();
        let tx = Batch::new(base.path().join("pending"), vec![base.path().join("x")]);
        fs::create_dir(&tx.dir).unwrap();
        fs::write(tx.dir.join("plan"), "inconnu").unwrap();
        assert!(tx.recover().is_err());
        assert!(tx.dir.exists());
    }

    #[cfg(windows)]
    #[test]
    fn locked_second_file_rolls_back_first_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let targets = vec![temp.path().join("a"), temp.path().join("b")];
        let tx = Batch::new(temp.path().join("pending"), targets.clone());
        for dest in &targets {
            fs::write(dest, b"original").unwrap();
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&targets[1])
            .unwrap();
        let r = tx.run(|tx| {
            for i in 0..2 {
                fs::write(tx.staged(i), b"nouveau")?;
            }
            Ok(())
        });
        assert!(r.is_err());
        drop(lock);
        for dest in &targets {
            assert_eq!(fs::read(dest).unwrap(), b"original");
        }
        assert!(!tx.dir.exists());
    }
}
