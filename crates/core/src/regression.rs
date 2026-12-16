use crate::{Provider, Result, SessionItem, Store};
use std::{fs, os::windows::fs::OpenOptionsExt, path::PathBuf};

struct Sim(PathBuf, tempfile::TempDir);

impl Provider for Sim {
    fn id(&self) -> &'static str {
        "epic"
    }
    fn display_name(&self) -> &'static str {
        "Simulation"
    }
    fn session_items(&self) -> Result<Vec<SessionItem>> {
        Ok(vec![
            SessionItem {
                key: "Data",
                path: self.0.join("Data"),
                required: true,
            },
            SessionItem {
                key: "options",
                path: self.0.join("options"),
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
        unreachable!()
    }
    fn has_session(&self) -> bool {
        self.0.join("Data/etat").is_file()
    }
}

fn initialiser(cas: &str) -> (Store, Sim) {
    let temp = tempfile::Builder::new().prefix(cas).tempdir().unwrap();
    let base = temp.path();
    let sim = Sim(base.join("actif"), temp);
    fs::create_dir_all(sim.0.join("Data")).unwrap();
    let s = Store::open(sim.1.path().join("stockage")).unwrap();
    fs::write(sim.0.join("Data/etat"), "A").unwrap();
    s.save_current(&sim, "A").unwrap();
    (s, sim)
}

fn copie(s: &Store, nom: &str) -> PathBuf {
    s.root()
        .join("profiles/epic")
        .join(nom)
        .join("Data/etat.dpapi")
}

fn lire(s: &Store, nom: &str) -> Option<String> {
    let bytes = fs::read(copie(s, nom)).ok()?;
    String::from_utf8(crate::crypto::unprotect(&bytes).ok()?).ok()
}

fn creer_b(s: &Store, p: &Sim) {
    fs::write(p.0.join("Data/etat"), "B").unwrap();
    s.save_current(p, "B").unwrap();
}

#[test]
fn temoin_bascule_normale() {
    let (s, p) = initialiser("temoin");
    creer_b(&s, &p);
    s.switch_to(&p, "A").unwrap();
    assert_eq!(fs::read_to_string(p.0.join("Data/etat")).unwrap(), "A");
    assert_eq!(lire(&s, "B").as_deref(), Some("B"));
}

#[test]
fn echec_de_lecture_preserve_la_sauvegarde() {
    let (s, p) = initialiser("verrou");
    assert_eq!(lire(&s, "A").as_deref(), Some("A"));
    let _verrou = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(p.0.join("Data/etat"))
        .unwrap();
    let err = s.replace_current(&p, "A").unwrap_err();
    eprintln!("Échec de sauvegarde simulé, {err}");
    assert_eq!(lire(&s, "A").as_deref(), Some("A"));
}

#[test]
fn copie_illisible_preserve_la_session_active() {
    let (s, p) = initialiser("illisible");
    creer_b(&s, &p);
    fs::write(copie(&s, "A"), b"copie fictive illisible").unwrap();
    let err = s.switch_to(&p, "A").unwrap_err();
    eprintln!("Échec de restauration simulé, {err}");
    assert_eq!(
        fs::read_to_string(p.0.join("Data/etat")).ok().as_deref(),
        Some("B")
    );
}

#[test]
fn une_option_absente_ne_traverse_pas_les_profils() {
    let (s, p) = initialiser("options");
    fs::write(p.0.join("options"), "B").unwrap();
    creer_b(&s, &p);
    s.switch_to(&p, "A").unwrap();
    let principal = fs::read_to_string(p.0.join("Data/etat")).unwrap();
    let option = fs::read_to_string(p.0.join("options")).ok();
    assert_eq!((principal, option), ("A".into(), None));
}

#[test]
fn un_element_obligatoire_manquant_bloque_la_bascule() {
    let (s, p) = initialiser("partiel");
    fs::write(p.0.join("options"), "A").unwrap();
    s.replace_current(&p, "A").unwrap();
    fs::write(p.0.join("options"), "B").unwrap();
    creer_b(&s, &p);
    let a = s.root().join("profiles/epic/A/Data");
    fs::rename(a, p.0.join("copie-incomplete")).unwrap();
    let r = s.switch_to(&p, "A");
    let principal = fs::read_to_string(p.0.join("Data/etat")).unwrap();
    let option = fs::read_to_string(p.0.join("options")).unwrap();
    assert_eq!(
        (r.is_err(), principal, option),
        (true, "B".into(), "B".into())
    );
}

#[test]
fn un_changement_manuel_ne_remplace_pas_le_profil_precedent() {
    let (s, p) = initialiser("manuel");
    creer_b(&s, &p);
    fs::write(p.0.join("Data/etat"), "C").unwrap();
    s.switch_to(&p, "A").unwrap();
    assert_eq!(lire(&s, "B").as_deref(), Some("B"));
    let names = s.list(p.id()).unwrap();
    assert_eq!(names, ["A", "B"]);
}

#[test]
fn refus_des_noms_ambigus_et_du_launcher_inconnu() {
    let (store, p) = initialiser("noms");
    for name in [
        "",
        "..",
        ".",
        "a/b",
        "aux",
        "COM1.txt",
        "LPT²",
        "A.",
        " A",
        "A ",
        "profil:bis",
    ] {
        assert!(store.save_current(&p, name).is_err());
        assert!(store.delete(p.id(), name).is_err());
        assert!(store.switch_to(&p, name).is_err());
    }
    assert!(matches!(
        store.delete("inconnu", "A"),
        Err(crate::Error::UnknownProvider(_))
    ));
    assert!(store.list("inconnu").is_err());
    fs::write(store.root().join("current/epic.txt"), "invalide.").unwrap();
    assert!(store.current("epic").is_none());
    assert_eq!(lire(&store, "A").as_deref(), Some("A"));
}

#[test]
fn collision_de_casse_exige_un_accord() {
    let (s, p) = initialiser("collision");
    fs::write(p.0.join("Data/etat"), "B").unwrap();
    assert!(matches!(
        s.save_current(&p, "a"),
        Err(crate::Error::AlreadyExists(_))
    ));
    assert_eq!(lire(&s, "A").as_deref(), Some("A"));
    s.replace_current(&p, "A").unwrap();
    assert_eq!(lire(&s, "A").as_deref(), Some("B"));
}

#[test]
fn verrou_exclusif_et_liberation() {
    let (store, _p) = initialiser("verrou-exclusif");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(store.root().join("store.lock"))
        .unwrap();
    file.try_lock().unwrap();
    assert!(matches!(Store::open(store.root()), Err(crate::Error::Busy)));
    assert!(matches!(store.delete("epic", "A"), Err(crate::Error::Busy)));
    drop(file);
    Store::open(store.root()).unwrap();
    assert_eq!(lire(&store, "A").as_deref(), Some("A"));
}

#[test]
fn manifeste_detecte_une_copie_partielle_avant_le_remplacement() {
    let (s, p) = initialiser("manifeste");
    fs::write(p.0.join("Data/annexe"), "extra").unwrap();
    s.replace_current(&p, "A").unwrap();
    fs::remove_file(copie(&s, "A").with_file_name("annexe.dpapi")).unwrap();
    creer_b(&s, &p);
    assert!(matches!(
        s.switch_to(&p, "A"),
        Err(crate::Error::InvalidSnapshot)
    ));
    assert_eq!(fs::read(p.0.join("Data/etat")).unwrap(), b"B");
    assert_eq!(s.current("epic").as_deref(), Some("B"));
}

#[test]
fn lecture_du_format_2_sans_repli_sur_du_clair() {
    let (s, p) = initialiser("compatibilite");
    let dir = s.root().join("profiles/epic/A");
    fs::remove_file(dir.join("manifest.dpapi")).unwrap();
    fs::write(dir.join("format.txt"), "2").unwrap();
    creer_b(&s, &p);
    s.switch_to(&p, "A").unwrap();
    assert_eq!(fs::read(p.0.join("Data/etat")).unwrap(), b"A");
    fs::write(dir.join("Data/annexe"), "clair").unwrap();
    assert!(s.switch_to(&p, "A").is_err());
}

#[test]
fn anciennes_copies_masquees() {
    let (s, p) = initialiser("legacy");
    let name = "Secours 1797445145865";
    let dir = s.root().join("profiles/epic").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("test"), "intact").unwrap();
    s.save_current(&p, "Secours famille").unwrap();
    assert_eq!(s.list(p.id()).unwrap(), ["A", "Secours famille"]);
    assert!(s.replace_current(&p, name).is_err());
    assert_eq!(fs::read(dir.join("test")).unwrap(), b"intact");
}

#[test]
fn bascules_sans_copie_automatique() {
    let (s, p) = initialiser("copies");
    creer_b(&s, &p);
    for changed in ["C", "D"] {
        fs::write(p.0.join("Data/etat"), changed).unwrap();
        s.switch_to(&p, "A").unwrap();
        s.switch_to(&p, "B").unwrap();
    }
    assert_eq!(s.list(p.id()).unwrap(), ["A", "B"]);
    assert_eq!(
        fs::read_dir(s.root().join("profiles/epic"))
            .unwrap()
            .count(),
        2
    );
    assert_eq!(lire(&s, "B").as_deref(), Some("B"));
}
