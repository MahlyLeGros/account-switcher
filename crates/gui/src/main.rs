// Pas de fenêtre console en build release sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;


use switcher_core::{tf, Provider, Store};

fn run_action(store:&Store,provider:&dyn Provider,name:Option<&str>)->Result<(),String>{
    match name{Some(n)=>store.switch_to(provider,n),None=>store.new_account(provider)}.map_err(|e|e.to_string())
}

fn main() -> eframe::Result {
    #[cfg(windows)]
    switcher_core::process::riot_restart::dispatch();
    #[cfg(windows)]
    switcher_core::process::enable_epic_auto_close();
    // Supprime l'ancienne version laissée par une mise à jour.
    switcher_core::update::cleanup();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Account Switcher")
            .with_inner_size([920.0, 600.0])
            .with_min_inner_size([620.0, 200.0])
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
    let r = eframe::run_native(
        "Account Switcher",
        options,
        Box::new(|cc| {
            frame::setup(cc);
            // Roblox : garde le verrou « une seule instance » pour permettre
            // plusieurs fenêtres (bouton « Ouvrir une session »).
            switcher_core::providers::roblox::hold_singleton();
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    );
    // Mise à jour : la nouvelle version démarre une fois cette fenêtre fermée.
    switcher_core::update::relaunch_pending();
    r
}

/// Une action lancée depuis l'interface, exécutée dans un thread à part
/// pour que la fenêtre reste réactive.
pub(crate) enum Action {
    Switch(String),
    NewAccount,
    Save(String,bool),
    Delete(String),
    /// Roblox : nouvelle fenêtre avec ce compte, sans fermer l'actuelle.
    RobloxWindow(String),
}

impl Action {
    pub(crate) fn busy_label(&self, launcher: &str) -> String {
        match self {
            Action::Switch(n) => tf!("{launcher}: switching to \"{n}\"…", "{launcher} : bascule vers « {n} »…"),
            Action::NewAccount => tf!("{launcher}: preparing a new account…", "{launcher} : préparation d'un nouveau compte…"),
            Action::Save(n,_) => tf!("Saving \"{n}\"…", "Sauvegarde de « {n} »…"),
            Action::Delete(n) => tf!("Deleting \"{n}\"…", "Suppression de « {n} »…"),
            Action::RobloxWindow(n) => tf!("Opening a new Roblox session for \"{n}\"…", "Ouverture d'une nouvelle session Roblox pour « {n} »…"),
        }
    }

    /// Exécute l'action et renvoie (réussite, message de statut).
    pub(crate) fn run(self, provider_id: &str) -> (bool, String) {
        let result = (|| -> Result<String, String> {
            let store = Store::open_default().map_err(|e| e.to_string())?;
            let provider = Store::provider(provider_id).map_err(|e| e.to_string())?;
            let name = provider.display_name();
            match self {
                Action::Switch(n) => {
                    run_action(&store, provider.as_ref(), Some(&n))?;
                    Ok(tf!("{name}: \"{n}\" selected.", "{name} : « {n} » sélectionné."))
                }
                Action::NewAccount => {
                    run_action(&store, provider.as_ref(), None)?;
                    Ok(tf!("{name}: sign in to the new account, then save it here.", "{name} : connecte-toi au nouveau compte, puis sauvegarde-le ici."))
                }
                Action::Save(n,replace) => {
                    (if replace {store.replace_current(provider.as_ref(),&n)} else {store.save_current(provider.as_ref(), &n)}).map_err(|e| e.to_string())?;
                    Ok(tf!("\"{n}\" saved.", "« {n} » sauvegardé."))
                }
                Action::Delete(n) => {
                    store.delete(provider.id(), &n).map_err(|e| e.to_string())?;
                    Ok(tf!("\"{n}\" deleted.", "« {n} » supprimé."))
                }
                Action::RobloxWindow(n) => {
                    if switcher_core::providers::roblox::open_extra_window(&store, &n)? {
                        Ok(tf!(
                            "Roblox had to restart once to allow several sessions. Opening \"{n}\"; the next ones will open alongside.",
                            "Roblox a dû redémarrer une fois pour autoriser plusieurs sessions. Ouverture de « {n} » ; les suivantes s'ouvriront à côté."
                        ))
                    } else {
                        Ok(tf!("Roblox: new session opening for \"{n}\".", "Roblox : nouvelle session en cours d'ouverture pour « {n} »."))
                    }
                }
            }
        })();
        match result {
            Ok(m) => (true, m),
            Err(e) => (false, tf!("Error: {e}", "Erreur : {e}")),
        }
    }
}

mod frame;
mod icon;
mod ui;
use ui::App;
