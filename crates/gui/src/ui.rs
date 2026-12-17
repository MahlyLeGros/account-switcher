//! Interface graphique : fenêtre sans bordure système, barre de titre maison
//! avec un onglet-icône par launcher, cartes sombres à accent vert, barre
//! d'état en bas. Tout est animé en douceur (survols, onglet actif qui glisse,
//! apparition des cartes, changement de page).

use std::sync::{mpsc, Arc};
use std::time::Instant;

use eframe::egui::{
    self, emath::easing, emath::TSTransform, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id,
    Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, ViewportCommand,
};
use switcher_core::{all_providers, lang::t as tr, tf, Store};

use crate::Action;

#[path = "update_ui.rs"]
mod update_ui;

// ---------- Palette (sombre, accent vert) ----------
const BASE: Color32 = Color32::from_rgb(12, 12, 14);
const SURFACE: Color32 = Color32::from_rgb(26, 26, 27);
const SURFACE_HOVER: Color32 = Color32::from_rgb(31, 31, 33);
const ELEVATED: Color32 = Color32::from_rgb(40, 40, 42);
const INPUT: Color32 = Color32::from_rgb(52, 52, 54);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(46, 47, 48);
const BORDER: Color32 = Color32::from_rgb(64, 65, 66);
const BORDER_FOCUS: Color32 = Color32::from_rgb(96, 97, 98);
const TEXT: Color32 = Color32::from_rgb(230, 232, 232);
const MUTED: Color32 = Color32::from_rgb(188, 190, 190);
const DIM: Color32 = Color32::from_rgb(130, 132, 132);
const ACCENT: Color32 = Color32::from_rgb(25, 168, 48);
const ACCENT_STRONG: Color32 = Color32::from_rgb(40, 200, 64);
const ACCENT_SOFT: Color32 = Color32::from_rgb(26, 104, 42);
const ACCENT_DEEP: Color32 = Color32::from_rgb(20, 58, 28);
const DANGER: Color32 = Color32::from_rgb(232, 92, 82);
const DANGER_SOFT: Color32 = Color32::from_rgb(120, 38, 34);

/// Durées des transitions (secondes).
const FAST: f32 = 0.15;
const PAGE: f32 = 0.30;
/// Verrouillage automatique après ce temps sans activité (mot de passe défini).
const IDLE_LOCK_SECS: u64 = 600;

struct LauncherView {
    id: &'static str,
    name: &'static str,
    accent: Color32,
    profiles: std::sync::Arc<[String]>,
    current: Option<String>,
    /// Icône lue dans le launcher installé (None si introuvable).
    icon: Option<egui::TextureHandle>,
    /// Launcher détecté sur ce PC.
    installed: bool,
}

/// Assistant « Ajouter un compte ».
#[derive(PartialEq, Clone, Copy)]
enum AddStep {
    Closed,
    /// Étape 1 : expliquer, puis ouvrir l'écran de connexion.
    Intro,
    /// Étape 2 : donner un nom au compte connecté et sauvegarder.
    Name,
    Overwrite,
}

/// Clic dans la barre de titre.
enum Nav {
    Select(usize),
    Picker,
    Remove(usize),
}

pub struct App {
    /// Tous les launchers connus de l'appli.
    launchers: Vec<LauncherView>,
    /// Ceux affichés dans la barre de titre (indices dans `launchers`), dans l'ordre.
    shown: Vec<usize>,
    /// Launcher ouvert (indice dans `launchers`).
    selected: Option<usize>,
    /// Écran « Ajouter un launcher » ouvert.
    picker: bool,
    add: AddStep,
    new_name: String,
    /// Donner le focus au champ « nom » à son apparition.
    focus_name: bool,
    /// L'étape 1 a rouvert le launcher sur l'écran de connexion.
    login_opened: bool,
    confirm_delete: Option<String>,
    status: Option<(bool, String)>,
    status_at: Instant,
    busy: Option<(String, mpsc::Receiver<(bool, String)>, Instant)>,
    logo: egui::TextureHandle,
    /// Fenêtre « toujours au premier plan ».
    pinned: bool,
    /// Page affichée et moment où elle l'a été (animation d'entrée).
    page: (bool, Option<usize>),
    page_at: Instant,
    /// Bas du contenu de la page (pour ajuster la hauteur de la fenêtre).
    fit_bottom: Option<f32>,
    /// Mot de passe défini / appli verrouillée.
    has_pw: bool,
    locked: bool,
    /// Page « Mot de passe » ouverte.
    security: bool,
    pw: String,
    pw2: String,
    pw_err: Option<String>,
    focus_pw: bool,
    /// « Mot de passe oublié » : confirmation d'effacement affichée.
    forgot: bool,
    /// Paramètres : formulaire « définir un mot de passe » ouvert.
    pw_setup: bool,
    /// Mot de passe actuel (pour changer / retirer).
    pw_old: String,
    pw_rm: String,
    rm_err: Option<String>,
    /// « Rester connecté » : pas de mot de passe avant l'arrêt, le redémarrage du PC ou la déconnexion.
    keep: bool,
    last_input: Instant,
    /// Mises à jour (vérification GitHub, écran de mise à jour).
    upd: update_ui::Updater,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        install_fonts(ctx);
        apply_theme(ctx);
        if let Ok(s) = Store::open_default() {
            s.load_language();
            switcher_core::log::init(s.root(), s.diagnostic_log());
        }
        let logo = ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], include_bytes!("../assets/icon64.rgba")),
            egui::TextureOptions::LINEAR,
        );
        let launchers = all_providers()
            .iter()
            .map(|p| {
                let src = p.icon_source();
                LauncherView {
                    id: p.id(),
                    name: p.display_name(),
                    accent: match p.id() {
                        "riot" => Color32::from_rgb(235, 0, 41),
                        "steam" => Color32::from_rgb(102, 192, 244),
                        "battlenet" => Color32::from_rgb(20, 140, 255),
                        "ubisoft" => Color32::from_rgb(120, 100, 255),
                        "roblox" => Color32::from_rgb(226, 35, 26),
                        _ => Color32::from_rgb(200, 200, 210),
                    },
                    profiles: Default::default(),
                    current: None,
                    installed: src.is_some(),
                    icon: src
                        .and_then(|exe| crate::icon::exe_icon_rgba(&exe, 64))
                        .or_else(|| builtin_logo(p.id()).map(<[u8]>::to_vec))
                        .map(|rgba| {
                            ctx.load_texture(
                                format!("icon-{}", p.id()),
                                egui::ColorImage::from_rgba_unmultiplied([64, 64], &rgba),
                                egui::TextureOptions::LINEAR,
                            )
                        }),
                }
            })
            .collect();
        let now = Instant::now();
        let mut app = Self {
            launchers,
            shown: Vec::new(),
            selected: None,
            picker: false,
            add: AddStep::Closed,
            new_name: String::new(),
            focus_name: false,
            login_opened: false,
            confirm_delete: None,
            status: None,
            status_at: now,
            busy: None,
            logo,
            pinned: false,
            page: (false, None),
            page_at: now,
            fit_bottom: None,
            has_pw: false,
            locked: false,
            security: false,
            pw: String::new(),
            pw2: String::new(),
            pw_err: None,
            focus_pw: true,
            forgot: false,
            pw_setup: false,
            pw_old: String::new(),
            pw_rm: String::new(),
            rm_err: None,
            keep: false,
            last_input: now,
            upd: update_ui::Updater::new(),
        };
        if let Ok(store) = Store::open_default() {
            app.has_pw = store.has_password();
            app.keep = store.keep_unlocked();
            app.locked = app.has_pw && !store.resume_session();
            for id in store.enabled_launchers().unwrap_or_default() {
                if let Some(i) = app.launchers.iter().position(|v| v.id == id) {
                    app.shown.push(i);
                }
            }
        }
        app.selected = app.shown.first().copied();
        app.picker = app.shown.is_empty();
        app.refresh();
        app
    }

    fn set_status(&mut self, ok: bool, msg: String) {
        self.status = Some((ok, msg));
        self.status_at = Instant::now();
    }

    fn save_shown(&mut self) {
        let ids: Vec<String> = self.shown.iter().map(|&i| self.launchers[i].id.to_string()).collect();
        let r = Store::open_default().and_then(|s| s.set_enabled_launchers(&ids));
        if let Err(e) = r {
            self.set_status(false, tf!("Error: launcher list not saved ({e})", "Erreur : liste des launchers non enregistrée ({e})"));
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
        let lname = self.launchers[i].name;
        let msg = tf!("{lname} removed from the bar. Its accounts stay saved.", "{lname} retiré de la barre. Ses comptes restent sauvegardés.");
        self.set_status(true, msg);
    }

    fn refresh(&mut self) {
        let store=match Store::open_default(){ Ok(store)=>store, Err(e)=>{self.set_status(false,e.to_string());return;} };
        for v in &mut self.launchers {
            v.profiles = store.list(v.id).unwrap_or_default().into();
            v.current = store.current(v.id);
        }
    }

    fn start(&mut self, ctx: &egui::Context, action: Action) {
        let Some(sel) = self.selected else { return };
        let v = &self.launchers[sel];
        let (id, label) = (v.id, action.busy_label(v.name));
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(action.run(id));
            ctx.request_repaint();
        });
        self.busy = Some((label, rx, Instant::now()));
        self.confirm_delete = None;
    }

    fn poll(&mut self) {
        let Some((_, rx, _)) = &self.busy else { return };
        let (ok, msg) = match rx.try_recv() {
            Ok(m) => m,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                (false, tr("Error: the action stopped without a result.", "Erreur : l'action s'est arrêtée sans résultat.").into())
            }
        };
        self.set_status(ok, msg);
        self.busy = None;
        self.refresh();
    }

    fn navigate(&mut self, nav: Nav) {
        if self.locked || self.upd.active() {
            return;
        }
        self.security = false;
        match nav {
            Nav::Select(i) => {
                self.selected = Some(i);
                self.picker = false;
            }
            Nav::Picker => self.picker = true,
            Nav::Remove(i) => self.remove_launcher(i),
        }
        self.add = AddStep::Closed;
        self.confirm_delete = None;
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BASE.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        self.update_tick(ctx);
        let busy = self.busy.is_some();
        let mut action: Option<Action> = None;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.add = AddStep::Closed;
            self.confirm_delete = None;
        }
        // Verrouillage auto après 10 minutes sans activité.
        if ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving()) {
            self.last_input = Instant::now();
        }
        if self.has_pw && !self.locked && !busy && !self.keep {
            if self.last_input.elapsed().as_secs() >= IDLE_LOCK_SECS {
                self.lock_now();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs(30));
            }
        }
        let page = (
            self.picker,
            if self.upd.active() { Some(usize::MAX - 2) } else if self.locked { Some(usize::MAX) } else if self.security { Some(usize::MAX - 1) } else { self.selected },
        );
        if page != self.page {
            self.page = page;
            self.page_at = Instant::now();
        }

        let updating = self.upd.active();
        if let Some(nav) = self.title_bar(ctx, busy || updating) {
            self.navigate(nav);
        }
        self.toast(ctx);
        self.update_notice(ctx);

        // ---------- Contenu ----------
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BASE).inner_margin(Margin::symmetric(18, 16)))
            .show(ctx, |ui| {
                let top = ui.max_rect().top();
                self.fit_bottom = None;
                // Entrée de page : fondu + léger glissement vers le haut.
                let t = progress(ctx, self.page_at, 0.0, PAGE);
                ui.multiply_opacity(t);
                ui.with_visual_transform(TSTransform::from_translation(Vec2::new(0.0, (1.0 - t) * 14.0)), |ui| {
                    if self.upd.active() {
                        self.update_view(ui);
                        return;
                    }
                    if self.locked {
                        self.lock_view(ui);
                        return;
                    }
                    if self.security {
                        self.security_view(ui, busy);
                        return;
                    }
                    let sel = match self.selected {
                        Some(s) if !self.picker => s,
                        _ => {
                            if let Some(i) = self.picker_view(ui) {
                                self.add_launcher(i);
                            }
                            return;
                        }
                    };
                    self.launcher_view(ui, sel, busy, &mut action);
                });
                let bottom = self.fit_bottom.unwrap_or(ui.min_rect().bottom());
                fit_window(ctx, bottom - top + 16.0 + 18.0 + 46.0);
            });

        if let Some(a) = action {
            self.start(ctx, a);
        }
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if !maximized {
            // Fin liseré autour de la fenêtre, comme une bordure système.
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("window-border"))).rect_stroke(
                ctx.screen_rect(),
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            // Sous Windows, les bords sont gérés nativement (voir frame.rs).
            #[cfg(not(windows))]
            resize_edges(ctx);
        }
    }
}

impl App {
    // ---------- Barre de titre ----------
    fn title_bar(&mut self, ctx: &egui::Context, busy: bool) -> Option<Nav> {
        let mut nav = None;
        egui::TopBottomPanel::top("title")
            .exact_height(46.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(if self.locked { BASE } else { SURFACE }))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                // Zone de déplacement de la fenêtre (en dessous des boutons).
                let drag = ui.interact(bar, Id::new("title-drag"), Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag.double_clicked() {
                    let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
                }
                let p = ui.painter().clone();
                // Liseré d'accent sous la barre (vire au vert vif pendant une action).
                let pulse = ctx.animate_bool_with_time_and_easing(Id::new("busy-line"), busy, 0.3, easing::cubic_out);
                if !self.locked {
                    p.rect_filled(
                        Rect::from_min_max(Pos2::new(bar.left(), bar.bottom() - 2.0), bar.right_bottom()),
                        CornerRadius::ZERO,
                        mix(ACCENT, ACCENT_STRONG, pulse),
                    );
                }

                let cy = bar.center().y - 1.0;
                let mut x = bar.left() + 10.0;
                // Écran verrouillé : seulement « réduire » et « fermer ».
                if !self.locked {
                    // Onglets : un par launcher, puis « + ».
                    let tab = Vec2::new(42.0, 34.0);
                    let mut rects = Vec::new();
                    for _ in 0..=self.shown.len() {
                        rects.push(Rect::from_min_size(Pos2::new(x, cy - tab.y / 2.0), tab));
                        x += tab.x + 4.0;
                    }
                    let active = if self.locked || self.security {
                        None
                    } else if self.picker {
                        Some(self.shown.len())
                    } else {
                        self.selected.and_then(|s| self.shown.iter().position(|&i| i == s))
                    };
                    // Pastille de l'onglet actif : glisse d'un onglet à l'autre.
                    if let Some(a) = active {
                        let hx = tween(ctx, Id::new("tab-x"), rects[a].left(), 0.28);
                        let r = Rect::from_min_size(Pos2::new(hx, rects[a].top()), tab);
                        p.rect_filled(r, CornerRadius::same(7), ACCENT_SOFT);
                        bevel(&p, r.shrink(1.0), 6.0, Color32::from_white_alpha(42), Color32::from_black_alpha(70));
                    }
                    for (k, &i) in self.shown.iter().enumerate() {
                        let v = &self.launchers[i];
                        let r = rects[k];
                        let resp = ui.interact(r, Id::new(("tab", v.id)), Sense::click());
                        let is_active = active == Some(k);
                        let h = hover_t(ctx, resp.id, resp.hovered() && !is_active);
                        p.rect_filled(r, CornerRadius::same(7), ELEVATED.gamma_multiply(h));
                        let lift = hover_t(ctx, resp.id.with("lift"), resp.hovered() || is_active);
                        let ir = Rect::from_center_size(r.center(), Vec2::splat(22.0 + 2.0 * lift));
                        match &v.icon {
                            Some(tex) => {
                                let tint = mix(Color32::from_gray(150), Color32::WHITE, lift);
                                p.image(tex.id(), ir, uv(), tint);
                            }
                            None => {
                                p.circle_filled(ir.center(), ir.width() / 2.0, v.accent.gamma_multiply(0.6 + 0.4 * lift));
                                let initial = v.name.chars().next().unwrap_or('?').to_string();
                                text_mid(&p, ir.center(), &initial, semi(12.0), Color32::BLACK);
                            }
                        }
                        let n = v.profiles.len();
                        if n > 0 {
                            let c = r.right_top() + Vec2::new(-6.0, 7.0);
                            p.circle_filled(c, 7.0, if is_active { ACCENT_STRONG } else { INPUT });
                            text_mid(&p, c, &n.to_string(), semi(9.5), Color32::WHITE);
                        }
                        let s_ = if n > 1 { "s" } else { "" };
                        let vn = v.name;
                        let label = tf!("{vn} ({n} account{s_})", "{vn} ({n} compte{s_})");
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_active, &label));
                        let resp = resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).with_focus_ring();
                        if resp.clicked() && !is_active {
                            nav = Some(Nav::Select(i));
                        }
                        resp.context_menu(|ui| {
                            if ui.add_enabled(!busy, egui::Button::new(tr("Remove from the bar", "Retirer de la barre"))).clicked() {
                                nav = Some(Nav::Remove(i));
                                ui.close();
                            }
                            ui.label(RichText::new(tr("Accounts stay saved.", "Les comptes restent sauvegardés.")).size(12.0).color(DIM));
                        });
                    }
                    {
                        let r = rects[self.shown.len()];
                        let resp = ui.interact(r, Id::new("tab-add"), Sense::click());
                        let is_active = self.picker && active.is_some();
                        let h = hover_t(ctx, resp.id, resp.hovered() && !is_active);
                        p.rect_filled(r, CornerRadius::same(7), ELEVATED.gamma_multiply(h));
                        let lift = hover_t(ctx, resp.id.with("lift"), resp.hovered() || is_active);
                        // Le « + » tourne d'un quart de tour au survol.
                        plus_icon(&p, r.center(), 7.0, lift * std::f32::consts::FRAC_PI_2, mix(DIM, TEXT, lift), 2.0);
                        let label = tr("Add a launcher", "Ajouter un launcher");
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                        let resp = resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).with_focus_ring();
                        if resp.clicked() && !is_active {
                            nav = Some(Nav::Picker);
                        }
                    }
                }

                // Boutons de fenêtre, à droite.
                let wb = Vec2::new(40.0, 32.0);
                let close_r = Rect::from_min_size(Pos2::new(bar.right() - 8.0 - wb.x, cy - wb.y / 2.0), wb);
                let min_r = close_r.translate(Vec2::new(-wb.x - 2.0, 0.0));
                let pin_r = min_r.translate(Vec2::new(-wb.x - 2.0, 0.0));
                let lang_r = pin_r.translate(Vec2::new(-wb.x - 2.0, 0.0));

                let lock_r = lang_r;
                let right_edge = if self.upd.available.is_some() && !self.locked { lock_r.left() - wb.x - 2.0 } else { lock_r.left() };
                if !self.locked {
                    // Paramètres (langue, mot de passe).
                    let resp = window_button(ui, lock_r, "win-settings", tr("Settings", "Paramètres"), false);
                    let h = hover_t(ctx, resp.id, resp.hovered() || self.security);
                    let spin = tween(ctx, Id::new("cog-spin"), if self.security { 1.0 } else { 0.0 }, 0.35);
                    cog_icon(&p, lock_r.center(), mix(mix(DIM, TEXT, h), ACCENT_STRONG, spin), spin * std::f32::consts::FRAC_PI_4 + h * 0.3);
                    if resp.clicked() && !self.locked && !busy {
                        self.security = !self.security;
                        self.pw.clear();
                        self.pw2.clear();
                        self.pw_err = None;
                        self.focus_pw = true;
                        self.pw_setup = false;
                        self.pw_old.clear();
                        self.pw_rm.clear();
                        self.rm_err = None;
                        self.add = AddStep::Closed;
                        self.confirm_delete = None;
                    }

                    let upd_r = lock_r.translate(Vec2::new(-wb.x - 2.0, 0.0));
                    self.update_button(ui, upd_r);

                    let resp = window_button(ui, pin_r, "win-pin", if self.pinned { tr("Stop keeping on top", "Ne plus garder au premier plan") } else { tr("Keep on top", "Garder au premier plan") }, false);
                    let on = hover_t(ctx, Id::new("pin-on"), self.pinned);
                    let h = hover_t(ctx, resp.id, resp.hovered());
                    pin_icon(&p, pin_r.center(), mix(mix(DIM, TEXT, h), ACCENT_STRONG, on), on);
                    if resp.clicked() {
                        self.pinned = !self.pinned;
                        let level = if self.pinned { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
                        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                    }
                }

                let resp = window_button(ui, min_r, "win-min", tr("Minimize", "Réduire"), false);
                let h = hover_t(ctx, resp.id, resp.hovered());
                let c = min_r.center();
                p.line_segment([c + Vec2::new(-6.0, 0.0), c + Vec2::new(6.0, 0.0)], Stroke::new(1.8_f32, mix(DIM, TEXT, h)));
                if resp.clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }

                let resp = window_button(ui, close_r, "win-close", tr("Close", "Fermer"), true);
                let h = hover_t(ctx, resp.id, resp.hovered());
                let c = close_r.center();
                let st = Stroke::new(1.8_f32, mix(DIM, Color32::WHITE, h));
                p.line_segment([c + Vec2::new(-5.5, -5.5), c + Vec2::new(5.5, 5.5)], st);
                p.line_segment([c + Vec2::new(-5.5, 5.5), c + Vec2::new(5.5, -5.5)], st);
                if resp.clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }

                // Titre centré, avec le logo de l'appli.
                let galley = p.layout_no_wrap("AccountSwitcher".into(), heavy(16.5), MUTED);
                let w = 22.0 + 8.0 + galley.size().x;
                let left = bar.center().x - w / 2.0;
                // Ne pas chevaucher les onglets si la fenêtre est étroite.
                let left = left.max(x + 12.0);
                if !self.locked && left + w < right_edge - 8.0 {
                    p.image(self.logo.id(), Rect::from_min_size(Pos2::new(left, cy - 11.0), Vec2::splat(22.0)), uv(), Color32::WHITE);
                    text_mid(&p, Pos2::new(left + 30.0 + galley.size().x / 2.0, cy), "AccountSwitcher", heavy(16.5), MUTED);
                }
            });
        nav
    }

    // ---------- Notification flottante (remplace la barre d'état) ----------
    fn toast(&self, ctx: &egui::Context) {
        // Pas de notification pour les actions quasi instantanées.
        let busy=self.busy.as_ref().map(|(label,_,t)|{
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            let message=if switcher_core::process::waiting_for_epic(){
                tr("Right-click Epic Games by the clock and choose Exit. The switch will resume automatically.",
                   "Clic droit sur Epic Games près de l’horloge → Quitter. La bascule reprendra automatiquement.").to_owned()
            }else if switcher_core::process::waiting_for_riot(){
                tr("Right-click Riot by the clock and choose Exit. Switching will resume automatically.",
                   "Clic droit sur Riot près de l’horloge → Quitter. La bascule reprendra automatiquement.").to_owned()
            }else{label.clone()};
            (message,t.elapsed().as_secs_f32())
        });
        if let Some((_, e)) = &busy {
            if *e < 0.25 {
                ctx.request_repaint_after(std::time::Duration::from_millis(260));
            }
        }
        const SHOW: f32 = 4.0;
        let (text, kind, alpha) = match (busy, &self.status) {
            (Some((label, e)), _) if e >= 0.25 => (label, None, easing::cubic_out(((e - 0.25) / FAST).clamp(0.0, 1.0))),
            (Some(_), _) => return,
            (None, Some((ok, msg))) => {
                let e = self.status_at.elapsed().as_secs_f32();
                if e > SHOW {
                    return;
                }
                let a = easing::cubic_out((e / 0.2).clamp(0.0, 1.0)) * easing::cubic_out(((SHOW - e) / 0.5).clamp(0.0, 1.0));
                ctx.request_repaint();
                (msg.clone(), Some(*ok), a)
            }
            (None, None) => return,
        };
        egui::Area::new(Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -14.0 + (1.0 - alpha) * 10.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                let r = Frame::new()
                    .fill(ELEVATED)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(14, 9))
                    .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(150) })
                    .show(ui, |ui| {
                        ui.set_max_width(ctx.screen_rect().width() - 80.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 9.0;
                            match kind {
                                None => {
                                    ui.add(egui::Spinner::new().size(14.0).color(ACCENT_STRONG));
                                }
                                Some(ok) => {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                    ui.painter().circle_filled(rect.center(), 4.0, if ok { ACCENT_STRONG } else { DANGER });
                                }
                            }
                            ui.add(egui::Label::new(RichText::new(text).size(13.5).color(TEXT)).wrap());
                        });
                    });
                bevel(ui.painter(), r.response.rect.shrink(1.5), 7.5, Color32::from_white_alpha(30), Color32::from_black_alpha(90));
            });
    }

    fn set_keep(&mut self, on: bool) {
        self.keep = on;
        if let Err(e) = Store::open_default().and_then(|s| s.set_keep_unlocked(on)) {
            self.set_status(false, tf!("Error: {e}", "Erreur : {e}"));
        }
    }

    fn lock_now(&mut self) {
        if let Ok(s) = Store::open_default() {
            s.lock();
        }
        self.locked = true;
        self.security = false;
        self.pw.clear();
        self.pw2.clear();
        self.pw_err = None;
        self.focus_pw = true;
        self.forgot = false;
        self.add = AddStep::Closed;
        self.confirm_delete = None;
    }

    fn password_field(ui: &mut egui::Ui, text: &mut String, hint: &str, focus: bool) -> egui::Response {
        pw_edit(ui, text, hint, focus, 260.0, 15.0, false)
    }

    // ---------- Écran verrouillé ----------
    fn lock_view(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        let scroll_top = ui.cursor().top();
        let out = scroll(ui, |ui| self.lock_card(ui));
        self.fit_bottom = Some(scroll_top + out.content_size.y);
    }

    fn lock_card(&mut self, ui: &mut egui::Ui) {
        // Épuré : juste le champ du mot de passe et « mot de passe oublié ».
        ui.vertical_centered(|ui| {
            ui.add_space(22.0);
            if self.forgot {
                ui.set_max_width(520.0);
                ui.label(RichText::new(tr(
                    "Without the password, your saves can't be decrypted. You can delete them and add your accounts again. Your accounts themselves are not affected.",
                    "Sans le mot de passe, tes sauvegardes ne peuvent pas être déchiffrées. Tu peux les effacer et rajouter tes comptes. Tes comptes eux-mêmes ne sont pas touchés.",
                )).color(MUTED));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let w = 160.0 + 100.0 + ui.spacing().item_spacing.x;
                    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                    if button(ui, tr("Delete saves", "Effacer les sauvegardes"), Kind::Danger).clicked() {
                        match Store::open_default().and_then(|s| s.reset_password()) {
                            Ok(()) => {
                                self.has_pw = false;
                                self.locked = false;
                                self.forgot = false;
                                self.refresh();
                                self.set_status(true, tr("Saves deleted. Add your accounts again.", "Sauvegardes effacées. Rajoute tes comptes.").into());
                            }
                            Err(e) => self.set_status(false, tf!("Error: {e}", "Erreur : {e}")),
                        }
                    }
                    if button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                        self.forgot = false;
                        self.focus_pw = true;
                    }
                });
                ui.add_space(22.0);
                return;
            }
            let focus = std::mem::take(&mut self.focus_pw);
            let label = tr("Unlock", "Déverrouiller");
            let bw = ui.painter().layout_no_wrap(label.to_string(), semi(14.0), TEXT).size().x + 30.0;
            let gap = 8.0;
            let mut submit = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.add_space(((ui.available_width() - 348.0 - gap - bw) / 2.0).max(0.0));
                let edit = pw_edit(ui, &mut self.pw, tr("Password", "Mot de passe"), focus, 300.0, 16.0, true);
                submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if button(ui, label, Kind::Primary).clicked() {
                    submit = true;
                }
            });
            if submit && !self.pw.is_empty() {
                match Store::open_default().and_then(|s| s.unlock(&self.pw)) {
                    Ok(true) => {
                        self.locked = false;
                        self.pw.clear();
                        self.pw_err = None;
                        self.last_input = Instant::now();
                    }
                    Ok(false) => {
                        self.pw.clear();
                        self.pw_err = Some(tr("Wrong password.", "Mauvais mot de passe.").into());
                        self.focus_pw = true;
                    }
                    Err(e) => self.pw_err = Some(tf!("Error: {e}", "Erreur : {e}")),
                }
            } else if submit {
                self.focus_pw = true;
            }
            ui.add_space(10.0);
            let mut keep = self.keep;
            let cb = ui
                .checkbox(&mut keep, RichText::new(tr("Stay signed in", "Rester connecté")).size(13.5).color(MUTED))
                .on_hover_text(tr("Don't ask for the password again until the PC shuts down, restarts or you sign out of Windows.", "Ne plus demander le mot de passe jusqu'à l'arrêt ou au redémarrage du PC, ou la déconnexion de Windows."));
            if cb.changed() {
                self.set_keep(keep);
            }
            ui.add_space(4.0);
            match &self.pw_err {
                Some(e) => ui.label(RichText::new(e).size(13.5).color(DANGER)),
                None => ui.label(RichText::new(" ").size(13.5)),
            };
            ui.add_space(14.0);
        });
        if !self.forgot {
            // « Mot de passe oublié ? » en bas à droite.
            let w = ui.available_width();
            ui.allocate_ui_with_layout(Vec2::new(w, 20.0), Layout::right_to_left(Align::Max), |ui| {
                if ui
                    .add(egui::Label::new(RichText::new(tr("Forgot password?", "Mot de passe oublié ?")).size(13.0).color(DIM).underline()).sense(Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.forgot = true;
                }
            });
        }
    }

    // ---------- Page « Mot de passe » ----------
    fn security_view(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(tr("Settings", "Paramètres")).font(heavy(21.0)).color(TEXT));
                ui.label(RichText::new(tr("Language, updates and password.", "Langue, mises à jour et mot de passe.")).size(13.5).color(DIM));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, tr("Close", "Fermer"), Kind::Ghost).clicked() {
                    self.security = false;
                }
                if self.has_pw && button(ui, tr("Lock now", "Verrouiller"), Kind::Ghost).clicked() {
                    self.lock_now();
                }
            });
        });
        ui.add_space(14.0);
        let scroll_top = ui.cursor().top();
        let out = scroll(ui, |ui| self.settings_cards(ui, busy));
        self.fit_bottom = Some(scroll_top + out.content_size.y);
    }

    fn settings_cards(&mut self, ui: &mut egui::Ui, busy: bool) {
        card(ui, Id::new("lang-card"), false, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(tr("Language", "Langue")).font(semi(16.5)).color(TEXT));
                let w = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(w, 32.0), Layout::right_to_left(Align::Center), |ui| {
                    let fr = switcher_core::lang::fr();
                    if let Some(k) = segmented(ui, "lang", &["English", "Français"], fr as usize) {
                        if let Err(e) = Store::open_default().and_then(|s| s.set_language(k == 1)) {
                            self.set_status(false, e.to_string());
                        }
                    }
                });
            });
        });
        ui.add_space(12.0);
        self.update_card(ui, busy);
        ui.add_space(12.0);
        if !self.has_pw && !self.pw_setup {
            card(ui, Id::new("pw-off"), false, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(tr("Password (optional)", "Mot de passe (optionnel)")).font(semi(16.5)).color(TEXT));
                        ui.label(RichText::new(tr("Off: your saves are protected by your Windows session.", "Désactivé : tes sauvegardes sont protégées par ta session Windows.")).size(13.5).color(DIM));
                    });
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(Vec2::new(w, 40.0), Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, tr("Turn on", "Activer"), Kind::Primary).clicked() {
                            self.pw_setup = true;
                            self.focus_pw = true;
                        }
                    });
                });
            });
            return;
        }
        card(ui, Id::new("pw-card"), false, |ui| {
            let title = if self.has_pw { tr("Change the password", "Changer le mot de passe") } else { tr("Set a password", "Définir un mot de passe") };
            ui.label(RichText::new(title).font(semi(16.5)).color(TEXT));
            divider(ui);
            ui.label(RichText::new(tr(
                "The password encrypts your saved accounts (in addition to Windows), and the app asks for it when it starts and after 10 minutes without use (unless \"Stay signed in\" is on). Nobody can switch accounts without it.",
                "Le mot de passe chiffre tes comptes sauvegardés (en plus de Windows), et l'appli le demande au démarrage et après 10 minutes sans utilisation (sauf si « Rester connecté » est activé). Personne ne peut changer de compte sans lui.",
            )).color(MUTED));
            ui.add_space(6.0);
            ui.label(RichText::new(tr(
                "If you forget it, your saves can't be recovered: you'll have to add your accounts again.",
                "Si tu l'oublies, tes sauvegardes ne pourront pas être récupérées : il faudra rajouter tes comptes.",
            )).size(13.5).color(DANGER));
            ui.add_space(12.0);
            let focus = std::mem::take(&mut self.focus_pw);
            if self.has_pw {
                Self::password_field(ui, &mut self.pw_old, tr("Current password", "Mot de passe actuel"), focus);
                ui.add_space(6.0);
            }
            Self::password_field(ui, &mut self.pw, tr("New password", "Nouveau mot de passe"), focus && !self.has_pw);
            ui.add_space(6.0);
            // Confirmation + boutons sur la même ligne (pas de ligne vide en bas).
            let mut go = false;
            ui.horizontal(|ui| {
                let edit2 = Self::password_field(ui, &mut self.pw2, tr("Confirm the password", "Confirme le mot de passe"), false);
                if edit2.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !busy {
                    go = true;
                }
                let label = if self.has_pw { tr("Change", "Changer") } else { tr("Set password", "Définir le mot de passe") };
                if ui.add_enabled_ui(!busy, |ui| button(ui, label, Kind::Primary)).inner.clicked() {
                    go = true;
                }
                if !self.has_pw && button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                    self.pw_setup = false;
                    self.pw.clear();
                    self.pw2.clear();
                    self.pw_err = None;
                }
            });
            if let Some(e) = &self.pw_err {
                ui.add_space(6.0);
                ui.label(RichText::new(e).size(13.5).color(DANGER));
            }
            let old_ok = |old: &str| Store::open_default().and_then(|s| s.unlock(old)).unwrap_or(false);
            if go {
                if self.has_pw && !old_ok(&self.pw_old) {
                    self.pw_err = Some(tr("The current password is wrong.", "Le mot de passe actuel est faux.").into());
                    self.pw_old.clear();
                } else if self.pw.chars().count() < 4 {
                    self.pw_err = Some(tr("At least 4 characters.", "Au moins 4 caractères.").into());
                } else if self.pw != self.pw2 {
                    self.pw_err = Some(tr("The two passwords are different.", "Les deux mots de passe sont différents.").into());
                } else {
                    match Store::open_default().and_then(|s| s.set_password(Some(&self.pw))) {
                        Ok(()) => {
                            let msg = if self.has_pw { tr("Password changed.", "Mot de passe changé.") } else { tr("Password set: your saves are now encrypted with it.", "Mot de passe défini : tes sauvegardes sont maintenant chiffrées avec.") };
                            self.set_status(true, msg.into());
                            self.has_pw = true;
                            self.pw_setup = false;
                        }
                        Err(e) => self.set_status(false, tf!("Error: {e}", "Erreur : {e}")),
                    }
                    self.pw.clear();
                    self.pw2.clear();
                    self.pw_old.clear();
                    self.pw_err = None;
                }
            }
        });
        if self.has_pw {
            ui.add_space(12.0);
            card(ui, Id::new("pw-keep"), false, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new(tr("Stay signed in", "Rester connecté")).font(semi(16.5)).color(TEXT));
                        ui.label(
                            RichText::new(tr(
                                "Don't ask for the password again until the PC shuts down, restarts or you sign out of Windows.",
                                "Ne plus demander le mot de passe jusqu'à l'arrêt ou au redémarrage du PC, ou la déconnexion de Windows.",
                            ))
                            .size(13.5)
                            .color(DIM),
                        );
                    });
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(Vec2::new(w, 40.0), Layout::right_to_left(Align::Center), |ui| {
                        let off_on = [tr("Off", "Non"), tr("On", "Oui")];
                        if let Some(k) = segmented(ui, "keep", &off_on, self.keep as usize) {
                            self.set_keep(k == 1);
                        }
                    });
                });
            });
            ui.add_space(12.0);
            card(ui, Id::new("pw-remove"), false, |ui| {
                ui.label(RichText::new(tr("Remove the password", "Retirer le mot de passe")).font(semi(16.5)).color(TEXT));
                divider(ui);
                ui.label(RichText::new(tr(
                    "Your saves will only be protected by your Windows session again.",
                    "Tes sauvegardes seront de nouveau protégées seulement par ta session Windows.",
                )).color(MUTED));
                ui.add_space(12.0);
                let mut go = false;
                ui.horizontal(|ui| {
                    let edit = Self::password_field(ui, &mut self.pw_rm, tr("Current password", "Mot de passe actuel"), false);
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !busy {
                        go = true;
                    }
                    if ui.add_enabled_ui(!busy, |ui| button(ui, tr("Remove", "Retirer"), Kind::Danger)).inner.clicked() {
                        go = true;
                    }
                });
                if let Some(e) = &self.rm_err {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).size(13.5).color(DANGER));
                }
                if go {
                    let ok = Store::open_default().and_then(|s| s.unlock(&self.pw_rm)).unwrap_or(false);
                    self.pw_rm.clear();
                    if !ok {
                        self.rm_err = Some(tr("The current password is wrong.", "Le mot de passe actuel est faux.").into());
                    } else {
                        self.rm_err = None;
                        match Store::open_default().and_then(|s| s.set_password(None)) {
                            Ok(()) => {
                                self.has_pw = false;
                                self.pw_setup = false;
                                self.set_status(true, tr("Password removed.", "Mot de passe retiré.").into());
                            }
                            Err(e) => self.set_status(false, tf!("Error: {e}", "Erreur : {e}")),
                        }
                    }
                }
            });
        }
        ui.add_space(12.0);
        card(ui, Id::new("diag-card"), false, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(tr("Diagnostic log", "Journal de diagnostic")).font(semi(16.5)).color(TEXT));
                    ui.label(
                        RichText::new(tr(
                            "Only to help fix a problem. Saved in %APPDATA%\\AccountSwitcher.",
                            "Seulement pour aider à corriger un problème. Enregistré dans %APPDATA%\\AccountSwitcher.",
                        ))
                        .size(13.5)
                        .color(DIM),
                    );
                });
                let w = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(w, 40.0), Layout::right_to_left(Align::Center), |ui| {
                    let off_on = [tr("Off", "Non"), tr("On", "Oui")];
                    let on = switcher_core::log::enabled();
                    if let Some(k) = segmented(ui, "diag", &off_on, on as usize) {
                        if let Err(e) = Store::open_default().and_then(|s| s.set_diagnostic_log(k == 1)) {
                            self.set_status(false, e.to_string());
                        }
                    }
                });
            });
        });
    }

    // ---------- Page d'un launcher ----------
    fn launcher_view(&mut self, ui: &mut egui::Ui, sel: usize, busy: bool, action: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let v = &self.launchers[sel];
        let (vname, vicon, vaccent) = (v.name, v.icon.clone(), v.accent);
        let multi = v.id == "roblox";
        let profiles = v.profiles.clone();

        // En-tête : logo, nom, nombre de comptes, bouton d'ajout.
        ui.horizontal(|ui| {
            launcher_icon(ui, vname, vicon.as_ref(), vaccent, 36.0);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(vname).font(heavy(21.0)).color(TEXT));
                let n = profiles.len();
                let sub = match n {
                    0 => tr("No saved account", "Aucun compte sauvegardé").to_string(),
                    1 => tr("1 saved account", "1 compte sauvegardé").to_string(),
                    _ => tf!("{n} saved accounts", "{n} comptes sauvegardés"),
                };
                ui.label(RichText::new(sub).size(13.5).color(DIM));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy && self.add == AddStep::Closed, |ui| {
                    if button(ui, tr("+  Add an account", "+  Ajouter un compte"), Kind::Primary).clicked() {
                        self.add = AddStep::Intro;
                        self.new_name.clear();
                        self.confirm_delete = None;
                    }
                });
            });
        });
        ui.add_space(14.0);

        ui.add_enabled_ui(!busy, |ui| {
            let scroll_top = ui.cursor().top();
            let out = scroll(ui, |ui| {
                // Assistant d'ajout (apparaît en fondu).
                if self.add != AddStep::Closed {
                    let t = ctx.animate_bool_with_time_and_easing(Id::new(("add-open", self.add as u8)), true, 0.25, easing::cubic_out);
                    ui.scope(|ui| {
                        ui.multiply_opacity(t);
                        self.add_wizard(ui, vname, action);
                    });
                    ui.add_space(12.0);
                } else {
                    ctx.animate_bool_with_time(Id::new(("add-open", AddStep::Intro as u8)), false, 0.0);
                    ctx.animate_bool_with_time(Id::new(("add-open", AddStep::Name as u8)), false, 0.0);
                }

                if profiles.is_empty() && self.add == AddStep::Closed {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                        ui.painter().rect(r, CornerRadius::same(14), SURFACE, Stroke::new(2.0_f32, BORDER), StrokeKind::Inside);
                        plus_icon(ui.painter(), r.center(), 10.0, 0.0, DIM, 2.4);
                        ui.add_space(10.0);
                        ui.label(RichText::new(tr("No saved account", "Aucun compte sauvegardé")).font(semi(17.0)).color(TEXT));
                        ui.label(RichText::new(tf!("Add your first {vname} account to switch in one click.", "Ajoute ton premier compte {vname} pour pouvoir basculer en un clic.")).color(DIM));
                        ui.add_space(10.0);
                        if button(ui, tr("Add an account", "Ajouter un compte"), Kind::Primary).clicked() {
                            self.add = AddStep::Intro;
                            self.new_name.clear();
                        }
                    });
                }

                // Grille de cartes, 2 colonnes si la place le permet.
                let gap = 12.0;
                let avail = ui.available_width();
                let cols = if avail >= 620.0 { 2 } else { 1 };
                let elapsed = self.page_at.elapsed().as_secs_f32();
                for (row, chunk) in profiles.chunks(cols).enumerate() {
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.columns(cols, |cs| {
                        for (col, name) in chunk.iter().enumerate() {
                            let ui = &mut cs[col];
                            let idx = row * cols + col;
                            // Apparition en cascade des cartes.
                            let t = easing::cubic_out(((elapsed - 0.06 - idx as f32 * 0.045) / 0.3).clamp(0.0, 1.0));
                            if t < 1.0 {
                                ctx.request_repaint();
                            }
                            ui.multiply_opacity(t);
                            ui.with_visual_transform(TSTransform::from_translation(Vec2::new(0.0, (1.0 - t) * 12.0)), |ui| {
                                // Pas de notion de « compte actif » : tout compte se bascule toujours.
                                self.account_card(ui, name, false, vname, multi, action);
                            });
                        }
                    });
                    ui.add_space(gap - ui.spacing().item_spacing.y);
                }
            });
            self.fit_bottom = Some(scroll_top + out.content_size.y);
        });
    }

    fn add_wizard(&mut self, ui: &mut egui::Ui, vname: &str, action: &mut Option<Action>) {
        let step = self.add;
        card(ui, Id::new("add-card"), true, |ui| {
            let (n, title) = match step {
                AddStep::Name => (2, tr("Add an account: give it a name", "Ajouter un compte : lui donner un nom")),
                _ => (1, tr("Add an account", "Ajouter un compte")),
            };
            card_header(ui, title, |ui| {
                // Indicateur d'étape façon contrôle segmenté.
                let _ = segmented(ui, "wizard", &[tr("1. Sign in", "1. Connexion"), tr("2. Name", "2. Nom")], n - 1);
            });
            match step {
                AddStep::Intro => {
                    ui.label(
                        RichText::new(tf!("Is the account you want to add signed in to {vname} right now?", "Le compte que tu veux ajouter est-il déjà connecté dans {vname} en ce moment ?"))
                            .font(semi(14.5))
                            .color(TEXT),
                    );
                    ui.add_space(10.0);
                    let cols = if ui.available_width() >= 560.0 { 2 } else { 1 };
                    let mut pick = None;
                    let mut choice = |ui: &mut egui::Ui, id: &str, title: &str, desc: &str, btn: &str, kind: Kind, value: bool| {
                        let r = Frame::new()
                            .fill(BASE.gamma_multiply(0.6))
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(title).font(semi(14.5)).color(TEXT));
                                ui.add_space(2.0);
                                let d = ui.label(RichText::new(desc).size(13.5).color(DIM));
                                // Même hauteur pour les deux choix : on complète le texte
                                // le plus court pour aligner les boutons.
                                let ctx = ui.ctx().clone();
                                let mine = d.rect.height();
                                ctx.data_mut(|m| m.insert_temp(Id::new(("choice-h", id)), mine));
                                if cols == 2 {
                                    let other_id = if id == "a" { "b" } else { "a" };
                                    let other: f32 = ctx.data(|m| m.get_temp(Id::new(("choice-h", other_id)))).unwrap_or(mine);
                                    if other > mine {
                                        ui.add_space(other - mine);
                                    }
                                }
                                ui.add_space(8.0);
                                if button(ui, btn, kind).clicked() {
                                    pick = Some(value);
                                }
                            });
                        bevel(ui.painter(), r.response.rect.shrink(1.5), 7.5, Color32::from_white_alpha(18), Color32::from_black_alpha(80));
                    };
                    let a_title = tr("No, it's another account", "Non, c'est un autre compte");
                    let a_desc = tf!(
                        "{vname} will close and reopen on the sign-in screen. \
                         The current account stays saved here, it is not deleted.",
                        "{vname} va se fermer puis se rouvrir sur l'écran de connexion. \
                         Le compte actuel reste sauvegardé ici, il n'est pas supprimé."
                    );
                    let b_title = tr("Yes, it's already signed in", "Oui, il est déjà connecté");
                    let b_desc = tf!("No need to touch {vname}: you go straight to naming it.", "Pas besoin de toucher à {vname} : tu passes directement au choix du nom.");
                    if cols == 2 {
                        ui.columns(2, |cs| {
                            choice(&mut cs[0], "a", a_title, &a_desc, tr("Open the sign-in screen", "Ouvrir l'écran de connexion"), Kind::Primary, true);
                            choice(&mut cs[1], "b", b_title, &b_desc, tr("Continue", "Continuer"), Kind::Ghost, false);
                        });
                    } else {
                        choice(ui, "a", a_title, &a_desc, tr("Open the sign-in screen", "Ouvrir l'écran de connexion"), Kind::Primary, true);
                        ui.add_space(6.0);
                        choice(ui, "b", b_title, &b_desc, tr("Continue", "Continuer"), Kind::Ghost, false);
                    }
                    match pick {
                        Some(true) => {
                            *action = Some(Action::NewAccount);
                            self.login_opened = true;
                            self.add = AddStep::Name;
                            self.focus_name = true;
                        }
                        Some(false) => {
                            self.login_opened = false;
                            self.add = AddStep::Name;
                            self.focus_name = true;
                        }
                        None => {}
                    }
                    ui.add_space(8.0);
                    row_right(ui, |ui| {
                        if button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                            self.add = AddStep::Closed;
                        }
                    });
                }
                AddStep::Name => {
                    let text = if self.login_opened {
                        tf!(
                            "Sign in to the new account in the {vname} window that just opened. \
                             Make sure to tick \"Remember me\", otherwise the save won't work.\n\
                             Once signed in, come back here, pick a name and click \"Save\".",
                            "Connecte-toi au nouveau compte dans la fenêtre de {vname} qui vient de s'ouvrir. \
                             Coche bien « Rester connecté », sinon la sauvegarde ne marchera pas.\n\
                             Une fois connecté, reviens ici, choisis un nom et clique sur « Sauvegarder »."
                        )
                    } else {
                        tf!(
                            "Pick a name for the account currently signed in to {vname}, \
                             then click \"Save\". The name is only used to recognise it here.",
                            "Choisis un nom pour le compte connecté en ce moment dans {vname}, \
                             puis clique sur « Sauvegarder ». Ce nom sert seulement à le reconnaître ici."
                        )
                    };
                    ui.label(RichText::new(text).color(MUTED));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.new_name)
                                .hint_text(tr("Account name, e.g. Malesteak", "Nom du compte, ex. : Malesteak"))
                                .font(FontId::proportional(15.0))
                                .desired_width(260.0)
                                .margin(Margin::symmetric(12, 9)),
                        );
                        if std::mem::take(&mut self.focus_name) {
                            edit.request_focus();
                        }
                        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let name = self.new_name.trim().to_string();
                        let can = !name.is_empty();
                        if ui.add_enabled_ui(can, |ui| button(ui, tr("Save", "Sauvegarder"), Kind::Primary)).inner.clicked() || (enter && can) {
                            if self.selected.is_some_and(|i|self.launchers[i].profiles.iter().any(|n|n.to_lowercase()==name.to_lowercase())){
                                self.new_name=name;
                                self.add=AddStep::Overwrite;
                            } else {
                                *action=Some(Action::Save(name,false));
                                self.add=AddStep::Closed;
                            }
                        }
                        if button(ui, tr("Back", "Retour"), Kind::Ghost).clicked() {
                            self.add = AddStep::Intro;
                        }
                        if button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                            self.add = AddStep::Closed;
                        }
                    });
                }
                AddStep::Overwrite=>{
                    ui.label(format!("{} « {} » ?",tr("Replace backup","Remplacer la sauvegarde"),self.new_name));
                    ui.horizontal(|ui|{
                        if button(ui,tr("Replace","Remplacer"),Kind::Primary).clicked(){
                            *action=Some(Action::Save(self.new_name.clone(),true));
                            self.add=AddStep::Closed;
                        }
                        if button(ui,tr("Back","Retour"),Kind::Ghost).clicked(){self.add=AddStep::Name;}
                    });
                }
                AddStep::Closed => {}
            }
        });
    }

    fn account_card(&mut self, ui: &mut egui::Ui, name: &str, active: bool, vname: &str, multi: bool, action: &mut Option<Action>) {
        let confirming = self.confirm_delete.as_deref() == Some(name);
        card(ui, Id::new(("acc", name)), active, |ui| {
            ui.horizontal(|ui| {
                avatar(ui, name, active);
                ui.add_space(2.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if active {
                        pill(ui, tr("ACTIVE", "ACTIF"), ACCENT_SOFT, Color32::WHITE);
                    } else {
                        pill(ui, tr("SAVED", "SAUVEGARDÉ"), ELEVATED, DIM);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(name).font(semi(16.5)).color(TEXT)).truncate());
                    });
                });
            });
            divider(ui);
            let desc = if confirming {
                tr("Delete this save? The account itself is not affected.", "Effacer cette sauvegarde ? Le compte lui-même n'est pas touché.").to_string()
            } else if active {
                tf!("Signed in to {vname} right now.", "Connecté en ce moment sur {vname}.")
            } else {
                tf!("Ready. Switching restarts {vname} on this account.", "Prêt. Basculer redémarre {vname} sur ce compte.")
            };
            ui.add(egui::Label::new(RichText::new(desc).size(13.5).color(if confirming { DANGER } else { DIM })).truncate());
            ui.add_space(10.0);
            row_right(ui, |ui| {
                if confirming {
                    if button(ui, tr("Delete", "Supprimer"), Kind::Danger).clicked() {
                        *action = Some(Action::Delete(name.to_string()));
                    }
                    if button(ui, tr("Keep", "Garder"), Kind::Ghost).clicked() {
                        self.confirm_delete = None;
                    }
                } else {
                    if active {
                        ui.add_enabled_ui(false, |ui| button(ui, tr("Signed in", "Connecté"), Kind::Primary));
                    } else if button(ui, tr("Switch", "Basculer"), Kind::Primary).clicked() {
                        *action = Some(Action::Switch(name.to_string()));
                    }
                    if multi && button(ui, tr("Open session", "Ouvrir une session"), Kind::Ghost)
                        .on_hover_text(tr(
                            "Open another Roblox session with this account, without closing the current one.",
                            "Ouvre une autre session Roblox avec ce compte, sans fermer celle déjà ouverte.",
                        ))
                        .clicked()
                    {
                        *action = Some(Action::RobloxWindow(name.to_string()));
                    }
                    if trash_button(ui, &tf!("Delete \"{name}\"", "Supprimer « {name} »")).clicked() {
                        self.confirm_delete = Some(name.to_string());
                    }
                }
            });
        });
    }

    /// Écran « Ajouter un launcher ». Renvoie le launcher choisi.
    fn picker_view(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let mut chosen = None;
        let first = self.shown.is_empty();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let title = if first { tr("Welcome!", "Bienvenue !") } else { tr("Add a launcher", "Ajouter un launcher") };
                ui.label(RichText::new(title).font(heavy(21.0)).color(TEXT));
                let sub = if first {
                    tr(
                        "Pick the launcher whose accounts you want to manage. You can add more with the + at the top.",
                        "Choisis le launcher dont tu veux gérer les comptes. Tu pourras en ajouter d'autres avec le + en haut.",
                    )
                } else {
                    tr("Pick a launcher to add to the top bar.", "Choisis un launcher à ajouter dans la barre du haut.")
                };
                ui.label(RichText::new(sub).size(13.5).color(DIM));
            });
            if !first {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                        self.picker = false;
                    }
                });
            }
        });
        ui.add_space(14.0);
        let mut available: Vec<usize> = (0..self.launchers.len()).filter(|i| !self.shown.contains(i)).collect();
        // Les launchers installés d'abord.
        available.sort_by_key(|&i| !self.launchers[i].installed);
        if available.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr("All launchers are already added", "Tous les launchers sont déjà ajoutés")).font(semi(17.0)).color(TEXT));
                ui.label(RichText::new(tr("More launchers will come in future versions.", "D'autres launchers arriveront dans les prochaines versions.")).color(DIM));
            });
            return None;
        }
        let ctx = ui.ctx().clone();
        let elapsed = self.page_at.elapsed().as_secs_f32();
        let scroll_top = ui.cursor().top();
        let out = scroll(ui, |ui| {
            let gap = 12.0;
            let avail = ui.available_width();
            let cols = if avail >= 620.0 { 2 } else { 1 };
            for (row, chunk) in available.chunks(cols).enumerate() {
                ui.spacing_mut().item_spacing.x = gap;
                ui.columns(cols, |cs| {
                    for (col, &i) in chunk.iter().enumerate() {
                        let ui = &mut cs[col];
                        let idx = row * cols + col;
                        let t = easing::cubic_out(((elapsed - 0.06 - idx as f32 * 0.045) / 0.3).clamp(0.0, 1.0));
                        if t < 1.0 {
                            ctx.request_repaint();
                        }
                        let v = &self.launchers[i];
                        {
                            ui.multiply_opacity(t);
                            ui.with_visual_transform(TSTransform::from_translation(Vec2::new(0.0, (1.0 - t) * 12.0)), |ui| {
                                card(ui, Id::new(("pick", v.id)), false, |ui| {
                                    ui.horizontal(|ui| {
                                        launcher_icon(ui, v.name, v.icon.as_ref(), v.accent, 30.0);
                                        ui.add_space(2.0);
                                        ui.label(RichText::new(v.name).font(semi(16.5)).color(TEXT));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if v.installed {
                                                pill(ui, tr("INSTALLED", "INSTALLÉ"), ACCENT_SOFT, Color32::WHITE);
                                            } else {
                                                pill(ui, tr("NOT FOUND", "NON DÉTECTÉ"), ELEVATED, DIM);
                                            }
                                        });
                                    });
                                    divider(ui);
                                    let n = v.profiles.len();
                                    let info = if n > 0 {
                                        {
                                        let s_ = if n > 1 { "s" } else { "" };
                                        tf!("{n} account{s_} already saved.", "{n} compte{s_} déjà sauvegardé{s_}.")
                                    }
                                    } else if v.installed {
                                        tr("Found on this PC, ready to use.", "Détecté sur ce PC, prêt à l'emploi.").to_string()
                                    } else {
                                        tr("Not found on this PC, you can still add it.", "Pas trouvé sur ce PC, tu peux quand même l'ajouter.").to_string()
                                    };
                                    ui.label(RichText::new(info).size(13.5).color(DIM));
                                    ui.add_space(10.0);
                                    row_right(ui, |ui| {
                                        if button(ui, tr("Add", "Ajouter"), Kind::Primary).clicked() {
                                            chosen = Some(i);
                                        }
                                    });
                                });
                            });
                        }
                    }
                });
                ui.add_space(gap - ui.spacing().item_spacing.y);
            }
        });
        self.fit_bottom = Some(scroll_top + out.content_size.y);
        chosen
    }
}

// ---------- Animations ----------

/// Avancement (0 → 1, adouci) d'une animation lancée à `start`, après `delay`.
fn progress(ctx: &egui::Context, start: Instant, delay: f32, dur: f32) -> f32 {
    let t = ((start.elapsed().as_secs_f32() - delay) / dur).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    easing::cubic_out(t)
}

/// Transition douce d'un état survolé / actif.
fn hover_t(ctx: &egui::Context, id: Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id.with("hover"), on, FAST, easing::cubic_out)
}

#[derive(Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
}

/// Valeur qui glisse vers `target` en `dur` secondes (sortie adoucie).
fn tween(ctx: &egui::Context, id: Id, target: f32, dur: f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let at = |tw: &Tween| {
        let t = (((now - tw.start) as f32) / dur).clamp(0.0, 1.0);
        (tw.from + (tw.to - tw.from) * easing::cubic_out(t), t)
    };
    let mut tw = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || Tween { from: target, to: target, start: 0.0 }));
    if tw.to != target {
        tw = Tween { from: at(&tw).0, to: target, start: now };
        ctx.data_mut(|d| d.insert_temp(id, tw));
    }
    let (v, t) = at(&tw);
    if t < 1.0 {
        ctx.request_repaint();
    }
    v
}

/// Zone défilante avec une barre maison : fine pastille grise dans la marge
/// droite, qui s'élargit au survol et passe au vert quand on la tire. La
/// barre d'egui est masquée. On peut tirer la pastille ou cliquer dans le rail.
fn scroll<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::scroll_area::ScrollAreaOutput<R> {
    let mut out = egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, add);
    let view = out.inner_rect;
    let content = out.content_size.y;
    let ctx = ui.ctx().clone();
    let id = out.id.with("bar");
    let overflow = content - view.height();
    // Visible seulement s'il y a vraiment quelque chose à faire défiler.
    let shown = ctx.animate_bool_with_time_and_easing(id.with("shown"), overflow > 1.0, PAGE, easing::cubic_out);
    if shown <= 0.0 || overflow <= 0.0 {
        return out;
    }
    // Le rail est dans la marge droite du panneau (18 px).
    let rail = Rect::from_min_max(Pos2::new(view.right() + 4.0, view.top() + 2.0), Pos2::new(view.right() + 16.0, view.bottom() - 2.0));
    let thumb_h = (rail.height() * view.height() / content).clamp(36.0, rail.height());
    let travel = rail.height() - thumb_h;
    let frac = (out.state.offset.y / overflow).clamp(0.0, 1.0);
    let resp = ui.interact(rail, id, egui::Sense::click_and_drag());
    let thumb_at = |f: f32| Rect::from_min_size(Pos2::new(rail.left(), rail.top() + travel * f), Vec2::new(rail.width(), thumb_h));
    let thumb = thumb_at(frac);
    // Tirer : la pastille suit le pointeur. Clic dans le rail : saut centré.
    let grab_id = id.with("grab");
    if resp.drag_started() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let grab = if thumb.contains(p) { p.y - thumb.top() } else { thumb_h / 2.0 };
            ctx.data_mut(|d| d.insert_temp(grab_id, grab));
        }
    }
    if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let grab: f32 = ctx.data(|d| d.get_temp(grab_id)).unwrap_or(thumb_h / 2.0);
            let f = if travel > 0.0 { ((p.y - grab - rail.top()) / travel).clamp(0.0, 1.0) } else { 0.0 };
            out.state.offset.y = f * overflow;
            out.state.store(&ctx, out.id);
            ctx.request_repaint();
        }
    }
    let dragging = resp.dragged();
    let hot = hover_t(&ctx, id, resp.hovered() || dragging || ui.rect_contains_pointer(view));
    let drag_t = hover_t(&ctx, id.with("drag"), dragging);
    // Position adoucie pour que la pastille glisse même pendant la molette.
    let exact = thumb_at((out.state.offset.y / overflow).clamp(0.0, 1.0)).top();
    let eased = tween(&ctx, id.with("y"), exact, 0.12);
    let y = if dragging { exact } else { eased };
    let w = 4.0 + 3.0 * hot.max(drag_t);
    let r = Rect::from_min_size(Pos2::new(rail.center().x - w / 2.0, y), Vec2::new(w, thumb_h));
    let base = mix(BORDER, BORDER_FOCUS, hot);
    let color = mix(base, ACCENT, drag_t).gamma_multiply(shown * ui.opacity());
    let painter = ctx.layer_painter(ui.layer_id());
    // Rail très discret, visible au survol.
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(r.left(), rail.top()), Pos2::new(r.right(), rail.bottom())),
        CornerRadius::same(4),
        SURFACE.gamma_multiply(hot * shown * ui.opacity()),
    );
    painter.rect_filled(r, CornerRadius::same(4), color);
    if resp.hovered() || dragging {
        ctx.set_cursor_icon(egui::CursorIcon::Default);
    }
    out
}

/// Ajuste en douceur la hauteur de la fenêtre à son contenu (la largeur
/// reste libre). Sans effet quand la fenêtre est agrandie.
fn fit_window(ctx: &egui::Context, wanted: f32) {
    let (maximized, monitor) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().monitor_size));
    if maximized {
        return;
    }
    // Plafond : au-delà, la page défile (barre maison, voir `scroll`).
    let max = monitor.map_or(720.0, |m| (m.y * 0.8).min(720.0));
    let target = wanted.round().clamp(240.0, max);
    let h = tween(ctx, Id::new("window-height"), target, 0.28).round();
    let screen = ctx.screen_rect();
    if (h - screen.height()).abs() >= 1.0 {
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(screen.width(), h)));
    }
}

/// Poignées de redimensionnement sur les bords de la fenêtre sans bordure.
#[cfg(not(windows))]
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let r = ctx.screen_rect();
    let m = 5.0;
    let (l, rt, t, b) = (pos.x - r.left() < m, r.right() - pos.x < m, pos.y - r.top() < m, r.bottom() - pos.y < m);
    // La hauteur suit le contenu : seuls les bords gauche et droit se tirent.
    let _ = (t, b);
    let dir = match (l, rt) {
        (true, _) => (D::West, C::ResizeWest),
        (_, true) => (D::East, C::ResizeEast),
        _ => return,
    };
    ctx.set_cursor_icon(dir.1);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir.0));
    }
}

// ---------- Thème ----------

fn install_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    for (key, bytes) in [
        ("rf-regular", &include_bytes!("../assets/fonts/RobotoFlex-Regular.ttf")[..]),
        ("rf-semibold", &include_bytes!("../assets/fonts/RobotoFlex-SemiBold.ttf")[..]),
        ("rf-heavy", &include_bytes!("../assets/fonts/RobotoFlex-ExtraBold.ttf")[..]),
    ] {
        f.font_data.insert(key.into(), Arc::new(egui::FontData::from_static(bytes)));
    }
    // Les polices par défaut d'egui restent en secours (symboles, accents rares).
    let fallback = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "rf-regular".into());
    for (fam, key) in [("semibold", "rf-semibold"), ("heavy", "rf-heavy")] {
        let mut list = vec![key.to_string()];
        list.extend(fallback.iter().cloned());
        f.families.insert(FontFamily::Name(fam.into()), list);
    }
    ctx.set_fonts(f);
}

fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heavy".into()))
}

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BASE;
    v.window_fill = ELEVATED;
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) };
    v.extreme_bg_color = Color32::from_rgb(18, 18, 20);
    v.text_edit_bg_color = Some(Color32::from_rgb(18, 18, 20));
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT_STRONG);
    v.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT_STRONG);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.weak_bg_fill = INPUT;
    v.widgets.hovered.weak_bg_fill = ELEVATED;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_FOCUS);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.animation_time = 0.18;
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Button, semi(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
    });
}

// ---------- Composants ----------

fn uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

/// Carte sombre au liseré qui s'éclaire au survol.
fn card<R>(ui: &mut egui::Ui, id: Id, highlight: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let last: Option<Rect> = ctx.data(|d| d.get_temp(id));
    let hovered = last.is_some_and(|r| ui.rect_contains_pointer(r)) && ui.is_enabled();
    let h = hover_t(&ctx, id, hovered);
    let hl = ctx.animate_bool_with_time_and_easing(id.with("hl"), highlight, 0.25, easing::cubic_out);
    let stroke = mix(mix(BORDER, BORDER_FOCUS, h), ACCENT, hl);
    let resp = Frame::new()
        .fill(mix(SURFACE, SURFACE_HOVER, h))
        .stroke(Stroke::new(2.0_f32, stroke))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 14))
        .shadow(egui::epaint::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(110) })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    // Biseau : arête claire en haut, ombre interne en bas.
    bevel(
        ui.painter(),
        resp.response.rect.shrink(2.5),
        9.5,
        Color32::from_white_alpha((34.0 + 18.0 * h) as u8),
        Color32::from_black_alpha(140),
    );
    ctx.data_mut(|d| d.insert_temp(id, resp.response.rect));
    resp.inner
}

/// Rangée de boutons alignés à droite, de hauteur fixe.
fn row_right(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(w, 36.0), Layout::right_to_left(Align::Center), add);
}

/// Ligne d'en-tête de carte : titre à gauche, contrôle à droite, séparateur.
fn card_header(ui: &mut egui::Ui, title: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(semi(16.5)).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    divider(ui);
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.5_f32, BORDER_SUBTLE));
    ui.add_space(10.0);
}

/// Contrôle segmenté en lecture seule (le segment actif est vert).
fn segmented(ui: &mut egui::Ui, salt: &str, items: &[&str], active: usize) -> Option<usize> {
    let font = semi(13.0);
    let galleys: Vec<_> = items.iter().map(|s| ui.painter().layout_no_wrap(s.to_string(), font.clone(), TEXT)).collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 22.0).collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total + 4.0, 30.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(7), INPUT.gamma_multiply(0.6), Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
    let mut x = rect.left() + 2.0;
    let mut seg = Vec::new();
    for w in &widths {
        seg.push(Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(*w, rect.height() - 4.0)));
        x += w;
    }
    // Identifiant propre à chaque sélecteur : deux sélecteurs dans le même
    // conteneur partageaient sinon leur animation et leurs zones de clic.
    let sid = Id::new(("segmented", salt));
    let hx = tween(ui.ctx(), sid.with("seg"), seg[active].left(), 0.28);
    let hw = tween(ui.ctx(), sid.with("segw"), seg[active].width(), 0.28);
    p.rect_filled(Rect::from_min_size(Pos2::new(hx, seg[active].top()), Vec2::new(hw, seg[active].height())), CornerRadius::same(5), ACCENT_SOFT);
    let mut clicked = None;
    for (k, (g, r)) in galleys.into_iter().zip(seg).enumerate() {
        let resp = ui.interact(r, sid.with(("seg-click", k)), Sense::click());
        let h = hover_t(ui.ctx(), resp.id, resp.hovered() && k != active);
        let c = if k == active { Color32::WHITE } else { mix(DIM, TEXT, h) };
        text_mid(ui.painter(), r.center(), g.text(), font.clone(), c);
        if resp.clicked() && k != active {
            clicked = Some(k);
        }
    }
    clicked
}

/// Petite étiquette en capitales (ACTIF, INSTALLÉ…).
fn pill(ui: &mut egui::Ui, text: &str, fill: Color32, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), semi(11.5), color);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 20.0, 24.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0_f32, BORDER.gamma_multiply(0.6)), StrokeKind::Inside);
    bevel(ui.painter(), rect.shrink(1.5), 4.5, Color32::from_white_alpha(30), Color32::from_black_alpha(60));
    text_mid(ui.painter(), rect.center(), text, semi(11.5), color);
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Primary,
    Ghost,
    Danger,
}

/// Bouton dessiné à la main : couleur qui fond au survol, léger
/// enfoncement au clic.
fn button(ui: &mut egui::Ui, text: &str, kind: Kind) -> egui::Response {
    let font = semi(14.0);
    let g = ui.painter().layout_no_wrap(text.to_string(), font, TEXT);
    let size = Vec2::new(g.size().x + 30.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let ctx = ui.ctx().clone();
    let h = hover_t(&ctx, resp.id, enabled && resp.hovered());
    let down = ctx.animate_bool_with_time_and_easing(resp.id.with("down"), enabled && resp.is_pointer_button_down_on(), 0.08, easing::quadratic_out);
    let (fill, fill_h, stroke, stroke_h, txt) = match kind {
        Kind::Primary => (ACCENT_SOFT, ACCENT, ACCENT_SOFT, ACCENT_STRONG, Color32::WHITE),
        Kind::Ghost => (ELEVATED.gamma_multiply(0.0), ELEVATED, BORDER, BORDER_FOCUS, MUTED),
        Kind::Danger => (DANGER_SOFT, Color32::from_rgb(170, 52, 46), DANGER_SOFT, DANGER, Color32::WHITE),
    };
    let r = Rect::from_center_size(rect.center() + Vec2::new(0.0, down), rect.size() * (1.0 - 0.025 * down));
    let (fill, stroke, txt) = if enabled {
        (mix(fill, fill_h, h), mix(stroke, stroke_h, h), mix(txt, Color32::WHITE, h))
    } else if kind == Kind::Primary {
        (ACCENT_DEEP, ACCENT_DEEP, Color32::from_rgb(150, 200, 158))
    } else {
        (Color32::TRANSPARENT, BORDER_SUBTLE, DIM)
    };
    let p = ui.painter();
    p.rect(r, CornerRadius::same(7), fill, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    if enabled && kind != Kind::Ghost {
        // Biseau qui s'inverse quand le bouton est enfoncé.
        let (light, dark) = (Color32::from_white_alpha(70), Color32::from_black_alpha(100));
        bevel(p, r.shrink(1.5), 5.5, mix(light, dark, down), mix(dark, light, down));
    } else if enabled {
        bevel(p, r.shrink(1.5), 5.5, Color32::from_white_alpha((22.0 + 20.0 * h) as u8), Color32::from_black_alpha(80));
    }
    text_mid(p, r.center(), text, semi(14.0), txt);
    let label = text.to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &label));
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.with_focus_ring()
}

/// Bouton de la barre de titre (fond qui apparaît au survol, rouge pour Fermer).
fn window_button(ui: &mut egui::Ui, r: Rect, id: &str, tip: &str, close: bool) -> egui::Response {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    let h = hover_t(ui.ctx(), resp.id, resp.hovered());
    let fill = if close { Color32::from_rgb(196, 43, 28) } else { ELEVATED };
    ui.painter().rect_filled(r, CornerRadius::same(6), fill.gamma_multiply(h));
    let tip = tip.to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &tip));
    resp.on_hover_text(tip)
}

/// Logo du launcher, ou son initiale sur une pastille de couleur.
/// Logo intégré (64×64 RGBA) quand le launcher n'est pas installé.
fn builtin_logo(id: &str) -> Option<&'static [u8]> {
    Some(match id {
        "epic" => include_bytes!("../assets/launchers/epic.rgba"),
        "riot" => include_bytes!("../assets/launchers/riot.rgba"),
        "steam" => include_bytes!("../assets/launchers/steam.rgba"),
        "battlenet" => include_bytes!("../assets/launchers/battlenet.rgba"),
        "ubisoft" => include_bytes!("../assets/launchers/ubisoft.rgba"),
        "roblox" => include_bytes!("../assets/launchers/roblox.rgba"),
        _ => return None,
    })
}

fn launcher_icon(ui: &mut egui::Ui, name: &str, icon: Option<&egui::TextureHandle>, accent: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    match icon {
        Some(tex) => {
            p.image(tex.id(), rect, uv(), Color32::WHITE);
        }
        None => {
            p.circle_filled(rect.center(), size / 2.0, accent);
            let initial = name.chars().next().unwrap_or('?').to_string();
            text_mid(p, rect.center(), &initial, heavy(size * 0.5), Color32::BLACK);
        }
    }
}

/// Initiale du compte sur un carré arrondi, teinte dérivée du nom.
fn avatar(ui: &mut egui::Ui, name: &str, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
    let hue = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let color: Color32 = egui::ecolor::Hsva::new(hue as f32 / 360.0, 0.45, 0.55, 1.0).into();
    let p = ui.painter();
    // Compte actif : anneau vert autour, avec un petit espace égal sur les 4 côtés.
    let on = ui.ctx().animate_bool_with_time_and_easing(ui.id().with(("avatar", name)), active, 0.25, easing::cubic_out);
    let inner = rect.shrink(4.0 * on);
    if on > 0.0 {
        p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(2.0_f32, ACCENT_STRONG.gamma_multiply(on)), StrokeKind::Inside);
    }
    let radius = (8.0 - 2.5 * on).round() as u8;
    p.rect_filled(inner, CornerRadius::same(radius), color);
    bevel(p, inner.shrink(0.5), radius as f32 - 0.5, Color32::from_white_alpha(60), Color32::from_black_alpha(60));
    let initial = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    text_mid(p, inner.center(), &initial, heavy(17.0 - 2.0 * on), Color32::WHITE);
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
                CornerRadius::same(9),
                Stroke::new(2.0_f32, ACCENT_STRONG),
                StrokeKind::Outside,
            );
        }
        self
    }
}

/// Bouton icône « corbeille » dessiné en vecteur, avec info-bulle.
fn trash_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    let h = hover_t(ui.ctx(), resp.id, resp.hovered() || resp.has_focus());
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(7),
        DANGER_SOFT.gamma_multiply(0.6 * h),
        Stroke::new(1.0_f32, mix(BORDER, DANGER, h)),
        StrokeKind::Inside,
    );
    let st = Stroke::new(1.6_f32, mix(DIM, Color32::from_rgb(255, 180, 172), h));
    let o = rect.center();
    let v = |x: f32, y: f32| o + Vec2::new(x, y);
    // Le couvercle se soulève légèrement au survol.
    let lid = -1.5 * h;
    p.line_segment([v(-7.0, -5.0 + lid), v(7.0, -5.0 + lid)], st);
    p.line_segment([v(-2.5, -8.0 + lid), v(2.5, -8.0 + lid)], st);
    p.line_segment([v(-2.5, -8.0 + lid), v(-2.5, -5.0 + lid)], st);
    p.line_segment([v(2.5, -8.0 + lid), v(2.5, -5.0 + lid)], st);
    p.line_segment([v(-5.5, -3.0), v(-4.5, 8.0)], st);
    p.line_segment([v(5.5, -3.0), v(4.5, 8.0)], st);
    p.line_segment([v(-4.5, 8.0), v(4.5, 8.0)], st);
    p.line_segment([v(-1.8, -0.5), v(-1.5, 5.0)], st);
    p.line_segment([v(1.8, -0.5), v(1.5, 5.0)], st);
    let label = label.to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).with_focus_ring()
}

/// Effet de biseau sur un rectangle arrondi : liseré clair sur le haut
/// (coins compris), liseré sombre sur le bas.
fn bevel(p: &egui::Painter, rect: Rect, radius: f32, light: Color32, dark: Color32) {
    use std::f32::consts::PI;
    let r = radius.min(rect.height() / 2.0).max(0.0);
    let ext = (rect.height() * 0.3).min(12.0);
    let arc = |c: Pos2, a0: f32, a1: f32, out: &mut Vec<Pos2>| {
        for i in 0..=8 {
            let a = a0 + (a1 - a0) * i as f32 / 8.0;
            out.push(c + Vec2::angled(a) * r);
        }
    };
    let mut top = vec![Pos2::new(rect.left(), rect.top() + r + ext)];
    arc(Pos2::new(rect.left() + r, rect.top() + r), PI, 1.5 * PI, &mut top);
    arc(Pos2::new(rect.right() - r, rect.top() + r), 1.5 * PI, 2.0 * PI, &mut top);
    top.push(Pos2::new(rect.right(), rect.top() + r + ext));
    p.add(egui::Shape::line(top, Stroke::new(1.0_f32, light)));
    let mut bottom = vec![Pos2::new(rect.right(), rect.bottom() - r - ext)];
    arc(Pos2::new(rect.right() - r, rect.bottom() - r), 0.0, 0.5 * PI, &mut bottom);
    arc(Pos2::new(rect.left() + r, rect.bottom() - r), 0.5 * PI, PI, &mut bottom);
    bottom.push(Pos2::new(rect.left(), rect.bottom() - r - ext));
    p.add(egui::Shape::line(bottom, Stroke::new(1.0_f32, dark)));
}

fn plus_icon(p: &egui::Painter, c: Pos2, r: f32, angle: f32, color: Color32, width: f32) {
    let rot = egui::emath::Rot2::from_angle(angle);
    let a = rot * Vec2::new(r, 0.0);
    let b = rot * Vec2::new(0.0, r);
    p.line_segment([c - a, c + a], Stroke::new(width, color));
    p.line_segment([c - b, c + b], Stroke::new(width, color));
}

/// Punaise : penchée quand inactive, droite quand la fenêtre est épinglée.
/// Champ mot de passe avec un œil cliquable pour afficher / masquer.
fn pw_edit(ui: &mut egui::Ui, text: &mut String, hint: &str, focus: bool, width: f32, size: f32, center: bool) -> egui::Response {
    let id = ui.id().with(("pw-eye", hint));
    let shown: bool = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    let mut edit = egui::TextEdit::singleline(text)
        .id(id.with("edit"))
        .password(!shown)
        .hint_text(hint)
        .font(FontId::proportional(size))
        .desired_width(width)
        .margin(Margin { left: 12, right: 36, top: 9, bottom: 9 });
    if center {
        edit = edit.horizontal_align(Align::Center);
    }
    let r = ui.add(edit);
    if focus {
        r.request_focus();
    }
    let eye_r = Rect::from_center_size(Pos2::new(r.rect.right() - 19.0, r.rect.center().y), Vec2::splat(26.0));
    let tip = if shown { tr("Hide the password", "Masquer le mot de passe") } else { tr("Show the password", "Afficher le mot de passe") };
    let eye = ui.interact(eye_r, id.with("btn"), Sense::click()).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = hover_t(ui.ctx(), eye.id, eye.hovered());
    eye_icon(ui.painter(), eye_r.center(), mix(DIM, TEXT, h.max(if shown { 0.6 } else { 0.0 })), shown);
    if eye.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, !shown));
        // Garde le curseur dans le champ.
        r.request_focus();
    }
    r
}

fn eye_icon(p: &egui::Painter, c: Pos2, color: Color32, open: bool) {
    let st = Stroke::new(1.6_f32, color);
    let pts = |sign: f32| -> Vec<Pos2> {
        (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0;
                let x = -8.0 + 16.0 * t;
                let y = sign * 5.0 * (std::f32::consts::PI * t).sin();
                c + Vec2::new(x, y)
            })
            .collect()
    };
    p.add(egui::Shape::line(pts(-1.0), st));
    p.add(egui::Shape::line(pts(1.0), st));
    p.circle_stroke(c, 2.3, st);
    if !open {
        p.line_segment([c + Vec2::new(-7.0, -6.0), c + Vec2::new(7.0, 6.0)], Stroke::new(1.8_f32, color));
    }
}

fn cog_icon(p: &egui::Painter, c: Pos2, color: Color32, rot: f32) {
    let st = Stroke::new(1.7_f32, color);
    let teeth = 8;
    let mut pts = Vec::new();
    for i in 0..teeth * 4 {
        let a = rot + i as f32 / (teeth * 4) as f32 * std::f32::consts::TAU;
        let r = if (i / 2) % 2 == 0 { 7.6 } else { 5.6 };
        pts.push(c + Vec2::angled(a) * r);
    }
    p.add(egui::Shape::closed_line(pts, st));
    p.circle_stroke(c, 2.4, st);
}

#[allow(dead_code)]
fn lock_icon(p: &egui::Painter, c: Pos2, color: Color32, on: f32) {
    let st = Stroke::new(1.7_f32, color);
    let body = Rect::from_center_size(c + Vec2::new(0.0, 3.0), Vec2::new(13.0, 9.5));
    p.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Middle);
    // Anse : s'ouvre (décalée vers le haut) quand aucun mot de passe.
    let lift = (1.0 - on) * 2.5;
    let top = c + Vec2::new(0.0, -2.0 - lift);
    let pts: Vec<Pos2> = (0..=12)
        .map(|i| {
            let a = std::f32::consts::PI * (i as f32 / 12.0);
            top + Vec2::new(-4.0 * a.cos(), -4.0 * a.sin())
        })
        .collect();
    p.add(egui::Shape::line(pts, st));
    p.line_segment([top + Vec2::new(-4.0, 0.0), Pos2::new(top.x - 4.0, body.top() - lift * 0.0)], st);
    p.line_segment([top + Vec2::new(4.0, 0.0), Pos2::new(top.x + 4.0, body.top() - lift)], st);
    p.circle_filled(body.center(), 1.3, color);
}

fn pin_icon(p: &egui::Painter, c: Pos2, color: Color32, on: f32) {
    let rot = egui::emath::Rot2::from_angle((1.0 - on) * 0.6);
    let pt = |x: f32, y: f32| c + rot * Vec2::new(x, y);
    let st = Stroke::new(1.7_f32, color);
    p.line_segment([pt(-4.0, -7.0), pt(4.0, -7.0)], st);
    p.line_segment([pt(-2.5, -7.0), pt(-2.5, -1.0)], st);
    p.line_segment([pt(2.5, -7.0), pt(2.5, -1.0)], st);
    p.line_segment([pt(-6.0, 1.0), pt(6.0, 1.0)], st);
    p.line_segment([pt(-2.5, -1.0), pt(-6.0, 1.0)], st);
    p.line_segment([pt(2.5, -1.0), pt(6.0, 1.0)], st);
    p.line_segment([pt(0.0, 1.0), pt(0.0, 8.0)], st);
}

/// Texte centré visuellement : horizontalement sur ses glyphes, verticalement
/// sur la hauteur des majuscules (les jambages ne décalent pas le texte).
fn text_mid(p: &egui::Painter, center: Pos2, text: &str, font: FontId, color: Color32) {
    let g = p.layout_no_wrap(text.to_string(), font.clone(), color);
    let cap = p.layout_no_wrap("H".into(), font, color);
    let x = center.x - (g.mesh_bounds.min.x + g.mesh_bounds.max.x) / 2.0;
    let y = center.y - (cap.mesh_bounds.min.y + cap.mesh_bounds.max.y) / 2.0;
    p.galley(Pos2::new(x, y), g, color);
}

/// Mélange de deux couleurs (alpha compris).
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()), f(a.a(), b.a()))
}
