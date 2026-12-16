//! Interface graphique : barre latérale par launcher, cartes de comptes,
//! assistant d'ajout en deux étapes, barre d'état avec indicateur d'activité.

use std::sync::mpsc;

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Vec2,
};
use switcher_core::{all_providers, Store};

use crate::Action;

// Palette accordée au logo (violet -> bleu).
const BG: Color32 = Color32::from_rgb(15, 16, 32);
const SIDEBAR: Color32 = Color32::from_rgb(21, 23, 43);
const CARD: Color32 = Color32::from_rgb(28, 31, 56);
const CARD_HOVER: Color32 = Color32::from_rgb(36, 40, 70);
const BORDER: Color32 = Color32::from_rgb(78, 84, 130);
const FOCUS: Color32 = Color32::from_rgb(167, 139, 250);
const TEXT: Color32 = Color32::from_rgb(232, 234, 246);
const MUTED: Color32 = Color32::from_rgb(140, 145, 180);
const VIOLET: Color32 = Color32::from_rgb(124, 58, 237);
const BLUE: Color32 = Color32::from_rgb(37, 99, 235);
const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const RED: Color32 = Color32::from_rgb(220, 38, 38);

struct LauncherView {
    id: &'static str,
    name: &'static str,
    accent: Color32,
    profiles: Vec<String>,
    current: Option<String>,
    /// Icône lue dans le launcher installé (None si introuvable).
    icon: Option<egui::TextureHandle>,
    /// Launcher détecté sur ce PC.
    installed: bool,
}

/// Assistant « Ajouter un compte ».
#[derive(PartialEq)]
enum AddStep {
    Closed,
    /// Étape 1 : expliquer, puis ouvrir l'écran de connexion.
    Intro,
    /// Étape 2 : donner un nom au compte connecté et sauvegarder.
    Name,
    Overwrite,
}

pub struct App {
    store: Store,
    /// Tous les launchers connus de l'appli.
    launchers: Vec<LauncherView>,
    /// Ceux affichés dans la barre latérale (indices dans `launchers`), dans l'ordre.
    shown: Vec<usize>,
    /// Launcher ouvert (indice dans `launchers`).
    selected: Option<usize>,
    /// Écran « Ajouter un launcher » ouvert.
    picker: bool,
    add: AddStep,
    new_name: String,
    confirm_delete: Option<String>,
    status: Option<(bool, String)>,
    busy: Option<(
        String,
        mpsc::Receiver<switcher_core::Result<String>>,
        std::time::Instant,
    )>,
    logo: egui::TextureHandle,
}

impl App {
    pub fn new(ctx: &egui::Context, store: Store) -> Self {
        Self::with_icons(ctx, store, |p| p.icon_source())
    }

    fn with_icons(
        ctx: &egui::Context,
        store: Store,
        icon_source: impl Fn(&dyn switcher_core::Provider) -> Option<std::path::PathBuf>,
    ) -> Self {
        apply_theme(ctx);
        let logo = ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [64, 64],
                include_bytes!("../assets/icon64.rgba"),
            ),
            egui::TextureOptions::LINEAR,
        );
        let launchers = all_providers()
            .iter()
            .map(|p| {
                let src = icon_source(p.as_ref());
                LauncherView {
                    id: p.id(),
                    name: p.display_name(),
                    accent: match p.id() {
                        "riot" => Color32::from_rgb(235, 0, 41),
                        "steam" => Color32::from_rgb(102, 192, 244),
                        "battlenet" => Color32::from_rgb(20, 140, 255),
                        "ubisoft" => Color32::from_rgb(120, 100, 255),
                        _ => Color32::from_rgb(200, 200, 210),
                    },
                    profiles: Vec::new(),
                    current: None,
                    installed: src.is_some(),
                    icon: src.and_then(|exe| {
                        let rgba = crate::icon::exe_icon_rgba(&exe, 64)?;
                        Some(ctx.load_texture(
                            format!("icon-{}", p.id()),
                            egui::ColorImage::from_rgba_unmultiplied([64, 64], &rgba),
                            egui::TextureOptions::LINEAR,
                        ))
                    }),
                }
            })
            .collect();
        let mut app = Self {
            store,
            launchers,
            shown: Vec::new(),
            selected: None,
            picker: false,
            add: AddStep::Closed,
            new_name: String::new(),
            confirm_delete: None,
            status: None,
            busy: None,
            logo,
        };
        match app.store.enabled_launchers() {
            Ok(ids) => {
                for id in ids {
                    if let Some(i) = app.launchers.iter().position(|v| v.id == id) {
                        app.shown.push(i);
                    }
                }
            }
            Err(e) => app.status = Some((false, e.to_string())),
        }
        app.selected = app.shown.first().copied();
        app.picker = app.shown.is_empty();
        app.refresh();
        app
    }

    fn save_shown(&mut self) {
        let ids: Vec<String> = self
            .shown
            .iter()
            .map(|&i| self.launchers[i].id.to_string())
            .collect();
        let r = self.store.set_enabled_launchers(&ids);
        if let Err(e) = r {
            self.status = Some((
                false,
                format!("Erreur : liste des launchers non enregistrée ({e})"),
            ));
        }
    }

    fn add_launcher(&mut self, i: usize) {
        if !self.shown.contains(&i) {
            self.shown.push(i);
            self.save_shown();
        }
        self.selected = Some(i);
        self.picker = false;
        self.add = AddStep::Closed;
        self.confirm_delete = None;
    }

    fn remove_launcher(&mut self, i: usize) {
        self.shown.retain(|&x| x != i);
        self.save_shown();
        if self.selected == Some(i) {
            self.selected = self.shown.first().copied();
        }
        if self.shown.is_empty() {
            self.picker = true;
        }
        self.status = Some((
            true,
            format!(
                "{} retiré de la barre. Ses comptes restent sauvegardés.",
                self.launchers[i].name
            ),
        ));
    }

    fn refresh(&mut self) {
        for v in &mut self.launchers {
            match self.store.list(v.id) {
                Ok(names) => v.profiles = names,
                Err(err) => self.status = Some((false, err.to_string())),
            }
            v.current = self.store.current(v.id);
        }
    }

    fn start(&mut self, ctx: &egui::Context, action: Action) {
        let Some(sel) = self.selected else { return };
        let v = &self.launchers[sel];
        let (id, label) = (v.id, action.busy_label(v.name));
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let store = self.store.clone();
        std::thread::spawn(move || {
            let _ = tx.send(action.run(&store, id));
            ctx.request_repaint();
        });
        self.busy = Some((label, rx, std::time::Instant::now()));
        self.confirm_delete = None;
    }

    fn poll(&mut self) {
        let Some((_, rx, _)) = &self.busy else { return };
        let result = match rx.try_recv() {
            Ok(Ok(m)) => (true, m),
            Ok(Err(err)) => (false, err.to_string()),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                (false, "Action interrompue sans résultat.".into())
            }
        };
        if !result.0 && self.add == AddStep::Name {
            self.add = AddStep::Intro;
        }
        self.status = Some(result);
        self.busy = None;
        self.refresh();
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(root);
    }
}

impl App {
    fn draw(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        self.poll();
        let busy = self.busy.is_some();
        let mut action: Option<Action> = None;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.add = AddStep::Closed;
            self.confirm_delete = None;
        }

        // ---------- Barre latérale (compacte : logos seuls) ----------
        egui::Panel::left("nav")
            .exact_size(88.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(root, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(40.0)))
                        .on_hover_text("Account Switcher : 100 % local, sans connexion réseau");
                    ui.add_space(20.0);
                    let mut remove = None;
                    for &i in &self.shown {
                        let v = &self.launchers[i];
                        let selected = !self.picker && Some(i) == self.selected;
                        let resp = nav_item(
                            ui,
                            v.name,
                            v.icon.as_ref(),
                            v.profiles.len(),
                            v.accent,
                            selected,
                        );
                        if resp.clicked() && !selected {
                            self.selected = Some(i);
                            self.picker = false;
                            self.add = AddStep::Closed;
                            self.confirm_delete = None;
                        }
                        resp.context_menu(|ui| {
                            if ui
                                .add_enabled(!busy, egui::Button::new("Retirer de la barre"))
                                .clicked()
                            {
                                remove = Some(i);
                                ui.close();
                            }
                            ui.label(
                                RichText::new("Les comptes restent sauvegardés.")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(i) = remove {
                        self.remove_launcher(i);
                    }
                    if add_tile(ui, self.picker).clicked() && !self.picker {
                        self.picker = true;
                        self.add = AddStep::Closed;
                        self.confirm_delete = None;
                    }
                });
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(12.0)
                            .color(MUTED),
                    );
                });
            });

        // ---------- Barre d'état ----------
        egui::Panel::bottom("status")
            .frame(
                Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(Margin::symmetric(16, 8)),
            )
            .show(root, |ui| {
                // Pas de roue qui clignote pour les actions quasi instantanées.
                let show_busy = self
                    .busy
                    .as_ref()
                    .filter(|(_, _, t)| t.elapsed().as_millis() >= 250);
                if let Some((_, _, t)) = &self.busy {
                    if t.elapsed().as_millis() < 250 {
                        ctx.request_repaint_after(std::time::Duration::from_millis(260));
                    }
                }
                ui.horizontal(|ui| {
                    if self.selected.is_some()
                        && !busy
                        && ui.small_button("Diagnostic local").clicked()
                    {
                        action = Some(Action::Diagnose);
                    }
                    match (show_busy, &self.status) {
                        (Some((label, _, _)), _) => {
                            ui.add(egui::Spinner::new().color(VIOLET));
                            ui.label(RichText::new(label).color(TEXT));
                        }
                        (None, Some((ok, msg))) => {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                rect.center(),
                                4.0,
                                if *ok { GREEN } else { RED },
                            );
                            ui.label(RichText::new(msg).color(TEXT));
                        }
                        (None, _) if self.busy.is_some() => {
                            ui.label(RichText::new(" ").color(MUTED));
                        }
                        (None, None) => {
                            ui.label(RichText::new("Prêt.").color(MUTED));
                        }
                    }
                });
            });

        // ---------- Contenu ----------
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(24)))
            .show(root, |ui| {
                let sel = match self.selected {
                    Some(s) if !self.picker => s,
                    _ => {
                        if let Some(i) = self.picker_view(ui) {
                            self.add_launcher(i);
                        }
                        return;
                    }
                };
                let v = &self.launchers[sel];
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(v.name).size(26.0).strong().color(TEXT));
                        let sub = match &v.current {
                            Some(c) => format!("Dernier profil sélectionné · {c}"),
                            None => "Aucun profil sélectionné".into(),
                        };
                        ui.label(RichText::new(sub).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if primary_button(ui, "+  Ajouter un compte").clicked() {
                                self.add = AddStep::Intro;
                                self.new_name.clear();
                                self.confirm_delete = None;
                            }
                        });
                    });
                });
                ui.add_space(18.0);

                ui.add_enabled_ui(!busy, |ui| {
                    // Assistant d'ajout
                    if self.add != AddStep::Closed {
                        card(ui, true, |ui| {
                            match self.add {
                                AddStep::Intro => {
                                    ui.label(RichText::new("Ajouter un compte").strong().size(16.0).color(TEXT));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(format!(
                                        "1. Ouvre {} et choisis l’ajout d’un compte si nécessaire.\n\
                                         2. Connecte-toi en cochant « rester connecté ».\n\
                                         3. Reviens ici pour donner un nom au compte.",
                                        v.name
                                    )).color(MUTED));
                                    ui.add_space(12.0);
                                    ui.horizontal(|ui| {
                                        if primary_button(ui, "Ouvrir le launcher").clicked() {
                                            action = Some(Action::NewAccount);
                                            self.add = AddStep::Name;
                                        }
                                        if ghost_button(ui, "Déjà connecté : passer").clicked() {
                                            self.add = AddStep::Name;
                                        }
                                        if ghost_button(ui, "Annuler").clicked() {
                                            self.add = AddStep::Closed;
                                        }
                                    });
                                }
                                AddStep::Name => {
                                    ui.label(RichText::new("Nommer le compte connecté").strong().size(16.0).color(TEXT));
                                    ui.add_space(4.0);
                                    ui.label(RichText::new(format!(
                                        "Une fois connecté dans {}, donne-lui un nom et sauvegarde.",
                                        v.name
                                    )).color(MUTED));
                                    ui.add_space(12.0);
                                    ui.label(RichText::new("Nom du compte").strong().color(TEXT));
                                    ui.horizontal(|ui| {
                                        let edit = ui.add(
                                            egui::TextEdit::singleline(&mut self.new_name)
                                                .hint_text("ex. : Malesteak")
                                                .desired_width(220.0)
                                                .margin(Margin::symmetric(10, 7)),
                                        );
                                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let name = self.new_name.trim().to_string();
                                        let can = !name.is_empty();
                                        if ui.add_enabled_ui(can, |ui| primary_button(ui, "Sauvegarder")).inner.clicked()
                                            || (enter && can)
                                        {
                                            if v.profiles.iter().any(|existing| existing.to_lowercase()==name.to_lowercase()){
                                                self.new_name=name;
                                                self.add=AddStep::Overwrite;
                                            }else{
                                                action=Some(Action::Save(name,false));
                                                self.add=AddStep::Closed;
                                            }
                                        }
                                        if ghost_button(ui, "Annuler").clicked() {
                                            self.add = AddStep::Closed;
                                        }
                                    });
                                }
                                AddStep::Overwrite => {
                                    ui.label(format!("Remplacer la sauvegarde « {} » par la session actuelle ?",self.new_name));
                                    ui.horizontal(|ui|{
                                        if danger_button(ui,"Remplacer").clicked(){
                                            action=Some(Action::Save(self.new_name.clone(),true));
                                            self.add=AddStep::Closed;
                                        }
                                        if ghost_button(ui,"Renommer").clicked(){self.add=AddStep::Name;}
                                        if ghost_button(ui,"Annuler").clicked(){self.add=AddStep::Closed;}
                                    });
                                }
                                AddStep::Closed => {}
                            }
                        });
                        ui.add_space(12.0);
                    }

                    // Liste des comptes
                    if v.profiles.is_empty() && self.add == AddStep::Closed {
                        ui.add_space(40.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Aucun compte sauvegardé").size(18.0).color(TEXT));
                            ui.label(RichText::new("Clique sur « Ajouter un compte » pour commencer.").color(MUTED));
                        });
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        for name in &v.profiles {
                            let active = v.current.as_deref() == Some(name.as_str());
                            card(ui, false, |ui| {
                                ui.horizontal(|ui| {
                                    avatar(ui, name, active);
                                    ui.add_space(8.0);
                                    let confirming = self.confirm_delete.as_deref() == Some(name.as_str());
                                    let reserve = if confirming { 430.0 } else { 190.0 };
                                    ui.vertical(|ui| {
                                        ui.set_max_width((ui.available_width() - reserve).max(80.0));
                                        ui.add_space(2.0);
                                        ui.add(egui::Label::new(RichText::new(name).size(16.0).strong().color(TEXT)).truncate());
                                        if active {
                                            ui.label(RichText::new("Dernier choix").size(12.0).color(GREEN));
                                        } else {
                                            ui.label(RichText::new("Sauvegardé").size(12.0).color(MUTED));
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if confirming {
                                            if danger_button(ui, "Supprimer le compte").clicked() {
                                                action = Some(Action::Delete(name.clone()));
                                            }
                                            if ghost_button(ui, "Garder").clicked() {
                                                self.confirm_delete = None;
                                            }
                                            ui.label(RichText::new("Effacer cette sauvegarde ?").color(TEXT));
                                        } else {
                                            if trash_button(ui, &format!("Supprimer « {name} »")).clicked() {
                                                self.confirm_delete = Some(name.clone());
                                            }
                                            if primary_button(ui, if active {"Recharger"}else{"Basculer"}).clicked(){
                                                action = Some(Action::Switch(name.clone()));
                                            }
                                        }
                                    });
                                });
                            });
                            ui.add_space(8.0);
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Si la session change, une copie « Secours » préserve tes données avant la bascule.")
                                .size(12.5)
                                .color(MUTED),
                        );
                    });
                });
            });

        if let Some(a) = action {
            self.start(&ctx, a);
        }
    }
}

impl App {
    /// Écran « Ajouter un launcher ». Renvoie le launcher choisi.
    fn picker_view(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let mut chosen = None;
        let first = self.shown.is_empty();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let title = if first { "Bienvenue !" } else { "Ajouter un launcher" };
                ui.label(RichText::new(title).size(26.0).strong().color(TEXT));
                let sub = if first {
                    "Choisis le launcher dont tu veux gérer les comptes. Tu pourras en ajouter d'autres avec le + à gauche."
                } else {
                    "Choisis un launcher à ajouter dans la barre de gauche."
                };
                ui.label(RichText::new(sub).color(MUTED));
            });
            if !first {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ghost_button(ui, "Annuler").clicked() {
                        self.picker = false;
                    }
                });
            }
        });
        ui.add_space(18.0);
        let mut available: Vec<usize> = (0..self.launchers.len())
            .filter(|i| !self.shown.contains(i))
            .collect();
        // Les launchers installés d'abord.
        available.sort_by_key(|&i| !self.launchers[i].installed);
        if available.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Tous les launchers sont déjà ajoutés")
                        .size(18.0)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new("D'autres launchers arriveront dans les prochaines versions.")
                        .color(MUTED),
                );
            });
            return None;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for i in available {
                    let v = &self.launchers[i];
                    card(ui, false, |ui| {
                        ui.horizontal(|ui| {
                            launcher_icon(ui, v.name, v.icon.as_ref(), v.accent, 40.0);
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.add_space(2.0);
                                ui.label(RichText::new(v.name).size(16.0).strong().color(TEXT));
                                let mut info = if v.installed {
                                    "Installé sur ce PC".to_string()
                                } else {
                                    "Non détecté sur ce PC".to_string()
                                };
                                if !v.profiles.is_empty() {
                                    let n = v.profiles.len();
                                    info.push_str(&format!(
                                        " · {n} compte{} sauvegardé{}",
                                        if n > 1 { "s" } else { "" },
                                        if n > 1 { "s" } else { "" }
                                    ));
                                }
                                ui.label(RichText::new(info).size(12.0).color(if v.installed {
                                    GREEN
                                } else {
                                    MUTED
                                }));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if primary_button(ui, "Ajouter").clicked() {
                                    chosen = Some(i);
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        chosen
    }
}

// ---------- Composants ----------

/// Logo du launcher, ou son initiale sur une pastille de couleur.
fn launcher_icon(
    ui: &mut egui::Ui,
    name: &str,
    icon: Option<&egui::TextureHandle>,
    accent: Color32,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter();
    match icon {
        Some(tex) => {
            p.image(
                tex.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            p.circle_filled(rect.center(), size / 2.0, accent);
            let initial = name.chars().next().unwrap_or('?').to_string();
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                egui::FontId::proportional(size * 0.5),
                Color32::BLACK,
            );
        }
    }
}

/// Tuile « + » de la barre latérale : ouvre l'écran d'ajout de launcher.
fn add_tile(ui: &mut egui::Ui, selected: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(60.0), egui::Sense::click());
    let p = ui.painter();
    let hot = selected || resp.hovered();
    if selected {
        p.rect_filled(rect, CornerRadius::same(12), CARD_HOVER);
        let bar = egui::Rect::from_min_max(
            rect.left_top() - Vec2::new(12.0, 0.0),
            rect.left_bottom() - Vec2::new(8.0, 0.0),
        );
        p.rect_filled(
            bar,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 3,
                se: 3,
            },
            VIOLET,
        );
    }
    let inner = rect.shrink(10.0);
    let color = if hot { FOCUS } else { BORDER };
    p.rect_stroke(
        inner,
        CornerRadius::same(10),
        Stroke::new(1.5_f32, color),
        egui::StrokeKind::Inside,
    );
    let c = rect.center();
    let col = if hot { Color32::WHITE } else { MUTED };
    p.line_segment(
        [c - Vec2::new(8.0, 0.0), c + Vec2::new(8.0, 0.0)],
        Stroke::new(2.0_f32, col),
    );
    p.line_segment(
        [c - Vec2::new(0.0, 8.0), c + Vec2::new(0.0, 8.0)],
        Stroke::new(2.0_f32, col),
    );
    let label = "Ajouter un launcher";
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .with_focus_ring()
}

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SIDEBAR;
    v.extreme_bg_color = Color32::from_rgb(12, 13, 26);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = VIOLET;
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.interact_size.y = 36.0;
        s.spacing.button_padding = Vec2::new(16.0, 8.0);
    });
}

fn card<R>(ui: &mut egui::Ui, highlight: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let stroke = if highlight {
        Stroke::new(1.5_f32, VIOLET)
    } else {
        Stroke::new(1.0_f32, BORDER)
    };
    Frame::new()
        .fill(CARD)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn avatar(ui: &mut egui::Ui, name: &str, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), egui::Sense::hover());
    let hue = name
        .bytes()
        .fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
        % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.55, 0.75, 1.0).into();
    let p = ui.painter();
    p.circle_filled(rect.center(), 22.0, color);
    if active {
        p.circle_stroke(rect.center(), 23.5, Stroke::new(2.0_f32, GREEN));
    }
    let initial = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(20.0),
        Color32::WHITE,
    );
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let fill = if ui.is_enabled() {
        lerp(VIOLET, BLUE, 0.35)
    } else {
        BORDER
    };
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .with_focus_ring()
}

fn ghost_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(TEXT))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .with_focus_ring()
}

fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(RED)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 36.0)),
    )
    .with_focus_ring()
}

fn nav_item(
    ui: &mut egui::Ui,
    name: &str,
    icon: Option<&egui::TextureHandle>,
    count: usize,
    accent: Color32,
    selected: bool,
) -> egui::Response {
    // Tuile carrée : le logo au centre, le nombre de comptes en pastille.
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(60.0), egui::Sense::click());
    let p = ui.painter();
    let bg = if selected {
        CARD_HOVER
    } else if resp.hovered() {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, CornerRadius::same(12), bg);
    if selected {
        // Barre de sélection sur toute la hauteur de la tuile, collée au bord.
        let bar = egui::Rect::from_min_max(
            rect.left_top() - Vec2::new(12.0, 0.0),
            rect.left_bottom() - Vec2::new(8.0, 0.0),
        );
        p.rect_filled(
            bar,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: 3,
                se: 3,
            },
            VIOLET,
        );
    }
    let icon_rect = egui::Rect::from_center_size(rect.center(), Vec2::splat(36.0));
    match icon {
        Some(tex) => {
            let tint = if selected || resp.hovered() {
                Color32::WHITE
            } else {
                Color32::from_gray(185)
            };
            p.image(
                tex.id(),
                icon_rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                tint,
            );
        }
        None => {
            // Pas d'icône trouvée : initiale du launcher.
            p.circle_filled(rect.center(), 18.0, accent);
            let initial = name.chars().next().unwrap_or('?').to_string();
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                egui::FontId::proportional(18.0),
                Color32::BLACK,
            );
        }
    }
    if count > 0 {
        let c = rect.right_top() + Vec2::new(-10.0, 10.0);
        p.circle_filled(c, 9.0, VIOLET);
        p.text(
            c,
            egui::Align2::CENTER_CENTER,
            count.to_string(),
            egui::FontId::proportional(11.5),
            Color32::WHITE,
        );
    }
    let label = format!(
        "{name} ({count} compte{})",
        if count > 1 { "s" } else { "" }
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, &label));
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .with_focus_ring()
}

trait FocusRing {
    fn with_focus_ring(self) -> Self;
}

impl FocusRing for egui::Response {
    /// Anneau visible quand le contrôle a le focus clavier (Tab).
    fn with_focus_ring(self) -> Self {
        if self.has_focus() {
            self.ctx.layer_painter(self.layer_id).rect_stroke(
                self.rect.expand(2.0),
                CornerRadius::same(10),
                Stroke::new(2.0_f32, FOCUS),
                egui::StrokeKind::Outside,
            );
        }
        self
    }
}

/// Bouton icône « corbeille » dessiné en vecteur (pas d'emoji), avec un nom
/// accessible et une info-bulle.
fn trash_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), egui::Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        if hovered {
            Color32::from_rgb(60, 24, 32)
        } else {
            Color32::TRANSPARENT
        },
        Stroke::new(1.0_f32, if hovered { RED } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    let c = if hovered {
        Color32::from_rgb(252, 165, 165)
    } else {
        MUTED
    };
    let st = Stroke::new(1.6_f32, c);
    let o = rect.center();
    let v = |x: f32, y: f32| o + Vec2::new(x, y);
    p.line_segment([v(-7.0, -5.0), v(7.0, -5.0)], st); // couvercle
    p.line_segment([v(-2.5, -8.0), v(2.5, -8.0)], st); // poignée
    p.line_segment([v(-2.5, -8.0), v(-2.5, -5.0)], st);
    p.line_segment([v(2.5, -8.0), v(2.5, -5.0)], st);
    p.line_segment([v(-5.5, -5.0), v(-4.5, 8.0)], st); // cuve
    p.line_segment([v(5.5, -5.0), v(4.5, 8.0)], st);
    p.line_segment([v(-4.5, 8.0), v(4.5, 8.0)], st);
    p.line_segment([v(-1.8, -2.0), v(-1.5, 5.0)], st);
    p.line_segment([v(1.8, -2.0), v(1.5, 5.0)], st);
    let label = label.to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    resp.on_hover_text(label)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .with_focus_ring()
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn picker_profiles_and_confirmation_render_offscreen() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open(temp.path()).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::with_icons(&ctx, store, |_| None);
        assert!(app.picker);
        let render = |app: &mut App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(860., 560.),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.draw(ui));
            // Le rendu hors écran ne possède pas de backend GPU.
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        render(&mut app);
        app.add_launcher(0);
        app.launchers[0].profiles.push("Test".into());
        render(&mut app);
        app.add = AddStep::Overwrite;
        app.new_name = "Test".into();
        render(&mut app);
        assert!(app.busy.is_none());
    }
}
