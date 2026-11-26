//! The dialog component: the only place that frames a modal (ADR-013).
//!
//! A dialog has a header with an icon, the title, and a close button, a body that scrolls,
//! and a footer that stays visible. The dialog code gives only the content and a dirty
//! flag. Esc, the close button, and a click outside the dialog close a clean dialog. A dirty
//! dialog does not close on them: the footer asks to save or to discard the changes.
//! Cancel is an explicit choice and discards the changes without a question.

use egui::{
    Align, Context, Frame, Id, Key, Layout, Margin, Modal, Pos2, Rect, RichText, Sense, Stroke, Ui,
    Vec2,
};

use crate::theme;

/// The icon of a dialog header. The icons are neutral: no state color (ADR-009).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// A gear.
    Settings,
    /// A plus.
    Add,
    /// A pencil.
    Edit,
    /// An arrow into a tray.
    Import,
    /// A folder.
    Folder,
    /// A page.
    File,
    /// A triangle with an exclamation mark.
    Warning,
}

/// The part of the dialog that the content function draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The body. It scrolls when it is higher than the window.
    Body,
    /// The footer, from left to right. It is always visible.
    Footer,
}

/// What happened in the dialog in this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Nothing. The dialog stays open.
    None,
    /// The user selected the primary action, in the footer or in the question about unsaved
    /// changes.
    Primary,
    /// The user closed or cancelled a clean dialog, or clicked Cancel.
    Close,
    /// The user discarded the unsaved changes.
    Discard,
}

impl Event {
    /// Reports whether the dialog closes: the user cancelled or discarded.
    pub fn closes(self) -> bool {
        matches!(self, Event::Close | Event::Discard)
    }
}

/// The buttons of the footer. They record the event of the frame.
#[derive(Debug)]
pub struct Footer {
    event: Event,
}

impl Footer {
    /// Draws the primary button with the accent fill. Returns true when the user clicks it.
    pub fn primary(&mut self, ui: &mut Ui, text: &str, enabled: bool) -> bool {
        let clicked = ui.add_enabled(enabled, primary_button(ui, text)).clicked();
        if clicked {
            self.event = Event::Primary;
        }
        clicked
    }

    /// Draws the Cancel button. A click closes the dialog and discards the changes.
    pub fn cancel(&mut self, ui: &mut Ui) {
        if ui.add(button("Cancel")).clicked() {
            self.event = Event::Close;
        }
    }

    /// Draws the Close button of a dialog without input.
    pub fn close(&mut self, ui: &mut Ui) {
        if ui.add(button("Close")).clicked() {
            self.event = Event::Close;
        }
    }
}

/// Returns a normal button with the input height.
pub fn button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(Vec2::new(0.0, theme::HEIGHT_INPUT))
}

/// Returns the primary button: accent fill and strong text.
fn primary_button<'a>(ui: &Ui, text: &'a str) -> egui::Button<'a> {
    let palette = theme::palette(ui.visuals().dark_mode);
    egui::Button::new(RichText::new(text).strong().color(palette.on_accent))
        .fill(palette.accent)
        .min_size(Vec2::new(0.0, theme::HEIGHT_INPUT))
}

/// A modal dialog. Build it in each frame, and call [`Dialog::show`].
#[derive(Debug)]
pub struct Dialog<'a> {
    id: Id,
    title: &'a str,
    icon: Icon,
    width: f32,
    closable: bool,
    dirty: bool,
    can_save: bool,
}

impl<'a> Dialog<'a> {
    /// Returns a dialog with `title` and `icon`, 480 points wide, closable, and clean.
    pub fn new(id: &str, title: &'a str, icon: Icon) -> Self {
        Self {
            id: Id::unique(("dialog", id)),
            title,
            icon,
            width: 480.0,
            closable: true,
            dirty: false,
            can_save: false,
        }
    }

    /// Sets the width of the dialog in points.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Sets whether the user can close the dialog. A dialog that the user cannot close has
    /// no close button, and Esc and a click outside do nothing.
    pub fn closable(mut self, closable: bool) -> Self {
        self.closable = closable;
        self
    }

    /// Sets whether the dialog has unsaved changes, and whether they can be saved now.
    pub fn dirty(mut self, dirty: bool, can_save: bool) -> Self {
        self.dirty = dirty;
        self.can_save = can_save;
        self
    }

    /// Shows the dialog. `content` draws the body, then the footer.
    pub fn show(self, ctx: &Context, mut content: impl FnMut(&mut Ui, Part, &mut Footer)) -> Event {
        let palette = theme::palette(ctx.global_style().visuals.dark_mode);
        let ask_id = self.id.with("ask");
        let mut asking = ctx.data(|d| d.get_temp::<bool>(ask_id)).unwrap_or(false) && self.dirty;
        let mut footer = Footer { event: Event::None };
        let mut close_clicked = false;
        let mut keep_editing = false;
        // The body gets the height that the window has left for it.
        let window = ctx.content_rect().height();
        let max_body = (window * 0.9 - theme::HEIGHT_DIALOG_HEADER - 64.0)
            .clamp(80.0, theme::HEIGHT_DIALOG_BODY);
        let frame = Frame::new()
            .fill(palette.raised)
            .stroke(Stroke::new(theme::STROKE, palette.border))
            .corner_radius(theme::RADIUS_DIALOG)
            .shadow(theme::dialog_shadow());
        let modal = Modal::new(self.id)
            .frame(frame)
            .backdrop_color(theme::backdrop())
            .show(ctx, |ui| {
                ui.set_width(self.width);
                ui.spacing_mut().item_spacing.y = 0.0;
                close_clicked = header(ui, self.icon, self.title, self.closable);
                separator(ui, palette.border);
                Frame::new()
                    .inner_margin(theme::MARGIN_DIALOG)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(self.id.with("body"))
                            .max_height(max_body)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.spacing_mut().interact_size.y = theme::HEIGHT_INPUT;
                                content(ui, Part::Body, &mut footer);
                            });
                    });
                separator(ui, palette.border);
                Frame::new()
                    .inner_margin(Margin::symmetric(theme::MARGIN_DIALOG, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(theme::HEIGHT_INPUT);
                            if asking {
                                keep_editing = ask(ui, &mut footer, self.can_save);
                            } else {
                                content(ui, Part::Footer, &mut footer);
                            }
                        });
                    });
            });
        let escape = modal.is_top_modal
            && !modal.any_popup_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let mut event = footer.event;
        if self.closable {
            if asking && escape {
                keep_editing = true;
            } else if close_clicked || escape || (modal.backdrop_response.clicked() && !self.dirty)
            {
                if self.dirty {
                    asking = true;
                } else {
                    event = Event::Close;
                }
            }
        } else if event == Event::Close {
            event = Event::None;
        }
        if keep_editing || event != Event::None {
            asking = false;
        }
        ctx.data_mut(|d| d.insert_temp(ask_id, asking));
        event
    }
}

/// Draws the question about unsaved changes in the footer. Returns true when the user wants
/// to keep editing.
fn ask(ui: &mut Ui, footer: &mut Footer, can_save: bool) -> bool {
    let mut keep = false;
    ui.label(RichText::new("Unsaved changes.").strong());
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if !can_save {
            ui.label(RichText::new("Correct the errors to save.").weak());
        }
        footer.primary(ui, "Save", can_save);
        if ui.add(button("Keep editing")).clicked() {
            keep = true;
        }
        if ui.add(button("Discard")).clicked() {
            footer.event = Event::Discard;
        }
    });
    keep
}

/// Draws a line over the full width of the dialog.
fn separator(ui: &mut Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(theme::STROKE, color),
    );
}

/// Draws the header: icon, title, and the close button. Returns true when the user clicks
/// the close button.
fn header(ui: &mut Ui, icon: Icon, title: &str, closable: bool) -> bool {
    let palette = theme::palette(ui.visuals().dark_mode);
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), theme::HEIGHT_DIALOG_HEADER),
        Sense::hover(),
    );
    let margin = f32::from(theme::MARGIN_DIALOG);
    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + margin + 8.0, rect.center().y),
        Vec2::splat(16.0),
    );
    paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        Stroke::new(1.4, palette.text_muted),
    );
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        Pos2::new(icon_rect.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::new(font.size + 1.0, font.family),
        palette.text,
    );
    if !closable {
        return false;
    }
    // The geometry of a window button of the desktop: 28 x 24 points, no frame, a flat
    // fill on hover, and a thin cross in the title color.
    let close_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 4.0 - 28.0, rect.center().y - 12.0),
        Vec2::new(28.0, 24.0),
    );
    let response = ui
        .interact(close_rect, ui.scope_id().with("close"), Sense::click())
        .on_hover_text("Close (Esc)");
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(close_rect, 0.0, palette.border);
    }
    let cross = Rect::from_center_size(close_rect.center(), Vec2::splat(9.0));
    let stroke = Stroke::new(1.2, palette.text);
    ui.painter()
        .line_segment([cross.left_top(), cross.right_bottom()], stroke);
    ui.painter()
        .line_segment([cross.right_top(), cross.left_bottom()], stroke);
    response.clicked()
}

/// Paints `icon` into `rect` with `stroke`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, stroke: Stroke) {
    let c = rect.center();
    let r = rect.width() / 2.0;
    let at = |x: f32, y: f32| Pos2::new(c.x + x * r, c.y + y * r);
    match icon {
        Icon::Settings => {
            // A gear: a ring with eight teeth and a hole.
            painter.circle_stroke(c, r * 0.6, stroke);
            painter.circle_stroke(c, r * 0.22, stroke);
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = angle.sin_cos();
                painter.line_segment([at(co * 0.6, s * 0.6), at(co * 0.95, s * 0.95)], stroke);
            }
        }
        Icon::Add => {
            painter.line_segment([at(-0.8, 0.0), at(0.8, 0.0)], stroke);
            painter.line_segment([at(0.0, -0.8), at(0.0, 0.8)], stroke);
        }
        Icon::Edit => {
            // A pencil from the bottom left to the top right, and its tip.
            painter.line_segment([at(-0.45, 0.75), at(0.75, -0.45)], stroke);
            painter.line_segment([at(-0.75, 0.45), at(0.45, -0.75)], stroke);
            painter.line_segment([at(0.45, -0.75), at(0.75, -0.45)], stroke);
            painter.line_segment([at(-0.75, 0.45), at(-0.85, 0.85)], stroke);
            painter.line_segment([at(-0.45, 0.75), at(-0.85, 0.85)], stroke);
        }
        Icon::Import => {
            // An arrow down into a tray.
            painter.line_segment([at(0.0, -0.9), at(0.0, 0.3)], stroke);
            painter.line_segment([at(-0.4, -0.1), at(0.0, 0.3)], stroke);
            painter.line_segment([at(0.4, -0.1), at(0.0, 0.3)], stroke);
            painter.line_segment([at(-0.85, 0.2), at(-0.85, 0.8)], stroke);
            painter.line_segment([at(-0.85, 0.8), at(0.85, 0.8)], stroke);
            painter.line_segment([at(0.85, 0.8), at(0.85, 0.2)], stroke);
        }
        Icon::Folder => {
            // A box with a tab.
            let body = rect.with_min_y(rect.top() + rect.height() * 0.25);
            painter.rect_stroke(body, 1.0, stroke, egui::StrokeKind::Inside);
            let tab = Rect::from_min_max(
                rect.left_top(),
                Pos2::new(rect.left() + rect.width() * 0.45, body.top()),
            );
            painter.rect_stroke(tab, 1.0, stroke, egui::StrokeKind::Inside);
        }
        Icon::File => {
            let page = rect.shrink2(Vec2::new(rect.width() * 0.15, 0.0));
            painter.rect_stroke(page, 1.0, stroke, egui::StrokeKind::Inside);
        }
        Icon::Warning => {
            let points = vec![at(0.0, -0.9), at(0.95, 0.8), at(-0.95, 0.8)];
            painter.add(egui::Shape::closed_line(points, stroke));
            painter.line_segment([at(0.0, -0.35), at(0.0, 0.25)], stroke);
            painter.circle_filled(at(0.0, 0.52), stroke.width * 0.8, stroke.color);
        }
    }
}

/// Draws a section heading with a line under it. The first section has no space above.
pub fn section(ui: &mut Ui, title: &str, first: bool) {
    if !first {
        ui.add_space(10.0);
    }
    ui.label(RichText::new(title).strong().weak());
    let color = theme::palette(ui.visuals().dark_mode).border;
    separator(ui, color);
    ui.add_space(4.0);
}

/// Draws a form: a grid with a label column of the shared width, so all forms line up.
pub fn form<R>(ui: &mut Ui, id: &str, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Grid::new(id)
        .num_columns(2)
        .min_col_width(theme::WIDTH_LABEL)
        .spacing([12.0, 6.0])
        .show(ui, add_contents)
        .inner
}

/// Draws a form label with a description on hover. With `key`, the description also names
/// the key in settings.toml (debug mode).
pub fn label(ui: &mut Ui, text: &str, help: &str, key: Option<&str>) {
    let response = ui.label(text);
    if help.is_empty() && key.is_none() {
        return;
    }
    let mut hover = help.to_owned();
    if let Some(key) = key {
        if !hover.is_empty() {
            hover.push_str("\n\n");
        }
        hover.push_str("settings.toml: ");
        hover.push_str(key);
    }
    response.on_hover_text(hover);
}

/// Draws a number field of the shared width with `unit` as a suffix. A field with an error
/// gets a frame in the error color. Returns true when the text changed.
pub fn number(ui: &mut Ui, text: &mut String, unit: &str, error: bool) -> bool {
    ui.horizontal(|ui| {
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .align(egui::Align2::RIGHT_CENTER)
                .font(egui::TextStyle::Monospace)
                .min_size(Vec2::new(theme::WIDTH_NUMBER, theme::HEIGHT_INPUT))
                .desired_width(theme::WIDTH_NUMBER),
        );
        if error {
            ui.painter().rect_stroke(
                response.rect,
                theme::RADIUS,
                Stroke::new(theme::STROKE_STRONG, ui.visuals().error_fg_color),
                egui::StrokeKind::Inside,
            );
        }
        if !unit.is_empty() {
            ui.label(RichText::new(unit).weak());
        }
        response.changed()
    })
    .inner
}

/// Draws joined buttons for a choice of one of `options`. Returns true on a change.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    let palette = theme::palette(ui.visuals().dark_mode);
    Frame::new()
        .stroke(Stroke::new(theme::STROKE, palette.border))
        .corner_radius(theme::RADIUS)
        .inner_margin(1)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (option, text) in options {
                    let selected = *value == *option;
                    let mut button = egui::Button::new(*text)
                        .selected(selected)
                        .frame_when_inactive(selected)
                        .min_size(Vec2::new(0.0, theme::HEIGHT_INPUT - 4.0));
                    if selected {
                        button = button.fill(palette.selected);
                    }
                    if ui.add(button).clicked() && !selected {
                        *value = *option;
                        changed = true;
                    }
                }
            });
        });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shows `dialog` once with `events` as input, and returns the event and the text.
    fn run(
        ctx: &Context,
        events: Vec<egui::Event>,
        dialog: impl Fn() -> Dialog<'static>,
    ) -> (Event, String) {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut event = Event::None;
        let mut output = ctx.run_ui(input, |ui| {
            event = dialog().show(ui.ctx(), |ui, part, footer| match part {
                Part::Body => {
                    ui.label("body text");
                }
                Part::Footer => {
                    footer.cancel(ui);
                }
            });
        });
        output.textures_delta.clear();
        (event, format!("{:?}", output.shapes))
    }

    fn escape() -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    #[test]
    fn a_dialog_has_a_header_body_and_footer() {
        let ctx = Context::default();
        let dialog = || Dialog::new("t", "Title", Icon::Add);
        // The first frame of an area only measures it.
        run(&ctx, vec![], dialog);
        let (event, text) = run(&ctx, vec![], dialog);
        assert_eq!(event, Event::None);
        assert!(text.contains("Title"));
        assert!(text.contains("body text"));
        assert!(text.contains("Cancel"));
    }

    #[test]
    fn escape_closes_a_clean_dialog() {
        let ctx = Context::default();
        let dialog = || Dialog::new("t", "Title", Icon::Add);
        run(&ctx, vec![], dialog);
        let (event, _) = run(&ctx, escape(), dialog);
        assert_eq!(event, Event::Close);
    }

    #[test]
    fn escape_asks_in_a_dirty_dialog() {
        let ctx = Context::default();
        let dialog = || Dialog::new("t", "Title", Icon::Add).dirty(true, true);
        run(&ctx, vec![], dialog);
        let (event, _) = run(&ctx, escape(), dialog);
        assert_eq!(event, Event::None);
        let (event, text) = run(&ctx, vec![], dialog);
        assert_eq!(event, Event::None);
        assert!(text.contains("Unsaved changes."));
        assert!(text.contains("Discard"));
        // Esc again goes back to editing.
        run(&ctx, escape(), dialog);
        let (_, text) = run(&ctx, vec![], dialog);
        assert!(!text.contains("Unsaved changes."));
    }

    #[test]
    fn a_dialog_that_cannot_close_ignores_escape() {
        let ctx = Context::default();
        let dialog = || Dialog::new("t", "Title", Icon::Warning).closable(false);
        run(&ctx, vec![], dialog);
        let (event, _) = run(&ctx, escape(), dialog);
        assert_eq!(event, Event::None);
    }
}
