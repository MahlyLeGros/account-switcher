// Pas de fenêtre console en build release sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;


use switcher_core::{Provider, Store};

/// Mise à jour locale : si `AccountSwitcher-update.exe` est posé à côté de
/// l'exe, on le met à la place de `AccountSwitcher.exe` et on relance. Windows
/// permet de renommer un exe en cours d'exécution, pas de l'écraser.
/// Supprime aussi les anciennes versions numérotées (`AccountSwitcher-0.x.exe`).
/// Retourne vrai si l'appli vient de se relancer et doit quitter.
fn self_update() -> bool {
    use switcher_core::log;
    let Ok(exe) = std::env::current_exe() else { return false };
    let Some(dir) = exe.parent() else { return false };
    let main = dir.join("AccountSwitcher.exe");
    let update = dir.join("AccountSwitcher-update.exe");
    let old = dir.join("AccountSwitcher.old.exe");
    let _ = std::fs::remove_file(&old);

    if update.exists() {
        let r = (|| -> std::io::Result<()> {
            if main.exists() {
                std::fs::rename(&main, &old)?;
            }
            std::fs::rename(&update, &main)?;
            std::process::Command::new(&main).spawn()?;
            Ok(())
        })();
        log::line(format!("mise à jour : {r:?}"));
        if r.is_ok() {
            return true;
        }
    }

    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let numbered = name.starts_with("AccountSwitcher-")
                && name.ends_with(".exe")
                && name != "AccountSwitcher-update.exe";
            if numbered && e.path() != exe {
                let r = std::fs::remove_file(e.path());
                log::line(format!("ancienne version {name} supprimée : {r:?}"));
            }
        }
    }
    false
}

/// Mode « assistant admin » : `AccountSwitcher.exe --switch <launcher> <profil>`
/// ou `--new-account <launcher>`, sans fenêtre. Code 0 = OK.
fn helper_mode() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let store = Store::open_default().ok()?;
    let r = match args.get(1).map(String::as_str) {
        Some("--switch") if args.len() >= 4 => {
            Store::provider(&args[2]).and_then(|p| store.switch_to(p.as_ref(), &args[3]))
        }
        Some("--new-account") if args.len() >= 3 => {
            Store::provider(&args[2]).and_then(|p| store.new_account(p.as_ref()))
        }
        _ => return None,
    };
    Some(if r.is_ok() { 0 } else { 1 })
}

/// Bascule : directe, ou via une copie admin pour les launchers qui l'exigent.
fn run_action(store: &Store, provider: &dyn Provider, name: Option<&str>) -> Result<(), String> {
    if !provider.needs_admin() {
        return match name {
            Some(n) => store.switch_to(provider, n),
            None => store.new_account(provider),
        }
        .map_err(|e| e.to_string());
    }
    let args: Vec<&str> = match name {
        Some(n) => vec!["--switch", provider.id(), n],
        None => vec!["--new-account", provider.id()],
    };
    match switcher_core::process::run_self_elevated(&args) {
        Ok(0) => Ok(()),
        Ok(99) => Err("autorisation administrateur refusée, rien n'a été modifié.".into()),
        Ok(c) => Err(format!("échec (code {c}), détails dans log.txt.")),
        Err(e) => Err(e.to_string()),
    }
}

fn main() -> eframe::Result {
    if let Some(code) = helper_mode() {
        std::process::exit(code);
    }
    if self_update() {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Account Switcher")
            .with_inner_size([920.0, 600.0])
            .with_min_inner_size([620.0, 420.0])
            // Barre de titre dessinée par l'appli (voir ui.rs).
            .with_decorations(false)
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon64.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        vsync: true,
        ..Default::default()
    };
    eframe::run_native(
        "Account Switcher",
        options,
        Box::new(|cc| {
            frame::setup(cc);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    )
}

/// Une action lancée depuis l'interface, exécutée dans un thread à part
/// pour que la fenêtre reste réactive.
pub(crate) enum Action {
    Switch(String),
    NewAccount,
    Save(String),
    Delete(String),
}

impl Action {
    pub(crate) fn busy_label(&self, launcher: &str) -> String {
        match self {
            Action::Switch(n) => format!("{launcher} : bascule vers « {n} »…"),
            Action::NewAccount => format!("{launcher} : préparation d'un nouveau compte…"),
            Action::Save(n) => format!("Sauvegarde de « {n} »…"),
            Action::Delete(n) => format!("Suppression de « {n} »…"),
        }
    }

    /// Exécute l'action et renvoie le message de statut.
    pub(crate) fn run(self, provider_id: &str) -> String {
        let result = (|| -> Result<String, String> {
            let store = Store::open_default().map_err(|e| e.to_string())?;
            let provider = Store::provider(provider_id).map_err(|e| e.to_string())?;
            let name = provider.display_name();
            match self {
                Action::Switch(n) => {
                    run_action(&store, provider.as_ref(), Some(&n))?;
                    Ok(format!("{name} : « {n} » est maintenant actif."))
                }
                Action::NewAccount => {
                    run_action(&store, provider.as_ref(), None)?;
                    Ok(format!("{name} : connecte-toi au nouveau compte, puis sauvegarde-le ici."))
                }
                Action::Save(n) => {
                    store.save_current(provider.as_ref(), &n).map_err(|e| e.to_string())?;
                    Ok(format!("« {n} » sauvegardé."))
                }
                Action::Delete(n) => {
                    store.delete(provider.id(), &n).map_err(|e| e.to_string())?;
                    Ok(format!("« {n} » supprimé."))
                }
            }
        })();
        result.unwrap_or_else(|e| format!("Erreur : {e}"))
    }
}

mod frame;
mod icon;
mod ui;
use ui::App;
