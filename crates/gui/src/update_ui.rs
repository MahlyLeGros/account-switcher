//! Mises à jour dans l'interface : vérification sur GitHub en arrière-plan,
//! notification qui glisse sous la barre de titre, bouton dans la barre,
//! carte dans les Paramètres et écran de mise à jour animé (anneau de
//! progression autour du logo, étapes, barre qui scintille).

use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, emath::easing, Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use switcher_core::update::{self as upd, Release};
use switcher_core::{lang::t as tr, tf, Store};

use super::*;

/// Nouvelle vérification automatique toutes les 6 heures si l'appli reste ouverte.
const RECHECK: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(super) enum Stage {
    Download,
    Verify,
    Install,
    Restart,
}

#[derive(Default)]
pub(super) struct Dl {
    got: u64,
    total: u64,
    cancel: bool,
    result: Option<Result<PathBuf, String>>,
}

pub(super) struct Screen {
    rel: Release,
    at: Instant,
    shared: Arc<Mutex<Dl>>,
    stage: Stage,
    stage_at: Instant,
    error: Option<String>,
    file: Option<PathBuf>,
    /// Progression affichée (suit la vraie en douceur).
    shown: f32,
    /// Débit lissé (octets/s) pour l'affichage.
    speed: f32,
    last: (Instant, u64),
}

pub(super) struct Updater {
    pub on: bool,
    rx: Option<mpsc::Receiver<Result<Option<Release>, String>>>,
    /// Vérification lancée à la main (Paramètres) : afficher le résultat.
    manual: bool,
    last_check: Option<Instant>,
    pub available: Option<Release>,
    /// Notification fermée avec « Plus tard ».
    dismissed: bool,
    pub screen: Option<Screen>,
    /// Lancement juste après une mise à jour : petit écran « c'est fait ».
    pub done_splash: Option<Instant>,
    status: Option<String>,
}

impl Updater {
    pub fn new() -> Self {
        let mut args = std::env::args().skip(1);
        let updated = args.next().as_deref() == Some("--updated");
        Self {
            on: Store::open_default().map(|s| s.update_check()).unwrap_or(true),
            rx: None,
            manual: false,
            last_check: None,
            available: None,
            dismissed: false,
            screen: None,
            done_splash: updated.then(Instant::now),
            status: None,
        }
    }

    pub fn active(&self) -> bool {
        self.screen.is_some() || self.splash_t().is_some()
    }

    fn splash_t(&self) -> Option<f32> {
        let e = self.done_splash?.elapsed().as_secs_f32();
        (e < SPLASH).then_some(e)
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.rx.is_some() {
            self.manual |= manual;
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(upd::check());
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.manual = manual;
        self.last_check = Some(Instant::now());
        if manual {
            self.status = None;
        }
    }
}

const SPLASH: f32 = 1.9;

impl App {
    /// À chaque image : résultats de vérification, vérification périodique,
    /// avancement de l'écran de mise à jour.
    pub(super) fn update_tick(&mut self, ctx: &egui::Context) {
        let u = &mut self.upd;
        if u.on && u.screen.is_none() {
            let due = u.last_check.is_none_or(|t| t.elapsed() >= RECHECK);
            if due {
                u.check(ctx, false);
            }
            ctx.request_repaint_after(Duration::from_secs(900));
        }
        if let Some(rx) = &u.rx {
            match rx.try_recv() {
                Ok(r) => {
                    u.rx = None;
                    let manual = std::mem::take(&mut u.manual);
                    match r {
                        Ok(Some(rel)) => {
                            let new = u.available.as_ref().is_none_or(|a| a.version != rel.version);
                            if new || manual {
                                u.dismissed = false;
                            }
                            u.available = Some(rel);
                            u.status = None;
                        }
                        Ok(None) => {
                            u.available = None;
                            if manual {
                                u.status = Some(tf!("You have the latest version (v{}).", "Tu as la dernière version (v{}).", upd::CURRENT));
                            }
                        }
                        Err(e) => {
                            if manual {
                                u.status = Some(e);
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => u.rx = None,
            }
        }
        if let Some(t) = u.splash_t() {
            if t < SPLASH {
                ctx.request_repaint();
            }
        } else if u.done_splash.take().is_some() {
            // Fin de l'écran « mise à jour terminée » : la page normale entre en fondu.
            self.page_at = Instant::now();
            self.set_status(true, tf!("AccountSwitcher is up to date (v{}).", "AccountSwitcher est à jour (v{}).", upd::CURRENT));
        }
        self.screen_tick(ctx);
    }

    fn start_update(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.upd.available.clone() else { return };
        let shared = Arc::new(Mutex::new(Dl { total: rel.size, ..Default::default() }));
        let s2 = shared.clone();
        let r2 = rel.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let res = upd::download(&r2, |got, total| {
                let mut d = s2.lock().unwrap();
                d.got = got;
                d.total = total;
                if last.elapsed() >= Duration::from_millis(30) {
                    last = Instant::now();
                    ctx2.request_repaint();
                }
                !d.cancel
            });
            s2.lock().unwrap().result = Some(res);
            ctx2.request_repaint();
        });
        let now = Instant::now();
        self.upd.screen = Some(Screen {
            rel,
            at: now,
            shared,
            stage: Stage::Download,
            stage_at: now,
            error: None,
            file: None,
            shown: 0.0,
            speed: 0.0,
            last: (now, 0),
        });
        self.page_at = now;
        self.security = false;
        self.add = AddStep::Closed;
        self.confirm_delete = None;
    }

    fn screen_tick(&mut self, ctx: &egui::Context) {
        let Some(s) = &mut self.upd.screen else { return };
        if s.error.is_some() {
            return;
        }
        ctx.request_repaint();
        if s.stage == Stage::Download {
            let (got, total, result) = {
                let mut d = s.shared.lock().unwrap();
                (d.got, d.total, d.result.take())
            };
            let dt = s.last.0.elapsed().as_secs_f32();
            if dt >= 0.25 {
                let inst = (got.saturating_sub(s.last.1)) as f32 / dt;
                s.speed = if s.speed == 0.0 { inst } else { s.speed * 0.6 + inst * 0.4 };
                s.last = (Instant::now(), got);
            }
            let target = if total > 0 { got as f32 / total as f32 } else { 0.0 };
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            s.shown += (target - s.shown) * (1.0 - (-dt * 10.0).exp());
            match result {
                Some(Ok(f)) => {
                    s.file = Some(f);
                    s.stage = Stage::Verify;
                    s.stage_at = Instant::now();
                }
                Some(Err(e)) => s.error = Some(e),
                None => {}
            }
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        s.shown += (1.0 - s.shown) * (1.0 - (-dt * 12.0).exp());
        let e = s.stage_at.elapsed().as_secs_f32();
        match s.stage {
            Stage::Verify if e >= 0.55 => {
                s.stage = Stage::Install;
                s.stage_at = Instant::now();
            }
            Stage::Install if e >= 0.55 => {
                s.stage = Stage::Restart;
                s.stage_at = Instant::now();
            }
            Stage::Restart if e >= 0.75 => {
                let file = s.file.clone().unwrap_or_default();
                match upd::install(&file, upd::CURRENT,&s.rel) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(err) => {
                        let _ = std::fs::remove_file(&file);
                        s.error = Some(tf!("Could not install the update ({err}).", "Impossible d'installer la mise à jour ({err})."));
                    }
                }
                // Une seule tentative.
                s.stage_at = Instant::now() + Duration::from_secs(3600);
            }
            _ => {}
        }
    }

    // ---------- Bouton dans la barre de titre ----------
    /// Icône « télécharger » avec un point vert qui pulse. Renvoie vrai si cliquée.
    pub(super) fn update_button(&mut self, ui: &mut egui::Ui, r: Rect) {
        let ctx = ui.ctx().clone();
        let show = tween(&ctx, Id::new("upd-btn"), self.upd.available.is_some() as u8 as f32, 0.35);
        if show <= 0.01 {
            return;
        }
        let resp = super::window_button(ui, r, "win-update", tr("Update available", "Mise à jour disponible"), false);
        let h = hover_t(&ctx, resp.id, resp.hovered());
        let p = ui.painter().clone();
        let c = r.center() + Vec2::new(0.0, (1.0 - show) * -6.0);
        let col = mix(ACCENT, ACCENT_STRONG, h).gamma_multiply(show);
        let st = Stroke::new(1.9_f32, col);
        let bob = (ctx.input(|i| i.time) as f32 * 3.0).sin() * 1.2 * (1.0 - h);
        p.line_segment([c + Vec2::new(0.0, -7.0 + bob), c + Vec2::new(0.0, 2.5 + bob)], st);
        p.line_segment([c + Vec2::new(-4.0, -1.5 + bob), c + Vec2::new(0.0, 2.5 + bob)], st);
        p.line_segment([c + Vec2::new(4.0, -1.5 + bob), c + Vec2::new(0.0, 2.5 + bob)], st);
        p.line_segment([c + Vec2::new(-6.5, 7.0), c + Vec2::new(6.5, 7.0)], st);
        // Point qui pulse.
        let t = ctx.input(|i| i.time) as f32;
        let pulse = (t * 2.2).sin() * 0.5 + 0.5;
        let dot = c + Vec2::new(8.0, -7.0);
        p.circle_filled(dot, 3.0 + 3.5 * pulse, ACCENT_STRONG.gamma_multiply(0.35 * (1.0 - pulse) * show));
        p.circle_filled(dot, 3.0, ACCENT_STRONG.gamma_multiply(show));
        ctx.request_repaint_after(Duration::from_millis(33));
        if resp.clicked() && !self.locked && self.busy.is_none() && !self.upd.active() {
            self.upd.dismissed = false;
            self.start_update(&ctx);
        }
    }

    // ---------- Notification ----------
    pub(super) fn update_notice(&mut self, ctx: &egui::Context) {
        let visible = self.upd.available.is_some() && !self.upd.dismissed && !self.locked && !self.upd.active();
        let a = tween(ctx, Id::new("upd-notice"), visible as u8 as f32, 0.35);
        if a <= 0.01 {
            return;
        }
        let Some(rel) = self.upd.available.clone() else { return };
        let mut go = false;
        let mut later = false;
        egui::Area::new(Id::new("upd-notice-area"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_TOP, Vec2::new(-14.0 + (1.0 - a) * 24.0, 46.0 + 12.0))
            .show(ctx, |ui| {
                ui.multiply_opacity(a);
                let r = Frame::new()
                    .fill(ELEVATED)
                    .stroke(Stroke::new(1.0_f32, ACCENT_SOFT))
                    .corner_radius(CornerRadius::same(11))
                    .inner_margin(Margin::symmetric(14, 12))
                    .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 22, spread: 0, color: Color32::from_black_alpha(170) })
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (ir, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                            let p = ui.painter();
                            p.circle_filled(ir.center(), 15.0, ACCENT_DEEP);
                            let t = ui.ctx().input(|i| i.time) as f32;
                            let ring = (t * 1.4).fract();
                            p.circle_stroke(ir.center(), 15.0 + ring * 6.0, Stroke::new(1.5_f32, ACCENT_STRONG.gamma_multiply(0.6 * (1.0 - ring))));
                            let c = ir.center();
                            let st = Stroke::new(2.0_f32, ACCENT_STRONG);
                            p.line_segment([c + Vec2::new(0.0, -6.0), c + Vec2::new(0.0, 4.0)], st);
                            p.line_segment([c + Vec2::new(-4.0, 0.0), c + Vec2::new(0.0, 4.0)], st);
                            p.line_segment([c + Vec2::new(4.0, 0.0), c + Vec2::new(0.0, 4.0)], st);
                            p.line_segment([c + Vec2::new(-5.5, 7.5), c + Vec2::new(5.5, 7.5)], st);
                            ui.ctx().request_repaint_after(Duration::from_millis(33));
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(RichText::new(tr("Update available", "Mise à jour disponible")).font(semi(15.0)).color(TEXT));
                                ui.label(RichText::new(format!("v{}  →  v{}", upd::CURRENT, rel.version)).size(13.0).color(DIM));
                            });
                        });
                        let notes = notes_for_lang(&rel.notes);
                        if !notes.is_empty() {
                            ui.add_space(8.0);
                            bullets(ui, &notes, 3, 12.5);
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add_enabled_ui(self.busy.is_none(), |ui| {
                                if button(ui, tr("Update now", "Mettre à jour"), Kind::Primary).clicked() {
                                    go = true;
                                }
                            });
                            if button(ui, tr("Later", "Plus tard"), Kind::Ghost).clicked() {
                                later = true;
                            }
                        });
                    });
                bevel(ui.painter(), r.response.rect.shrink(1.5), 9.5, Color32::from_white_alpha(30), Color32::from_black_alpha(90));
            });
        if go {
            self.start_update(ctx);
        }
        if later {
            self.upd.dismissed = true;
        }
    }

    // ---------- Carte dans les Paramètres ----------
    pub(super) fn update_card(&mut self, ui: &mut egui::Ui, busy: bool) {
        let ctx = ui.ctx().clone();
        card(ui, Id::new("upd-card"), self.upd.available.is_some(), |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(tr("Updates", "Mises à jour")).font(semi(16.5)).color(TEXT));
                    let sub = if let Some(rel) = &self.upd.available {
                        tf!("Version {} is available (you have {}).", "La version {} est disponible (tu as la {}).", rel.version, upd::CURRENT)
                    } else if self.upd.rx.is_some() && self.upd.manual {
                        tr("Checking…", "Vérification…").to_string()
                    } else if let Some(s) = &self.upd.status {
                        s.clone()
                    } else {
                        tf!(
                            "Version {}. Checks GitHub only, never the game servers.",
                            "Version {}. Vérifie seulement sur GitHub, jamais les serveurs des jeux.",
                            upd::CURRENT
                        )
                    };
                    ui.label(RichText::new(sub).size(13.5).color(DIM));
                });
                let w = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(w, 40.0), Layout::right_to_left(Align::Center), |ui| {
                    let off_on = [tr("Off", "Non"), tr("On", "Oui")];
                    if let Some(k) = segmented(ui, "upd-auto", &off_on, self.upd.on as usize) {
                        self.upd.on = k == 1;
                        if let Err(e) = Store::open_default().and_then(|s| s.set_update_check(self.upd.on)) {
                            self.set_status(false, e.to_string());
                        }
                        if !self.upd.on {
                            self.upd.available = None;
                            self.upd.status = None;
                        }
                    }
                    ui.label(RichText::new(tr("Auto", "Auto")).size(13.0).color(DIM));
                    ui.add_space(6.0);
                    if self.upd.available.is_some() {
                        if ui.add_enabled_ui(!busy, |ui| button(ui, tr("Update", "Mettre à jour"), Kind::Primary)).inner.clicked() {
                            self.start_update(&ctx);
                        }
                    } else {
                        let checking = self.upd.rx.is_some() && self.upd.manual;
                        if ui.add_enabled_ui(!checking, |ui| button(ui, tr("Check now", "Vérifier"), Kind::Ghost)).inner.clicked() {
                            self.upd.check(&ctx, true);
                        }
                    }
                });
            });
        });
    }

    // ---------- Écran de mise à jour ----------
    pub(super) fn update_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let top = ui.cursor().top();
        let time = ctx.input(|i| i.time) as f32;
        let splash = self.upd.splash_t();
        let (progress, stage, error, version, at, notes, got, total, speed) = match (&self.upd.screen, splash) {
            (Some(s), _) => {
                let d = s.shared.lock().unwrap();
                (s.shown, s.stage, s.error.clone(), s.rel.version.clone(), s.at, notes_for_lang(&s.rel.notes), d.got, d.total, s.speed)
            }
            (None, Some(_)) => (1.0, Stage::Restart, None, upd::CURRENT.to_string(), self.upd.done_splash.unwrap(), String::new(), 0, 0, 0.0),
            _ => return,
        };
        let done = splash.is_some();
        let intro = easing::cubic_out((at.elapsed().as_secs_f32() / 0.5).clamp(0.0, 1.0));
        // Sortie de l'écran « terminé » : fondu.
        let outro = splash.map(|t| easing::cubic_in(((t - (SPLASH - 0.35)) / 0.35).clamp(0.0, 1.0))).unwrap_or(0.0);
        ui.multiply_opacity(1.0 - outro);

        ui.vertical_centered(|ui| {
            ui.add_space(14.0);
            // Anneau de progression autour du logo.
            let size = 118.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
            let p = ui.painter();
            let c = rect.center();
            let rad = 44.0 * (0.85 + 0.15 * intro);
            let breathe = (time * 2.0).sin() * 0.5 + 0.5;
            let err = error.is_some();
            let accent = if err { DANGER } else { ACCENT_STRONG };
            // Halo qui respire.
            for i in 0..3 {
                let k = i as f32;
                p.circle_filled(c, rad + 8.0 + k * 5.0 + breathe * 3.0, accent.gamma_multiply(0.035 * (3.0 - k) * intro));
            }
            p.circle_filled(c, rad - 3.0, SURFACE);
            p.circle_stroke(c, rad, Stroke::new(5.0_f32, BORDER_SUBTLE));
            let start = -std::f32::consts::FRAC_PI_2;
            let (a0, sweep) = if stage == Stage::Download && total == 0 && !err {
                // Taille inconnue : arc qui tourne.
                (start + time * 4.0, 1.4)
            } else {
                (start, progress.clamp(0.0, 1.0) * std::f32::consts::TAU)
            };
            if sweep > 0.01 {
                let n = ((sweep / std::f32::consts::TAU) * 96.0).ceil().max(2.0) as usize;
                let pts: Vec<Pos2> = (0..=n).map(|i| c + Vec2::angled(a0 + sweep * i as f32 / n as f32) * rad).collect();
                let tip = *pts.last().unwrap();
                p.add(egui::Shape::line(pts, Stroke::new(5.0_f32, accent)));
                if !done && sweep < std::f32::consts::TAU - 0.05 {
                    p.circle_filled(tip, 6.0 + breathe * 2.0, accent.gamma_multiply(0.25));
                    p.circle_filled(tip, 3.6, Color32::WHITE.gamma_multiply(0.9));
                }
            }
            // Logo, qui laisse place à une coche à la fin.
            let fin = if stage == Stage::Restart && !err {
                if done { 1.0 } else { easing::back_out((self.upd.screen.as_ref().map(|s| s.stage_at.elapsed().as_secs_f32()).unwrap_or(1.0) / 0.4).clamp(0.0, 1.0)) }
            } else {
                0.0
            };
            let logo = 46.0 * (1.0 - 0.25 * fin.min(1.0));
            if !err {
                p.image(self.logo.id(), Rect::from_center_size(c, Vec2::splat(logo)), uv(), Color32::WHITE.gamma_multiply(1.0 - fin.min(1.0) * 0.85));
            }
            if fin > 0.0 {
                p.circle_filled(c, 26.0 * fin, ACCENT);
                let s = fin.min(1.0);
                let pts = vec![c + Vec2::new(-10.0, 0.5) * s, c + Vec2::new(-3.0, 7.5) * s, c + Vec2::new(11.0, -7.0) * s];
                p.add(egui::Shape::line(pts, Stroke::new(3.2_f32, Color32::WHITE)));
            }
            if err {
                p.circle_filled(c, 22.0, DANGER_SOFT);
                text_mid(p, c, "!", heavy(26.0), Color32::WHITE);
            }

            ui.add_space(10.0);
            let title = if done {
                tf!("Updated to v{}", "Mise à jour vers la v{} terminée", version)
            } else if err {
                tr("The update didn't go through", "La mise à jour n'a pas abouti").to_string()
            } else {
                tf!("Updating to v{}", "Mise à jour vers la v{}", version)
            };
            ui.label(RichText::new(title).font(heavy(21.0)).color(TEXT));
            ui.add_space(2.0);
            let sub = if let Some(e) = &error {
                e.clone()
            } else if done {
                tr("Everything is ready. Your accounts are untouched.", "Tout est prêt. Tes comptes n'ont pas bougé.").to_string()
            } else {
                match stage {
                    Stage::Download if total > 0 => {
                        let mb = |b: u64| b as f32 / 1_048_576.0;
                        let sp = if speed > 0.0 { format!("  ·  {:.1} MB/s", speed / 1_048_576.0) } else { String::new() };
                        tf!("Downloading…  {:.1} / {:.1} MB{}", "Téléchargement…  {:.1} / {:.1} Mo{}", mb(got), mb(total), sp.replace("MB/s", if switcher_core::lang::fr() { "Mo/s" } else { "MB/s" }))
                    }
                    Stage::Download => tr("Downloading…", "Téléchargement…").to_string(),
                    Stage::Verify => tr("Checking the file…", "Vérification du fichier…").to_string(),
                    Stage::Install => tr("Installing…", "Installation…").to_string(),
                    Stage::Restart => tr("Restarting…", "Redémarrage…").to_string(),
                }
            };
            ui.label(RichText::new(sub).size(13.5).color(if err { DANGER } else { DIM }));
            ui.add_space(16.0);

            // Barre de progression avec reflet qui glisse.
            let bw = ui.available_width().min(380.0);
            let (bar, _) = ui.allocate_exact_size(Vec2::new(bw, 8.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(bar, CornerRadius::same(4), INPUT.gamma_multiply(0.7));
            let frac = if stage == Stage::Download && total == 0 && !err { 0.0 } else { progress.clamp(0.0, 1.0) };
            if frac > 0.0 {
                let fill = Rect::from_min_size(bar.min, Vec2::new((bw * frac).max(8.0), bar.height()));
                p.rect_filled(fill, CornerRadius::same(4), if err { DANGER_SOFT } else { ACCENT });
                if !err && !done {
                    let x = fill.left() + ((time * 0.9).fract() * (fill.width() + 80.0)) - 40.0;
                    let shine = Rect::from_center_size(Pos2::new(x, fill.center().y), Vec2::new(40.0, fill.height()));
                    let clip = p.with_clip_rect(fill);
                    for i in 0..8 {
                        let k = i as f32 / 8.0;
                        let w = shine.width() * (1.0 - k);
                        clip.rect_filled(Rect::from_center_size(shine.center(), Vec2::new(w, shine.height())), CornerRadius::same(4), Color32::from_white_alpha(9));
                    }
                }
                p.rect_filled(Rect::from_min_size(fill.min, Vec2::new(fill.width(), 1.0)), CornerRadius::ZERO, Color32::from_white_alpha(40));
            } else if stage == Stage::Download && !err {
                // Barre indéterminée.
                let x = bar.left() + (time * 0.7).fract() * (bw + 120.0) - 120.0;
                let seg = Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(120.0, bar.height())).intersect(bar);
                p.rect_filled(seg, CornerRadius::same(4), ACCENT);
            }

            // Étapes.
            ui.add_space(16.0);
            let steps = [
                (Stage::Download, tr("Download", "Téléchargement")),
                (Stage::Verify, tr("Check", "Vérification")),
                (Stage::Install, tr("Install", "Installation")),
                (Stage::Restart, tr("Restart", "Redémarrage")),
            ];
            let font = semi(12.5);
            let widths: Vec<f32> = steps.iter().map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x + 22.0).collect();
            let gap = 18.0;
            let total_w: f32 = widths.iter().sum::<f32>() + gap * (steps.len() - 1) as f32;
            let (row, _) = ui.allocate_exact_size(Vec2::new(total_w, 20.0), Sense::hover());
            let p = ui.painter();
            let mut x = row.left();
            for (i, ((st, label), w)) in steps.iter().zip(&widths).enumerate() {
                let state = if done || *st < stage { 2 } else if *st == stage { 1 } else { 0 };
                let k = tween(&ctx, Id::new(("upd-step", i)), state as f32, 0.3);
                let dc = Pos2::new(x + 7.0, row.center().y);
                let on = (k - 1.0).clamp(0.0, 1.0);
                let cur = k.min(1.0);
                let col = if err && state == 1 { DANGER } else { mix(mix(BORDER, ACCENT_STRONG, cur), ACCENT_STRONG, on) };
                if state == 1 && !err {
                    let pulse = (time * 3.0).sin() * 0.5 + 0.5;
                    p.circle_filled(dc, 6.0 + 3.0 * pulse, ACCENT_STRONG.gamma_multiply(0.18));
                }
                p.circle_filled(dc, 6.0, mix(SURFACE, col, on));
                p.circle_stroke(dc, 6.0, Stroke::new(1.6_f32, col));
                if on > 0.0 {
                    let pts = vec![dc + Vec2::new(-2.8, 0.2), dc + Vec2::new(-0.8, 2.3), dc + Vec2::new(3.0, -2.2)];
                    p.add(egui::Shape::line(pts, Stroke::new(1.5_f32, Color32::WHITE.gamma_multiply(on))));
                }
                let tc = mix(DIM, TEXT, cur);
                p.text(Pos2::new(x + 18.0, row.center().y), Align2::LEFT_CENTER, *label, font.clone(), tc);
                x += w + gap;
            }

            // Nouveautés.
            if !notes.is_empty() && !done {
                ui.add_space(18.0);
                let w = ui.available_width().min(460.0);
                ui.allocate_ui_with_layout(Vec2::new(w, 0.0), Layout::top_down(Align::Min), |ui| {
                    card(ui, Id::new("upd-notes"), false, |ui| {
                        ui.label(RichText::new(tr("What's new", "Nouveautés")).font(semi(14.5)).color(TEXT));
                        ui.add_space(4.0);
                        bullets(ui, &notes, 6, 13.0);
                    });
                });
            }

            ui.add_space(16.0);
            if err {
                let mut retry = false;
                let mut close = false;
                ui.horizontal(|ui| {
                    let w = 210.0;
                    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                    if button(ui, tr("Try again", "Réessayer"), Kind::Primary).clicked() {
                        retry = true;
                    }
                    if button(ui, tr("Close", "Fermer"), Kind::Ghost).clicked() {
                        close = true;
                    }
                });
                if retry {
                    self.upd.screen = None;
                    self.start_update(&ctx);
                } else if close {
                    self.upd.screen = None;
                    self.page_at = Instant::now();
                }
            } else if stage == Stage::Download && !done {
                if button(ui, tr("Cancel", "Annuler"), Kind::Ghost).clicked() {
                    if let Some(s) = &self.upd.screen {
                        s.shared.lock().unwrap().cancel = true;
                    }
                    self.upd.screen = None;
                    self.upd.dismissed = true;
                    self.page_at = Instant::now();
                }
            } else {
                // Même hauteur pour éviter un saut de la fenêtre.
                ui.allocate_exact_size(Vec2::new(1.0, 36.0), Sense::hover());
            }
            ui.add_space(8.0);
        });
        self.fit_bottom = Some(ui.min_rect().bottom().max(top));
    }
}

/// Les notes de version sont écrites en anglais puis en français, séparées
/// par une ligne vide : on garde la partie de la langue choisie.
fn notes_for_lang(notes: &str) -> String {
    let blocks: Vec<&str> = notes.split("\n\n").map(str::trim).filter(|b| !b.is_empty()).collect();
    let pick = match blocks.len() {
        0 => "",
        1 => blocks[0],
        n if switcher_core::lang::fr() => blocks[n - 1],
        _ => blocks[0],
    };
    pick.lines().map(|l| l.trim_start_matches(['-', '*', ' ']).trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// Liste à puces : les lignes trop longues restent alignées après la puce.
fn bullets(ui: &mut egui::Ui, notes: &str, max: usize, size: f32) {
    ui.spacing_mut().item_spacing.y = 3.0;
    for line in notes.lines().take(max) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            ui.label(RichText::new("•").size(size).color(ACCENT_STRONG));
            ui.add(egui::Label::new(RichText::new(line).size(size).color(MUTED)).wrap());
        });
    }
}

