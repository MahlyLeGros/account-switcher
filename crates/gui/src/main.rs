// Pas de fenêtre console en build release sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use switcher_core::Store;

struct StartupError(String);

impl eframe::App for StartupError {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(root, |ui| {
            ui.heading("Impossible d’ouvrir les profils");
            ui.label(&self.0);
            ui.label(
                "Vérifie les fichiers et ferme les autres instances, puis relance l’application.",
            );
        });
    }
}
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Account Switcher")
            .with_inner_size([860.0, 560.0])
            .with_min_inner_size([640.0, 420.0])
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/icon64.rgba").to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Account Switcher",
        options,
        Box::new(|cc| {
            Ok(match Store::open_default() {
                Ok(store) => Box::new(App::new(&cc.egui_ctx, store)) as Box<dyn eframe::App>,
                Err(e) => Box::new(StartupError(e.to_string())),
            })
        }),
    )
}

/// Une action lancée depuis l'interface, exécutée dans un thread à part
/// pour que la fenêtre reste réactive.
pub(crate) enum Action {
    Switch(String),
    NewAccount,
    Save(String, bool),
    Diagnose,
    Delete(String),
}

impl Action {
    pub(crate) fn busy_label(&self, launcher: &str) -> String {
        match self {
            Action::Switch(n) => format!("{launcher} : bascule vers « {n} »…"),
            Action::NewAccount => format!("{launcher} : préparation d'un nouveau compte…"),
            Action::Save(n, _) => format!("Sauvegarde de « {n} »…"),
            Action::Diagnose => "Préparation du diagnostic…".into(),
            Action::Delete(n) => format!("Suppression de « {n} »…"),
        }
    }

    pub(crate) fn run(self, store: &Store, provider_id: &str) -> switcher_core::Result<String> {
        let provider = Store::provider(provider_id)?;
        let name = provider.display_name();
        let p = provider.as_ref();
        match self {
            Action::Switch(n) => {
                store.switch_to(p, &n)?;
                Ok(format!(
                    "{name} · Profil « {n} » sélectionné. Vérifie la connexion dans le launcher."
                ))
            }
            Action::NewAccount => {
                store.new_account(p)?;
                if p.id() == "battlenet" {
                    Ok(
                        "Dans Battle.net, choisis « Ajouter un compte », puis sauvegarde-le ici."
                            .into(),
                    )
                } else {
                    Ok(format!(
                        "{name} · Connecte-toi au nouveau compte, puis sauvegarde-le ici."
                    ))
                }
            }
            Action::Save(n, replace) => {
                if replace {
                    store.replace_current(p, &n)?;
                } else {
                    store.save_current(p, &n)?;
                }
                Ok(format!("« {n} » sauvegardé."))
            }
            Action::Delete(n) => {
                store.delete(p.id(), &n)?;
                Ok(format!("« {n} » supprimé."))
            }
            Action::Diagnose => Ok(format!(
                "Diagnostic enregistré dans {}",
                store.diagnose()?.display()
            )),
        }
    }
}
mod icon;
mod ui;
use ui::App;
