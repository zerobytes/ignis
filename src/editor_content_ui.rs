//! Cached content metadata and human navigation; mutations use shared commands.
use super::*;
use crate::project_content::{Entry, Kind, Page, Query};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct State {
    root: Option<std::path::PathBuf>,
    revision: u64,
    scenes: Vec<String>,
    query: Query,
    search: String,
    search_at: Option<f64>,
    page: Option<Page>,
    tree: BTreeMap<String, Page>,
    expanded: BTreeSet<String>,
    history: Vec<String>,
    history_at: usize,
    previous: Vec<Option<String>>,
    selected: Option<Entry>,
    tiles: bool,
    refresh: bool,
    new_folder: Option<String>,
    creating: bool,
    error: String,
    inspect: Option<Entry>,
}
impl State {
    pub(super) fn command_result(&mut self, data: &serde_json::Value) {
        if data["saved"] == "authoring_scene" {
            self.refresh = true;
        }
        if data.get("content_folder_created").is_some() {
            self.creating = false;
            self.new_folder = None;
            self.refresh = true;
            self.error.clear();
        }
    }
    pub(super) fn error(&mut self, message: &str) {
        if self.creating {
            self.creating = false;
            self.error = message.into();
        }
    }
    fn load(&mut self, service: &Service) {
        self.page = None;
        self.error.clear();
        match service.browse_project_content(&self.query) {
            Ok(page) => self.page = Some(page),
            Err(e) => self.error = e.message,
        }
    }
    fn filter(&mut self, service: &Service) {
        self.query.search.clone_from(&self.search);
        self.search_at = None;
        self.query.after = None;
        self.previous.clear();
        self.selected = None;
        self.load(service);
    }
    fn tree_page(&mut self, service: &Service, folder: &str, more: bool) {
        let after = more
            .then(|| self.tree.get(folder).and_then(|p| p.next.clone()))
            .flatten();
        match service.browse_project_content(&Query {
            folder: folder.into(),
            folders_only: true,
            show_hidden: self.query.show_hidden,
            after,
            ..Default::default()
        }) {
            Ok(mut page) => {
                if more && let Some(old) = self.tree.get_mut(folder) {
                    old.entries.append(&mut page.entries);
                    old.next = page.next;
                } else {
                    self.tree.insert(folder.into(), page);
                }
            }
            Err(e) => {
                self.error = e.message;
            }
        }
    }
    fn navigate(&mut self, service: &Service, folder: String, remember: bool) {
        self.query.folder = folder.clone();
        self.search.clear();
        self.filter(service);
        if remember && self.history.get(self.history_at) != Some(&folder) {
            self.history
                .truncate((self.history_at + 1).min(self.history.len()));
            self.history.push(folder);
            if self.history.len() > 64 {
                self.history.remove(0);
            }
            self.history_at = self.history.len().saturating_sub(1);
        }
    }
    fn update(&mut self, service: &Service, width: f32) {
        let scenes = &service.project.as_ref().unwrap().scenes;
        if self.root.as_ref() != Some(&service.root) {
            *self = Self {
                root: Some(service.root.clone()),
                revision: service.content_revision,
                scenes: scenes.clone(),
                tiles: width >= 620.,
                ..Default::default()
            };
            self.expanded.insert(String::new());
            self.tree_page(service, "", false);
            self.navigate(service, String::new(), true);
        } else if self.refresh
            || self.scenes != *scenes
            || self.revision != service.content_revision
        {
            self.refresh = false;
            self.revision = service.content_revision;
            self.scenes.clone_from(scenes);
            self.tree.clear();
            // Reload only folders already expanded, not their entire subtrees.
            for folder in self.expanded.iter().cloned().collect::<Vec<_>>() {
                self.tree_page(service, &folder, false);
            }
            self.selected = None;
            self.load(service);
        }
    }
}
#[derive(Clone, Copy)]
enum Tool {
    Back,
    Forward,
    Up,
    Refresh,
    List,
    Tiles,
}
fn tool(ui: &mut egui::Ui, enabled: bool, active: bool, icon: Tool, text: &str) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(25.), egui::Sense::click());
    if !enabled {
        response = response.interact(egui::Sense::hover());
    }
    let color = if !enabled {
        design_ui::LINE
    } else if active {
        EMBER
    } else {
        design_ui::MUTED
    };
    if active || (enabled && response.hovered()) {
        ui.painter().rect_filled(
            rect,
            4,
            if active {
                Color32::from_rgb(61, 47, 38)
            } else {
                PANEL
            },
        );
    }
    let r = rect.shrink(6.);
    let p = |x: f32, y: f32| r.min + Vec2::new(x * r.width(), y * r.height());
    let line = |a, b| {
        ui.painter()
            .line_segment([a, b], egui::Stroke::new(1.3_f32, color));
    };
    match icon {
        Tool::Back => {
            line(p(0.7, 0.1), p(0.25, 0.5));
            line(p(0.25, 0.5), p(0.7, 0.9));
        }
        Tool::Forward => {
            line(p(0.3, 0.1), p(0.75, 0.5));
            line(p(0.75, 0.5), p(0.3, 0.9));
        }
        Tool::Up => {
            line(p(0.15, 0.4), p(0.5, 0.05));
            line(p(0.5, 0.05), p(0.85, 0.4));
            line(p(0.5, 0.05), p(0.5, 1.));
        }
        Tool::Refresh => {
            for (a, b) in [
                (p(0.9, 0.4), p(0.7, 0.1)),
                (p(0.7, 0.1), p(0.2, 0.1)),
                (p(0.2, 0.1), p(0.05, 0.6)),
                (p(0.05, 0.6), p(0.35, 0.9)),
                (p(0.35, 0.9), p(0.9, 0.8)),
                (p(0.9, 0.4), p(0.95, 0.05)),
                (p(0.9, 0.4), p(0.55, 0.4)),
            ] {
                line(a, b);
            }
        }
        Tool::List => {
            for y in [0.15, 0.5, 0.85] {
                line(p(0., y), p(0.12, y));
                line(p(0.3, y), p(1., y));
            }
        }
        Tool::Tiles => {
            for x in [0., 0.6] {
                for y in [0., 0.6] {
                    ui.painter().rect_stroke(
                        Rect::from_min_max(p(x, y), p(x + 0.4, y + 0.4)),
                        1,
                        egui::Stroke::new(1.0_f32, color),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    response.on_hover_text(text)
}
fn type_color(kind: Kind) -> Color32 {
    match kind {
        Kind::Folder => Color32::from_rgb(213, 180, 112),
        Kind::Scene | Kind::Texture => Color32::from_rgb(124, 180, 220),
        Kind::Botany | Kind::Terrain | Kind::Landform => Color32::from_rgb(121, 185, 145),
        Kind::Mesh | Kind::Character => Color32::from_rgb(176, 159, 219),
        Kind::Material | Kind::Particles => EMBER,
        Kind::Audio | Kind::Animation => Color32::from_rgb(210, 139, 170),
        _ => design_ui::MUTED,
    }
}
fn icon(ui: &egui::Ui, rect: Rect, kind: Kind) {
    let color = type_color(kind);
    if matches!(kind, Kind::Scene | Kind::Texture) {
        design_ui::scene_icon(ui, rect, color);
        return;
    }
    let r = rect.shrink(3.);
    let p = |x: f32, y: f32| r.min + Vec2::new(x * r.width(), y * r.height());
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.3_f32, color);
    let line = |a, b| {
        painter.line_segment([a, b], stroke);
    };
    match kind {
        Kind::Folder => {
            painter.rect_filled(
                Rect::from_min_max(p(0., 0.05), p(0.5, 0.28)),
                2,
                color.gamma_multiply(0.7),
            );
            painter.rect_filled(
                Rect::from_min_max(p(0., 0.2), p(1., 0.9)),
                3,
                color.gamma_multiply(0.15),
            );
            painter.rect_stroke(
                Rect::from_min_max(p(0., 0.2), p(1., 0.9)),
                3,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Kind::Mesh => {
            for (a, b) in [
                (p(0.5, 0.), p(0.95, 0.25)),
                (p(0.95, 0.25), p(0.95, 0.75)),
                (p(0.95, 0.75), p(0.5, 1.)),
                (p(0.5, 1.), p(0.05, 0.75)),
                (p(0.05, 0.75), p(0.05, 0.25)),
                (p(0.05, 0.25), p(0.5, 0.)),
                (p(0.05, 0.25), p(0.5, 0.5)),
                (p(0.95, 0.25), p(0.5, 0.5)),
                (p(0.5, 0.5), p(0.5, 1.)),
            ] {
                line(a, b);
            }
        }
        Kind::Material => {
            painter.circle_stroke(r.center(), r.width() * 0.43, stroke);
            line(p(0.25, 0.7), p(0.7, 0.25));
        }
        Kind::Character => {
            painter.circle_stroke(p(0.5, 0.22), r.width() * 0.17, stroke);
            line(p(0.5, 0.43), p(0.5, 0.95));
            line(p(0.05, 0.62), p(0.95, 0.62));
        }
        Kind::Botany => {
            line(p(0.5, 1.), p(0.5, 0.2));
            line(p(0.5, 0.6), p(0.05, 0.25));
            line(p(0.05, 0.25), p(0.45, 0.3));
            line(p(0.5, 0.75), p(0.95, 0.35));
            line(p(0.95, 0.35), p(0.55, 0.4));
        }
        Kind::Terrain | Kind::Landform => {
            line(p(0., 0.8), p(0.4, 0.15));
            line(p(0.4, 0.15), p(0.75, 0.8));
            line(p(0.6, 0.5), p(0.8, 0.25));
            line(p(0.8, 0.25), p(1., 0.8));
            line(p(0., 0.9), p(1., 0.9));
        }
        Kind::Audio => {
            for (x, h) in [
                (0.05, 0.2),
                (0.25, 0.6),
                (0.5, 1.),
                (0.75, 0.6),
                (0.95, 0.2),
            ] {
                line(p(x, 0.5 - h * 0.5), p(x, 0.5 + h * 0.5));
            }
        }
        Kind::Animation => {
            line(p(0.2, 0.1), p(0.9, 0.5));
            line(p(0.9, 0.5), p(0.2, 0.9));
            line(p(0.2, 0.9), p(0.2, 0.1));
        }
        Kind::Planet => {
            painter.circle_stroke(r.center(), r.width() * 0.4, stroke);
            line(p(0., 0.65), p(1., 0.35));
        }
        Kind::Particles => {
            for (x, y, s) in [
                (0.5, 0.5, 0.14),
                (0.1, 0.2, 0.07),
                (0.9, 0.1, 0.09),
                (0.2, 0.95, 0.09),
                (0.9, 0.8, 0.07),
            ] {
                painter.circle_filled(p(x, y), r.width() * s, color);
            }
        }
        _ => {
            painter.rect_stroke(r, 2, stroke, egui::StrokeKind::Inside);
            for y in [0.32, 0.52, 0.72] {
                line(p(0.22, y), p(0.78, y));
            }
        }
    }
}
enum TreeAction {
    Navigate(String),
    Toggle(String),
    More(String),
}
fn tree(
    ui: &mut egui::Ui,
    folder: &str,
    label: &str,
    depth: usize,
    state: &State,
    actions: &mut Vec<TreeAction>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.;
        ui.add_space(depth as f32 * 12.);
        let expanded = state.expanded.contains(folder);
        let (r, response) = ui.allocate_exact_size(Vec2::new(15., 24.), egui::Sense::click());
        let c = r.center();
        let points = if expanded {
            vec![
                c + Vec2::new(-3., -2.),
                c + Vec2::new(3., -2.),
                c + Vec2::new(0., 3.),
            ]
        } else {
            vec![
                c + Vec2::new(-2., -3.),
                c + Vec2::new(-2., 3.),
                c + Vec2::new(3., 0.),
            ]
        };
        ui.painter().add(egui::Shape::convex_polygon(
            points,
            design_ui::MUTED,
            egui::Stroke::NONE,
        ));
        if response.clicked() {
            actions.push(TreeAction::Toggle(folder.into()));
        }
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.), egui::Sense::hover());
        icon(ui, r, Kind::Folder);
        let selected = state.query.folder == folder;
        let response = ui.add(
            egui::Button::selectable(selected, egui::RichText::new(label).size(12.)).truncate(),
        );
        if response.clicked() {
            actions.push(TreeAction::Navigate(folder.into()));
        }
        response.on_hover_text(if folder.is_empty() {
            "Raiz do projeto"
        } else {
            folder
        });
    });
    if state.expanded.contains(folder)
        && let Some(page) = state.tree.get(folder)
    {
        for entry in &page.entries {
            tree(ui, &entry.path, &entry.name, depth + 1, state, actions);
        }
        if page.next.is_some() && ui.small_button("Mais pastas…").clicked() {
            actions.push(TreeAction::More(folder.into()));
        }
    }
}
fn entry(
    ui: &mut egui::Ui,
    e: &Entry,
    selected: bool,
    tiles: bool,
    status: &str,
    list_width: f32,
) -> egui::Response {
    let size = if tiles {
        Vec2::new(112., 98.)
    } else {
        Vec2::new(list_width, 43.)
    };
    let (r, response) = ui.allocate_exact_size(size, egui::Sense::click());
    ui.painter().rect_filled(
        r,
        4,
        if selected {
            Color32::from_rgb(61, 47, 38)
        } else if response.hovered() {
            PANEL
        } else {
            BG
        },
    );
    if selected {
        ui.painter().rect_stroke(
            r,
            4,
            egui::Stroke::new(1.0_f32, EMBER.gamma_multiply(0.55)),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect = if tiles {
        Rect::from_center_size(r.center_top() + Vec2::new(0., 27.), Vec2::splat(36.))
    } else {
        Rect::from_min_size(r.min + Vec2::new(5., 7.), Vec2::splat(29.))
    };
    icon(ui, icon_rect, e.kind);
    let pos = if tiles {
        r.center_top() + Vec2::new(0., 52.)
    } else {
        r.min + Vec2::new(42., 6.)
    };
    let align = if tiles {
        egui::Align2::CENTER_TOP
    } else {
        egui::Align2::LEFT_TOP
    };
    let chars = if tiles {
        16
    } else {
        ((r.width() - 49.) / 7.).max(4.) as usize
    };
    let painter = ui.painter().with_clip_rect(r.shrink(3.));
    painter.text(
        pos,
        align,
        design_ui::short_label(&e.name, chars),
        egui::FontId::proportional(12.),
        if e.unavailable {
            design_ui::MUTED
        } else {
            design_ui::TEXT
        },
    );
    painter.text(
        pos + Vec2::new(0., 19.),
        align,
        design_ui::short_label(
            if e.unavailable {
                "Indisponível"
            } else {
                status
            },
            chars,
        ),
        egui::FontId::proportional(10.),
        type_color(e.kind),
    );
    response.on_hover_text(format!(
        "{}\n{}{}",
        e.path,
        status,
        if e.symlink { " · Link simbólico" } else { "" }
    ))
}
fn status(e: &Entry, service: &Service, documents: &[crate::service::SceneDocument<'_>]) -> String {
    if e.kind != Kind::Scene {
        return e.kind.label().into();
    }
    let project = service.project.as_ref().unwrap();
    let mut status = "Cena".to_owned();
    if project.entry_scene == e.path {
        status.push_str(" · Inicial");
    }
    if !project.scenes.contains(&e.path) {
        status.push_str(" · Não registrada");
    }
    if let Some(doc) = documents.iter().find(|d| d.path == Some(e.path.as_str())) {
        status.push_str(if doc.active {
            " · Ativa"
        } else {
            " · Aberta"
        });
        if doc.modified {
            status.push_str(" · Modificada");
        }
    }
    status
}
fn can_open(e: &Entry, service: &Service) -> bool {
    !e.unavailable
        && (e.kind == Kind::Folder
            || (e.kind == Kind::Scene
                && service.project.as_ref().unwrap().scenes.contains(&e.path)))
}
fn activate(state: &mut State, service: &Service, e: Entry, commands: &mut Vec<Command>) {
    if e.unavailable {
        state.error = "Arquivo indisponível ou link fora do projeto.".into();
    } else if e.kind == Kind::Folder {
        state.navigate(service, e.path, true);
    } else if can_open(&e, service) {
        if service.engine.playing || service.network_active() {
            state.error =
                "Pause a simulação e desconecte o multiplayer para abrir uma cena.".into();
            return;
        }
        commands.push(Command::OpenProjectScene {
            path: e.path,
            discard_changes: false,
        });
    } else {
        state.inspect = Some(e);
    }
}
fn byte_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.)
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} bytes")
    }
}
fn details(ui: &mut egui::Ui, e: &Entry, service: &Service, compact: bool) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(23.), egui::Sense::hover());
        icon(ui, r, e.kind);
        ui.add(egui::Label::new(egui::RichText::new(&e.name).strong()).truncate())
            .on_hover_text(&e.path);
    });
    let mut caption = status(e, service, &service.scene_documents());
    if let Some(bytes) = e.bytes {
        caption.push_str(" · ");
        caption.push_str(&byte_size(bytes));
    }
    ui.add(egui::Label::new(egui::RichText::new(caption).small()).truncate())
        .on_hover_text(&e.path);
    if !compact {
        ui.add(
            egui::Label::new(egui::RichText::new(&e.path).small().color(design_ui::MUTED))
                .truncate(),
        )
        .on_hover_text(&e.path);
    }
}
pub(super) fn draw(
    ui: &mut egui::Ui,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) -> bool {
    state.update(service, ui.available_width());
    let documents = service.scene_documents();
    let mut new_scene = false;
    let enabled = !service.engine.playing && !service.network_active();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.;
        ui.menu_button("+ Criar", |ui| {
            if ui
                .add_enabled(enabled, egui::Button::new("Cena…"))
                .clicked()
            {
                new_scene = true;
                ui.close();
            }
            if ui.button("Pasta…").clicked() {
                state.new_folder = Some(String::new());
                state.error.clear();
                ui.close();
            }
        });
        if tool(ui, state.history_at > 0, false, Tool::Back, "Voltar").clicked()
            && state.history_at > 0
        {
            state.history_at -= 1;
            state.navigate(service, state.history[state.history_at].clone(), false);
        }
        if tool(
            ui,
            state.history_at + 1 < state.history.len(),
            false,
            Tool::Forward,
            "Avançar",
        )
        .clicked()
            && state.history_at + 1 < state.history.len()
        {
            state.history_at += 1;
            state.navigate(service, state.history[state.history_at].clone(), false);
        }
        if tool(
            ui,
            !state.query.folder.is_empty(),
            false,
            Tool::Up,
            "Pasta acima",
        )
        .clicked()
            && !state.query.folder.is_empty()
        {
            let parent = state
                .query
                .folder
                .rsplit_once('/')
                .map_or("", |(p, _)| p)
                .to_owned();
            state.navigate(service, parent, true);
        }
        if tool(ui, true, false, Tool::Refresh, "Atualizar arquivos").clicked() {
            state.refresh = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if tool(ui, true, !state.tiles, Tool::List, "Lista").clicked() {
                state.tiles = false;
            }
            if tool(ui, true, state.tiles, Tool::Tiles, "Ícones").clicked() {
                state.tiles = true;
            }
        });
    });
    egui::ScrollArea::horizontal()
        .id_salt("content_crumbs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                if ui
                    .small_button(&service.project.as_ref().unwrap().name)
                    .clicked()
                {
                    state.navigate(service, String::new(), true);
                }
                let folder = state.query.folder.clone();
                let mut path = String::new();
                for component in folder.split('/').filter(|s| !s.is_empty()) {
                    ui.label("/");
                    if !path.is_empty() {
                        path.push('/');
                    }
                    path.push_str(component);
                    if ui.small_button(component).clicked() {
                        state.navigate(service, path.clone(), true);
                    }
                }
            });
        });
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 113.).max(70.);
        if ui
            .add_sized(
                [width, 26.],
                egui::TextEdit::singleline(&mut state.search).hint_text("Buscar nesta pasta…"),
            )
            .changed()
        {
            state.search_at = Some(ui.input(|i| i.time));
        }
        let before = state.query.kind;
        egui::ComboBox::from_id_salt("content_type")
            .width(100.)
            .selected_text(before.map_or("Todos os tipos", Kind::label))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.query.kind, None, "Todos os tipos");
                for kind in Kind::FILES {
                    ui.selectable_value(&mut state.query.kind, Some(kind), kind.label());
                }
            });
        if before != state.query.kind {
            state.filter(service);
        }
    });
    if state
        .search_at
        .is_some_and(|t| ui.input(|i| i.time) - t >= 0.3)
    {
        state.filter(service);
    } else if state.search_at.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(300));
    }
    if let Some(name) = &mut state.new_folder {
        let mut cancel = false;
        let mut create = false;
        ui.horizontal(|ui| {
            ui.add_sized(
                [(ui.available_width() - 124.).max(50.), 26.],
                egui::TextEdit::singleline(name).hint_text("Nome da pasta"),
            );
            create = ui
                .add_enabled(
                    !state.creating && !name.trim().is_empty(),
                    egui::Button::new("Criar"),
                )
                .clicked();
            cancel = ui
                .add_enabled(!state.creating, egui::Button::new("Cancelar"))
                .clicked();
        });
        if create {
            commands.push(Command::CreateContentFolder {
                folder: state.query.folder.clone(),
                name: name.clone(),
            });
            state.creating = true;
        }
        if cancel {
            state.new_folder = None;
        }
    }
    if !state.error.is_empty() {
        ui.colored_label(Color32::from_rgb(250, 132, 132), &state.error);
    }
    // Selection must not move a row out from under the second click.
    let footer = 74.;
    let height = (ui.available_height() - footer).max(48.);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let tree_width = if rect.width() >= 340. {
        (rect.width() * 0.29).clamp(108., 210.)
    } else {
        0.
    };
    let mut tree_actions = Vec::new();
    if tree_width > 0. {
        let left = Rect::from_min_max(rect.min, Pos2::new(rect.left() + tree_width, rect.bottom()));
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("content_folders")
                .max_rect(left.shrink2(Vec2::new(2., 0.))),
        );
        child.set_clip_rect(left);
        egui::ScrollArea::both()
            .id_salt("content_tree_scroll")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.small("PASTAS");
                tree(
                    ui,
                    "",
                    &service.project.as_ref().unwrap().name,
                    0,
                    state,
                    &mut tree_actions,
                );
            });
        ui.painter().line_segment(
            [left.right_top(), left.right_bottom()],
            egui::Stroke::new(1.0_f32, LINE),
        );
    }
    let right = Rect::from_min_max(
        rect.min + Vec2::new(if tree_width > 0. { tree_width + 7. } else { 0. }, 0.),
        rect.max,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("content_files")
            .max_rect(right),
    );
    child.set_clip_rect(right);
    let mut activated = None;
    egui::ScrollArea::vertical()
        .id_salt("content_entries")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            if let Some(page) = &state.page {
                if page.entries.is_empty() {
                    ui.weak(
                        if state.query.search.is_empty() && state.query.kind.is_none() {
                            "Esta pasta está vazia."
                        } else {
                            "Nenhum resultado nesta pasta."
                        },
                    );
                }
                let columns = if state.tiles {
                    (ui.available_width() / 118.).floor().max(1.) as usize
                } else {
                    1
                };
                let list_width = ui.available_width();
                egui::Grid::new("content_grid")
                    .num_columns(columns)
                    .max_col_width(if state.tiles { 112. } else { list_width })
                    .spacing(Vec2::new(5., 5.))
                    .show(ui, |ui| {
                        for (index, e) in page.entries.iter().enumerate() {
                            let response = entry(
                                ui,
                                e,
                                state.selected.as_ref().is_some_and(|s| s.path == e.path),
                                state.tiles,
                                &status(e, service, &documents),
                                list_width,
                            );
                            if response.clicked() || response.secondary_clicked() {
                                state.selected = Some(e.clone());
                                response.request_focus();
                            }
                            let enter = response.has_focus()
                                && ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                                });
                            if response.double_clicked() || enter {
                                activated = Some(e.clone());
                            }
                            response.context_menu(|ui| {
                                if ui
                                    .add_enabled(
                                        !e.unavailable,
                                        egui::Button::new(if can_open(e, service) {
                                            "Abrir"
                                        } else {
                                            "Ver detalhes"
                                        }),
                                    )
                                    .clicked()
                                {
                                    activated = Some(e.clone());
                                    ui.close();
                                }
                                if ui.button("Copiar caminho relativo").clicked() {
                                    ui.ctx().copy_text(e.path.clone());
                                    ui.close();
                                }
                                if e.kind == Kind::Scene
                                    && can_open(e, service)
                                    && service.project.as_ref().unwrap().entry_scene != e.path
                                    && ui
                                        .add_enabled(
                                            enabled,
                                            egui::Button::new("Usar como cena inicial"),
                                        )
                                        .clicked()
                                {
                                    commands.push(Command::SetProjectEntry {
                                        path: e.path.clone(),
                                    });
                                    ui.close();
                                }
                            });
                            if (index + 1) % columns == 0 {
                                ui.end_row();
                            }
                        }
                    });
            }
        });
    for action in tree_actions {
        match action {
            TreeAction::Navigate(folder) => state.navigate(service, folder, true),
            TreeAction::Toggle(folder) => {
                if !state.expanded.remove(&folder) {
                    state.expanded.insert(folder.clone());
                    if !state.tree.contains_key(&folder) {
                        state.tree_page(service, &folder, false);
                    }
                }
            }
            TreeAction::More(folder) => state.tree_page(service, &folder, true),
        }
    }
    if let Some(e) = activated {
        activate(state, service, e, commands);
    }
    ui.separator();
    ui.horizontal(|ui| {
        if let Some(page) = &state.page {
            ui.small(format!(
                "{} itens{}",
                page.entries.len(),
                if page.next.is_some() {
                    " · há mais"
                } else {
                    ""
                }
            ));
        }
        if ui
            .add_enabled(
                !state.previous.is_empty(),
                egui::Button::new("Anterior").small(),
            )
            .clicked()
        {
            state.query.after = state.previous.pop().unwrap();
            state.selected = None;
            state.load(service);
        }
        let next = state.page.as_ref().and_then(|p| p.next.clone());
        if ui
            .add_enabled(next.is_some(), egui::Button::new("Próximos").small())
            .clicked()
        {
            state.previous.push(state.query.after.clone());
            state.query.after = next;
            state.selected = None;
            state.load(service);
        }
        ui.menu_button("…", |ui| {
            if ui
                .checkbox(&mut state.query.show_hidden, "Mostrar arquivos ocultos")
                .changed()
            {
                state.refresh = true;
                state.filter(service);
            }
            ui.small("Busca na pasta atual");
        });
    });
    if let Some(page) = &state.page
        && page.omitted_paths > 0
    {
        ui.small(format!(
            "{} caminhos não representáveis nesta listagem",
            page.omitted_paths
        ));
    }
    if let Some(e) = state.selected.clone() {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("…", |ui| {
                    if ui.button("Copiar caminho relativo").clicked() {
                        ui.ctx().copy_text(e.path.clone());
                        ui.close();
                    }
                    if ui.button("Ver detalhes").clicked() {
                        state.inspect = Some(e.clone());
                        ui.close();
                    }
                });
                let label = if can_open(&e, service) {
                    "Abrir"
                } else {
                    "Detalhes"
                };
                if ui
                    .add_enabled(
                        !e.unavailable && (enabled || e.kind != Kind::Scene),
                        design_ui::primary(label),
                    )
                    .clicked()
                {
                    activate(state, service, e.clone(), commands);
                }
                ui.add(egui::Label::new(egui::RichText::new(&e.name).small()).truncate())
                    .on_hover_text(format!("{}\n{}", e.path, status(&e, service, &documents)));
            });
        });
    } else {
        ui.small("Clique seleciona · Duplo clique / Enter abre");
    }
    if let Some(e) = state.inspect.clone() {
        let mut open = true;
        egui::Window::new("Detalhes do recurso").id(egui::Id::new("content_inspect")).open(&mut open).resizable(true).default_width(420.).show(ui.ctx(),|ui| {
            details(ui,&e,service,false);ui.separator();
            if e.unavailable { ui.label("Este arquivo está indisponível ou aponta para fora do projeto."); }
            else if e.kind==Kind::Scene && !service.project.as_ref().unwrap().scenes.contains(&e.path) {ui.label("Esta cena está no disco, mas não está registrada neste projeto. As cenas criadas pelo editor são registradas automaticamente.");}
            else if e.kind==Kind::Scene {ui.label("Cena do projeto. Abra em uma aba para editar seu conteúdo.");}
            else if e.kind==Kind::Folder {ui.label("Pasta do projeto. Abra para navegar pelos seus arquivos.");}
            else {ui.label("Arquivo do projeto. Este tipo ainda não tem editor próprio neste navegador.");}
            if ui.button("Copiar caminho relativo").clicked() {ui.ctx().copy_text(e.path.clone());}
        });
        if !open {
            state.inspect = None;
        }
    }
    new_scene
}
