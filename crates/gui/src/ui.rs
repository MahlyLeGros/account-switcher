//! Interface graphique : barre latérale par launcher, cartes de comptes,
//! assistant d'ajout en deux étapes, barre d'état avec indicateur d'activité.

use std::sync::mpsc;

use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, Vec2};
use switcher_core::{all_providers, Store};

use crate::Action;

// Palette accordée au logo (violet -> bleu).
const BG: Color32 = Color32::from_rgb(15, 16, 32);
const SIDEBAR: Color32 = Color32::from_rgb(21, 23, 43);
const CARD: Color32 = Color32::from_rgb(28, 31, 56);
const CARD_HOVER: Color32 = Color32::from_rgb(36, 40, 70);
const BORDER: Color32 = Color32::from_rgb(46, 50, 84);
const TEXT: Color32 = Color32::from_rgb(232, 234, 246);
const MUTED: Color32 = Color32::from_rgb(140, 145, 180);
const VIOLET: Color32 = Color32::from_rgb(124, 58, 237);
const BLUE: Color32 = Color32::from_rgb(37, 99, 235);
const GREEN: Color32 = Color32::from_rgb(34, 197, 94);
const RED: Color32 = Color32::from_rgb(239, 68, 68);

struct LauncherView {
    id: &'static str,
    name: &'static str,
    accent: Color32,
    profiles: Vec<String>,
    current: Option<String>,
    /// Icône lue dans le launcher installé (None si introuvable).
    icon: Option<egui::TextureHandle>,
}

/// Assistant « Ajouter un compte ».
#[derive(PartialEq)]
enum AddStep {
    Closed,
    /// Étape 1 : expliquer, puis ouvrir l'écran de connexion.
    Intro,
    /// Étape 2 : donner un nom au compte connecté et sauvegarder.
    Name,
}

pub struct App {
    launchers: Vec<LauncherView>,
    selected: usize,
    add: AddStep,
    new_name: String,
    confirm_delete: Option<String>,
    status: Option<(bool, String)>,
    busy: Option<(String, mpsc::Receiver<String>)>,
    logo: egui::TextureHandle,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        apply_theme(ctx);
        if let Ok(s) = Store::open_default() {
            switcher_core::log::line(format!(
                "##### Démarrage AccountSwitcher {} — profils dans {}",
                env!("CARGO_PKG_VERSION"),
                s.root().display()
            ));
            std::thread::spawn(move || {
                for p in all_providers() {
                    s.diagnose(p.as_ref());
                }
            });
        }
        let logo = ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../assets/icon64.rgba")),
            egui::TextureOptions::LINEAR,
        );
        let launchers = all_providers()
            .iter()
            .map(|p| LauncherView {
                id: p.id(),
                name: p.display_name(),
                accent: if p.id() == "riot" { Color32::from_rgb(235, 0, 41) } else { Color32::from_rgb(200, 200, 210) },
                profiles: Vec::new(),
                current: None,
                icon: p.icon_source().and_then(|exe| {
                    let rgba = crate::icon::exe_icon_rgba(&exe, 64)?;
                    Some(ctx.load_texture(
                        format!("icon-{}", p.id()),
                        egui::ColorImage::from_rgba_unmultiplied([64, 64], &rgba),
                        egui::TextureOptions::LINEAR,
                    ))
                }),
            })
            .collect();
        let mut app = Self {
            launchers,
            selected: 0,
            add: AddStep::Closed,
            new_name: String::new(),
            confirm_delete: None,
            status: None,
            busy: None,
            logo,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        let Ok(store) = Store::open_default() else { return };
        for v in &mut self.launchers {
            v.profiles = store.list(v.id).unwrap_or_default();
            v.current = store.current(v.id);
        }
    }

    fn start(&mut self, ctx: &egui::Context, action: Action) {
        let v = &self.launchers[self.selected];
        let (id, label) = (v.id, action.busy_label(v.name));
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(action.run(id));
            ctx.request_repaint();
        });
        self.busy = Some((label, rx));
        self.confirm_delete = None;
    }

    fn poll(&mut self) {
        let Some((_, rx)) = &self.busy else { return };
        let msg = match rx.try_recv() {
            Ok(m) => m,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => "Erreur : l'action s'est arrêtée sans résultat.".into(),
        };
        let ok = !msg.starts_with("Erreur");
        self.status = Some((ok, msg));
        self.busy = None;
        self.refresh();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        let busy = self.busy.is_some();
        let mut action: Option<Action> = None;

        // ---------- Barre latérale ----------
        egui::SidePanel::left("nav")
            .exact_width(210.0)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new(&self.logo).fit_to_exact_size(Vec2::splat(34.0)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Account").strong().size(16.0).color(TEXT));
                        ui.label(RichText::new("Switcher").size(13.0).color(MUTED));
                    });
                });
                ui.add_space(24.0);
                ui.label(RichText::new("LAUNCHERS").size(11.0).color(MUTED));
                ui.add_space(6.0);
                for i in 0..self.launchers.len() {
                    let v = &self.launchers[i];
                    let selected = i == self.selected;
                    let resp = nav_item(ui, v.name, v.icon.as_ref(), v.profiles.len(), v.accent, selected);
                    if resp.clicked() && !selected {
                        self.selected = i;
                        self.add = AddStep::Closed;
                        self.confirm_delete = None;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).size(11.0).color(MUTED));
                    ui.label(RichText::new("100 % local · aucune connexion réseau").size(11.0).color(MUTED));
                });
            });

        // ---------- Barre d'état ----------
        egui::TopBottomPanel::bottom("status")
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| match (&self.busy, &self.status) {
                    (Some((label, _)), _) => {
                        ui.add(egui::Spinner::new().color(VIOLET));
                        ui.label(RichText::new(label).color(TEXT));
                    }
                    (None, Some((ok, msg))) => {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 4.0, if *ok { GREEN } else { RED });
                        ui.label(RichText::new(msg).color(TEXT));
                    }
                    (None, None) => {
                        ui.label(RichText::new("Prêt.").color(MUTED));
                    }
                });
            });

        // ---------- Contenu ----------
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                let v = &self.launchers[self.selected];
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(v.name).size(26.0).strong().color(TEXT));
                        let sub = match &v.current {
                            Some(c) => format!("Compte actif : {c}"),
                            None => "Aucun compte actif connu".into(),
                        };
                        ui.label(RichText::new(sub).color(MUTED));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            if primary_button(ui, "+  Ajouter un compte").clicked() {
                                self.add = AddStep::Intro;
                                self.new_name.clear();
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
                                        "1. Ouvre l'écran de connexion de {} sans déconnecter le compte actuel.\n\
                                         2. Connecte-toi en cochant « rester connecté ».\n\
                                         3. Reviens ici pour donner un nom au compte.",
                                        v.name
                                    )).color(MUTED));
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        if primary_button(ui, "Ouvrir l'écran de connexion").clicked() {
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
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        let edit = ui.add(
                                            egui::TextEdit::singleline(&mut self.new_name)
                                                .hint_text("Pseudo du compte")
                                                .desired_width(220.0)
                                                .margin(Margin::symmetric(10, 7)),
                                        );
                                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        let name = self.new_name.trim().to_string();
                                        let can = !name.is_empty();
                                        if ui.add_enabled_ui(can, |ui| primary_button(ui, "Sauvegarder")).inner.clicked()
                                            || (enter && can)
                                        {
                                            action = Some(Action::Save(name));
                                            self.add = AddStep::Closed;
                                        }
                                        if ghost_button(ui, "Annuler").clicked() {
                                            self.add = AddStep::Closed;
                                        }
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
                        for name in v.profiles.clone() {
                            let active = v.current.as_deref() == Some(name.as_str());
                            card(ui, false, |ui| {
                                ui.horizontal(|ui| {
                                    avatar(ui, &name, active);
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.add_space(2.0);
                                        ui.label(RichText::new(&name).size(16.0).strong().color(TEXT));
                                        if active {
                                            ui.label(RichText::new("Connecté").size(12.0).color(GREEN));
                                        } else {
                                            ui.label(RichText::new("Sauvegardé").size(12.0).color(MUTED));
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if self.confirm_delete.as_deref() == Some(name.as_str()) {
                                            if danger_button(ui, "Supprimer").clicked() {
                                                action = Some(Action::Delete(name.clone()));
                                            }
                                            if ghost_button(ui, "Annuler").clicked() {
                                                self.confirm_delete = None;
                                            }
                                            ui.label(RichText::new("Supprimer ce compte ?").color(MUTED));
                                        } else {
                                            if ghost_button(ui, "🗑").on_hover_text("Supprimer").clicked() {
                                                self.confirm_delete = Some(name.clone());
                                            }
                                            if active {
                                                ui.label(RichText::new("Actif").color(MUTED));
                                            } else if primary_button(ui, "Basculer").clicked() {
                                                action = Some(Action::Switch(name.clone()));
                                            }
                                        }
                                    });
                                });
                            });
                            ui.add_space(10.0);
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Astuce : ne clique jamais sur « Se déconnecter » dans le launcher, ça invalide le compte sauvegardé.")
                                .size(11.5)
                                .color(MUTED),
                        );
                    });
                });
            });

        if let Some(a) = action {
            self.start(ctx, a);
        }
    }
}

// ---------- Composants ----------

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
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
    });
}

fn card<R>(ui: &mut egui::Ui, highlight: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let stroke = if highlight { Stroke::new(1.5_f32, VIOLET) } else { Stroke::new(1.0_f32, BORDER) };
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
    let hue = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.55, 0.75, 1.0).into();
    let p = ui.painter();
    p.circle_filled(rect.center(), 22.0, color);
    if active {
        p.circle_stroke(rect.center(), 23.5, Stroke::new(2.0_f32, GREEN));
    }
    let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    p.text(rect.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(20.0), Color32::WHITE);
}

fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let fill = if ui.is_enabled() { lerp(VIOLET, BLUE, 0.35) } else { BORDER };
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8)),
    )
}

fn ghost_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(TEXT))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .corner_radius(CornerRadius::same(8)),
    )
}

fn danger_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(RED)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8)),
    )
}

fn nav_item(
    ui: &mut egui::Ui,
    name: &str,
    icon: Option<&egui::TextureHandle>,
    count: usize,
    accent: Color32,
    selected: bool,
) -> egui::Response {
    let h = if icon.is_some() { 56.0 } else { 40.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), egui::Sense::click());
    let p = ui.painter();
    let bg = if selected {
        CARD_HOVER
    } else if resp.hovered() {
        CARD
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, CornerRadius::same(10), bg);
    if selected {
        let bar = egui::Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 8.0), Vec2::new(3.0, 24.0));
        p.rect_filled(bar, CornerRadius::same(2), VIOLET);
    }
    match icon {
        // Logo du launcher à la place du nom.
        Some(tex) => {
            let r = egui::Rect::from_center_size(rect.left_center() + Vec2::new(36.0, 0.0), Vec2::splat(40.0));
            let tint = if selected || resp.hovered() { Color32::WHITE } else { Color32::from_gray(170) };
            p.image(tex.id(), r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
        }
        None => {
            p.circle_filled(rect.left_center() + Vec2::new(18.0, 0.0), 5.0, accent);
            p.text(
                rect.left_center() + Vec2::new(32.0, 0.0),
                egui::Align2::LEFT_CENTER,
                name,
                egui::FontId::proportional(14.5),
                if selected { TEXT } else { MUTED },
            );
        }
    }
    p.text(
        rect.right_center() - Vec2::new(12.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        count.to_string(),
        egui::FontId::proportional(12.5),
        MUTED,
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if icon.is_some() { resp.on_hover_text(name) } else { resp }
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
