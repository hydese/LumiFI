//! The skin editor: a window to make skins without writing JSON. Elements on the left, the skin
//! in the middle (move them with the mouse, the corner handle resizes, guides snap to edges and
//! centres), their settings on the right. Every change is saved at once into the skin's
//! `skin.json`, and the real mini player shows it live while the music plays.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, ExternalPaths, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Window, anchored, deferred, div,
    img, prelude::*, px,
};
use serde_json::{Map, Value, json};

use crate::playback::playback;
use crate::settings::settings;
use crate::skin::{self, Element, Kind, Skin, SkinError};
use crate::skin_doc::{self as doc, Field, FieldKind};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::widgets::{icon, segment, segments, switch};

/// Colors offered under a color field: the Lumi family, then greys.
const SWATCHES: &[&str] = &[
    "#ed4a49",
    "#f0613d",
    "#f58e02",
    "#f1c623",
    "#1cb657",
    "#00b6af",
    "#16a4e2",
    "#3d6bf0",
    "#9367e9",
    "#c759c5",
    "#e65598",
    "#ffffff",
    "#ececea",
    "#97979a",
    "#75757a",
    "#26262a",
    "#1f1f22",
    "#141416",
    "#000000",
    "#00000000",
];

/// Which value a field edits: of the skin (`None`) or of an element.
#[derive(Clone, Copy, PartialEq)]
struct FieldRef {
    element: Option<usize>,
    field: Field,
}

impl PartialEq for Field {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

enum Drag {
    None,
    Move {
        index: usize,
        grab: (f32, f32),
        start: (f32, f32),
    },
    Resize {
        index: usize,
        grab: (f32, f32),
        start: (f32, f32),
    },
}

enum Popup {
    Choice(FieldRef, Point<Pixels>),
    Add(Point<Pixels>),
    Open(Point<Pixels>),
}

pub struct SkinEditor {
    folder: PathBuf,
    doc: Value,
    /// The skin as last read without errors (what is drawn), and the newest problem.
    skin: Option<Rc<Skin>>,
    problem: Option<SharedString>,
    selected: Option<usize>,
    history: Vec<Value>,
    future: Vec<Value>,
    drag: Drag,
    /// The document when the drag began: one undo step, if the drag changed anything.
    before_drag: Option<Value>,
    guides: (Vec<f32>, Vec<f32>),
    /// Where the skin is drawn in the window, and how big a point is.
    frame: Rc<Cell<Option<Bounds<Pixels>>>>,
    room: Rc<Cell<Option<Bounds<Pixels>>>>,
    editing: Option<(FieldRef, Entity<TextInput>)>,
    color_open: Option<FieldRef>,
    popup: Option<Popup>,
    status: Option<SharedString>,
    /// The mini player shows this skin while editing.
    live: bool,
    /// The canvas shows the skin as with the mouse over it (elements that show on hover).
    hover_view: bool,
    /// The settings' skin before the editor took over the mini player, given back on close.
    previous: Option<(String, Option<PathBuf>)>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SkinEditor {
    pub fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe(&playback(cx), |_, _, cx| cx.notify()),
            cx.on_release(|this, cx| this.give_back_player(cx)),
            // LumiFi closed with the editor open: the next time starts with the user's skin.
            cx.on_app_quit(|this, cx| {
                this.give_back_player(cx);
                async {}
            }),
        ];
        let mut this = Self {
            folder: PathBuf::new(),
            doc: json!({}),
            skin: None,
            problem: None,
            selected: None,
            history: Vec::new(),
            future: Vec::new(),
            drag: Drag::None,
            before_drag: None,
            guides: (Vec::new(), Vec::new()),
            frame: Default::default(),
            room: Default::default(),
            editing: None,
            color_open: None,
            popup: None,
            status: None,
            live: true,
            hover_view: false,
            previous: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.open(folder, cx);
        window.focus(&this.focus);
        this
    }

    /// Opens the skin in `folder` (keeping the mini player on it if it shows the editor's skin).
    pub fn open(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.release_canvas(cx);
        self.popup = None;
        self.color_open = None;
        self.status = None;
        let file = folder.join("skin.json");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        self.doc = match serde_json::from_str::<Value>(&text) {
            Ok(read) if read.is_object() => read,
            _ => {
                // Written by hand with a mistake: the first change would write over it.
                if !text.trim().is_empty() {
                    let _ = std::fs::copy(&file, folder.join(doc::BACKUP));
                    self.status = Some(
                        crate::tr!(
                            "skin.json non si legge: riparto da una skin nuova, la tua è in {}.",
                            "skin.json can't be read: starting from a new skin, yours is in {}.", "Não dá para ler o skin.json: começo com uma skin nova, a sua está em {}.", "skin.json est illisible : je repars d'une nouvelle skin, la vôtre est dans {}.", "skin.json ist nicht lesbar: Ich beginne mit einer neuen Skin, deine liegt in {}.", "No se puede leer skin.json: empiezo con una skin nueva, la tuya está en {}.",
                            doc::BACKUP
                        )
                        .into(),
                    );
                }
                doc::new_skin(crate::i18n::t("Nuova skin"))
            }
        };
        self.folder = folder;
        self.selected = None;
        self.history.clear();
        self.future.clear();
        self.skin = None;
        self.reread();
        self.show_live(self.live, cx);
        cx.notify();
    }

    fn root(&mut self) -> &mut Map<String, Value> {
        if !self.doc.is_object() {
            self.doc = json!({});
        }
        self.doc.as_object_mut().expect("an object")
    }

    fn elements(&self) -> &[Value] {
        self.doc
            .get("elements")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn elements_mut(&mut self) -> &mut Vec<Value> {
        let root = self.root();
        if !root.get("elements").is_some_and(Value::is_array) {
            root.insert("elements".into(), json!([]));
        }
        root.get_mut("elements")
            .and_then(Value::as_array_mut)
            .expect("an array")
    }

    fn element_mut(&mut self, index: usize) -> Option<&mut Map<String, Value>> {
        self.elements_mut().get_mut(index)?.as_object_mut()
    }

    /// Reads the document as LumiFi would: what can be drawn, or why not.
    fn reread(&mut self) {
        match skin::parse(&self.doc.to_string(), &self.folder) {
            Ok(skin) => {
                self.skin = Some(Rc::new(skin));
                self.problem = None;
            }
            Err(SkinError(e)) => {
                self.problem = Some(e.into());
                // The elements that can't be read show as a red box in their place: what is on
                // the canvas always matches the list.
                let marked = doc::mark_broken(&self.doc, &self.folder);
                self.skin = skin::parse(&marked.to_string(), &self.folder)
                    .ok()
                    .map(Rc::new);
            }
        }
    }

    /// Remembers `before` for undo.
    fn remember(&mut self, before: Value) {
        self.history.push(before);
        if self.history.len() > 200 {
            self.history.remove(0);
        }
        self.future.clear();
    }

    /// A change: remembered for undo, saved, read again; the mini player follows.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Self)) {
        self.remember(self.doc.clone());
        edit(self);
        self.save(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.reread();
        match doc::write(&self.folder, &self.doc) {
            Ok(()) => self.status = None,
            Err(e) => {
                self.status = Some(
                    crate::tr!(
                        "Non riesco a salvare: {e}",
                        "Can't save: {e}",
                        "Não foi possível salvar: {e}",
                        "Impossible d'enregistrer : {e}",
                        "Speichern nicht möglich: {e}",
                        "No se puede guardar: {e}"
                    )
                    .into(),
                )
            }
        }
        if self.live {
            // The mini player reloads on its own in creator mode; this makes it immediate.
            skin::active(cx).update(cx, |a, cx| a.reload(cx));
        }
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.release_canvas(cx);
        if let Some(previous) = self.history.pop() {
            self.future.push(std::mem::replace(&mut self.doc, previous));
            self.fix_selection();
            self.save(cx);
        }
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.release_canvas(cx);
        if let Some(next) = self.future.pop() {
            self.history.push(std::mem::replace(&mut self.doc, next));
            self.fix_selection();
            self.save(cx);
        }
    }

    fn fix_selection(&mut self) {
        if self.selected.is_some_and(|i| i >= self.elements().len()) {
            self.selected = None;
        }
    }

    /// Puts the mini player on this skin (creator mode on the folder), or gives it back.
    fn show_live(&mut self, on: bool, cx: &mut Context<Self>) {
        self.live = on;
        let model = settings(cx);
        if on {
            if self.previous.is_none() {
                let v = &model.read(cx).value;
                self.previous = Some((v.skin.clone(), v.skin_folder.clone()));
            }
            let folder = self.folder.clone();
            model.update(cx, |s, cx| s.update(cx, |v| v.skin_folder = Some(folder)));
        } else {
            self.give_back_player(cx);
        }
    }

    fn give_back_player(&mut self, cx: &mut App) {
        if let Some((skin, folder)) = self.previous.take() {
            settings(cx).update(cx, |s, cx| {
                s.update(cx, |v| {
                    v.skin = skin;
                    v.skin_folder = folder;
                })
            });
        }
    }

    // Values -------------------------------------------------------------------------------------

    fn text_of(&self, f: FieldRef) -> String {
        let root = self.doc.as_object();
        match f.element {
            None => {
                let Some(root) = root else {
                    return String::new();
                };
                match f.field.key {
                    "background" => doc::background_color(root).unwrap_or_default(),
                    "background_image" => doc::background_image(root).unwrap_or_default(),
                    key => match f.field.kind {
                        FieldKind::Number { .. } => doc::skin_number(root, key)
                            .map(fmt_number)
                            .unwrap_or_default(),
                        _ => root
                            .get(key)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    },
                }
            }
            Some(i) => {
                let Some(e) = self.elements().get(i).and_then(Value::as_object) else {
                    return String::new();
                };
                match f.field.kind {
                    FieldKind::Number { .. } => doc::number(e, f.field.key)
                        .map(fmt_number)
                        .unwrap_or_default(),
                    FieldKind::Bool => e
                        .get(f.field.key)
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        .to_string(),
                    _ => e
                        .get(f.field.key)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                }
            }
        }
    }

    /// Writes a field's new value (already checked), or takes it away when empty.
    fn set_value(&mut self, f: FieldRef, value: Option<Value>, cx: &mut Context<Self>) {
        self.change(cx, move |this| match f.element {
            None => {
                let root = this.root();
                match f.field.key {
                    "background" => {
                        let image = doc::background_image(root);
                        let color = value.and_then(|v| v.as_str().map(str::to_owned));
                        doc::set_background(root, color, image);
                    }
                    "background_image" => {
                        let color = doc::background_color(root);
                        let image = value.and_then(|v| v.as_str().map(str::to_owned));
                        doc::set_background(root, color, image);
                    }
                    key => match (f.field.kind, value) {
                        (FieldKind::Number { .. }, Some(v)) => {
                            doc::set_skin_number(root, key, v.as_f64().unwrap_or(0.0))
                        }
                        (_, Some(v)) => {
                            root.insert(key.into(), v);
                        }
                        (_, None) => {
                            root.remove(key);
                        }
                    },
                }
            }
            Some(i) => {
                let Some(e) = this.element_mut(i) else { return };
                match (f.field.kind, value) {
                    (FieldKind::Number { .. }, Some(v)) => {
                        doc::set_number(e, f.field.key, v.as_f64().unwrap_or(0.0))
                    }
                    (_, Some(v)) => {
                        e.insert(f.field.key.into(), v);
                    }
                    (_, None) => {
                        e.remove(f.field.key);
                    }
                }
            }
        });
    }

    /// A control that is not typed into (a switch, a colour, a choice): what was being typed
    /// elsewhere is kept first.
    fn pick(&mut self, f: FieldRef, value: Option<Value>, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.set_value(f, value, cx);
    }

    /// The − and + next to a number.
    fn bump(&mut self, f: FieldRef, by: f64, cx: &mut Context<Self>) {
        let FieldKind::Number { min, max, .. } = f.field.kind else {
            return;
        };
        self.finish_editing(cx);
        let now = self.text_of(f).replace(',', ".").parse().unwrap_or(0.0);
        let n = (now + by).clamp(f64::from(min), f64::from(max));
        if n != now {
            self.set_value(f, Some(json!(n)), cx);
        }
    }

    /// Applies what was typed into a field.
    fn submit(&mut self, f: FieldRef, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_owned();
        match f.field.kind {
            FieldKind::Number { min, max, .. } => {
                if let Ok(n) = text.replace(',', ".").parse::<f64>() {
                    let n = n.clamp(f64::from(min), f64::from(max));
                    self.set_value(f, Some(json!(n)), cx);
                }
            }
            FieldKind::Color => {
                if text.is_empty() {
                    self.set_value(f, None, cx);
                } else {
                    let text = if text.starts_with('#') {
                        text
                    } else {
                        format!("#{text}")
                    };
                    if skin::parse_color(&text).is_some() {
                        self.set_value(f, Some(json!(text.to_lowercase())), cx);
                    } else {
                        self.status = Some(
                            crate::tr!(
                                "\"{text}\" non è un colore: si scrive come #f0613d.",
                                "\"{text}\" isn't a colour: write it like #f0613d.",
                                "\"{text}\" não é uma cor: escreve-se como #f0613d.",
                                "\"{text}\" n'est pas une couleur : écrivez-la comme #f0613d.",
                                "\"{text}\" ist keine Farbe: Schreib sie wie #f0613d.",
                                "\"{text}\" no es un color: se escribe como #f0613d."
                            )
                            .into(),
                        );
                        cx.notify();
                    }
                }
            }
            _ => {
                let required = matches!(f.field.key, "name" | "text");
                if text.is_empty() && required {
                    // The skin does not work without it: it stays as it was.
                    self.status =
                        Some(crate::i18n::t("Questo campo non può restare vuoto.").into());
                    cx.notify();
                } else if text.is_empty() {
                    self.set_value(f, None, cx);
                } else {
                    self.set_value(f, Some(json!(text)), cx);
                }
            }
        }
    }

    fn start_editing(&mut self, f: FieldRef, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let value = self.text_of(f);
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(value, cx);
            input.select_all_text(cx);
            input
        });
        let subscription = cx.subscribe(&input, move |this, input, event, cx| match event {
            InputEvent::Submit => {
                let text = input.read(cx).text().to_owned();
                this.editing = None;
                this.submit(f, text, cx);
            }
            InputEvent::Cancel => {
                this.editing = None;
                cx.notify();
            }
            InputEvent::Changed => {}
        });
        self._subscriptions.push(subscription);
        let focus = input.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.editing = Some((f, input));
        cx.notify();
    }

    /// Clicking elsewhere keeps what was typed.
    fn finish_editing(&mut self, cx: &mut Context<Self>) {
        if let Some((f, input)) = self.editing.take() {
            let text = input.read(cx).text().to_owned();
            if text.trim() != self.text_of(f) {
                self.submit(f, text, cx);
            }
        }
    }

    /// Asks for a picture, copies it into the skin's folder and hands over its name there and
    /// where it came from.
    fn choose_file(
        &mut self,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, PathBuf, &mut Context<Self>) + 'static,
    ) {
        self.finish_editing(cx);
        let folder = self.folder.clone();
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::t("Usa questa immagine").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.folder != folder {
                    return;
                }
                match doc::import_file(&folder, &path) {
                    Ok(name) => then(this, name, path, cx),
                    Err(e) => {
                        this.status = Some(
                            crate::tr!(
                                "Non riesco a copiare l'immagine: {e}",
                                "Can't copy the picture: {e}",
                                "Não foi possível copiar a imagem: {e}",
                                "Impossible de copier l'image : {e}",
                                "Das Bild lässt sich nicht kopieren: {e}",
                                "No se puede copiar la imagen: {e}"
                            )
                            .into(),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    // Elements -----------------------------------------------------------------------------------

    fn add(&mut self, kind: &str, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        if kind == "image" {
            // The picture first: without one the skin would not work.
            self.choose_file(cx, |this, name, path, cx| {
                let (w, h) = this.skin_size();
                let (iw, ih) = doc::picture_size(&path, (w, h));
                let at = ((f64::from(w) - iw) / 2.0, (f64::from(h) - ih) / 2.0);
                this.add_picture(name, at, (iw, ih), cx);
            });
            return;
        }
        let (w, h) = self.skin_size();
        let mut element = doc::new_element(kind, 0.0, 0.0);
        if let Some(o) = element.as_object_mut() {
            let ew = doc::number(o, "w").unwrap_or(40.0);
            let eh = doc::number(o, "h").unwrap_or(16.0);
            doc::set_number(o, "x", (f64::from(w) - ew).max(0.0) / 2.0);
            doc::set_number(o, "y", (f64::from(h) - eh).max(0.0) / 2.0);
        }
        self.change(cx, |this| this.elements_mut().push(element));
        self.selected = Some(self.elements().len() - 1);
    }

    fn add_picture(
        &mut self,
        name: String,
        at: (f64, f64),
        size: (f64, f64),
        cx: &mut Context<Self>,
    ) {
        let element = json!({
            "type": "image",
            "at": [at.0.round(), at.1.round()],
            "size": [size.0, size.1],
            "src": name,
        });
        self.change(cx, |this| this.elements_mut().push(element));
        self.selected = Some(self.elements().len() - 1);
    }

    fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        self.change(cx, |this| {
            if index < this.elements().len() {
                this.elements_mut().remove(index);
            }
        });
        self.selected = None;
    }

    fn duplicate(&mut self, index: usize, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let Some(mut copy) = self.elements().get(index).cloned() else {
            return;
        };
        if let Some(o) = copy.as_object_mut() {
            let x = doc::number(o, "x").unwrap_or(0.0);
            let y = doc::number(o, "y").unwrap_or(0.0);
            doc::set_number(o, "x", x + 8.0);
            doc::set_number(o, "y", y + 8.0);
        }
        self.change(cx, |this| this.elements_mut().insert(index + 1, copy));
        self.selected = Some(index + 1);
    }

    /// Moves an element one step towards the front (`up`) or the back.
    fn reorder(&mut self, index: usize, up: bool, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let len = self.elements().len();
        let to = if up { index + 1 } else { index.wrapping_sub(1) };
        if to >= len {
            return;
        }
        self.change(cx, |this| this.elements_mut().swap(index, to));
        self.selected = Some(to);
    }

    fn nudge(&mut self, dx: f64, dy: f64, cx: &mut Context<Self>) {
        let Some(i) = self.selected else { return };
        self.change(cx, |this| {
            if let Some(e) = this.element_mut(i) {
                let x = doc::number(e, "x").unwrap_or(0.0);
                let y = doc::number(e, "y").unwrap_or(0.0);
                doc::set_number(e, "x", x + dx);
                doc::set_number(e, "y", y + dy);
            }
        });
    }

    fn skin_size(&self) -> (f32, f32) {
        let root = self.doc.as_object();
        let w = root.and_then(|r| doc::skin_number(r, "w")).unwrap_or(340.0) as f32;
        let h = root.and_then(|r| doc::skin_number(r, "h")).unwrap_or(124.0) as f32;
        (w, h)
    }

    // The canvas ---------------------------------------------------------------------------------

    fn zoom(&self) -> f32 {
        let (w, h) = self.skin_size();
        match self.room.get() {
            Some(room) => ((f32::from(room.size.width) - 80.0) / w)
                .min((f32::from(room.size.height) - 80.0) / h)
                .clamp(0.25, 4.0),
            None => 2.0,
        }
    }

    /// A point of the window in skin points.
    fn to_skin(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let frame = self.frame.get()?;
        let z = self.zoom();
        Some((
            f32::from(position.x - frame.origin.x) / z,
            f32::from(position.y - frame.origin.y) / z,
        ))
    }

    /// Whether an element shows on the canvas now: as with the music playing, with or without
    /// the mouse over the player. The chosen element always shows.
    fn shown(&self, index: usize, e: &Element) -> bool {
        use crate::skin::Show;
        self.selected == Some(index)
            || match e.show {
                Show::Always | Show::Playing => true,
                Show::Paused => false,
                Show::Hover => self.hover_view,
                Show::Rest => !self.hover_view,
            }
    }

    fn boxes(&self) -> Vec<(f32, f32, f32, f32)> {
        self.skin
            .as_ref()
            .map(|s| s.elements.iter().map(doc::element_box).collect())
            .unwrap_or_default()
    }

    fn press_canvas(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_editing(cx);
        self.popup = None;
        self.color_open = None;
        window.focus(&self.focus);
        let Some((px_, py_)) = self.to_skin(event.position) else {
            return;
        };
        let boxes = self.boxes();
        let z = self.zoom();
        // The selected element's corner handle first.
        if let Some(i) = self.selected
            && let Some(&(x, y, w, h)) = boxes.get(i)
            && (px_ - (x + w)).abs() * z <= 8.0
            && (py_ - (y + h)).abs() * z <= 8.0
        {
            self.before_drag = Some(self.doc.clone());
            self.drag = Drag::Resize {
                index: i,
                grab: (px_, py_),
                start: (w, h),
            };
            return;
        }
        let visible: Vec<bool> = self
            .skin
            .as_ref()
            .map(|s| {
                s.elements
                    .iter()
                    .enumerate()
                    .map(|(i, e)| self.shown(i, e))
                    .collect()
            })
            .unwrap_or_default();
        let hit = boxes
            .iter()
            .enumerate()
            .rev()
            .filter(|(i, _)| visible.get(*i).copied().unwrap_or(true))
            .find(|(_, (x, y, w, h))| px_ >= *x && px_ <= x + w && py_ >= *y && py_ <= y + h)
            .map(|(i, _)| i);
        self.selected = hit;
        if let Some(i) = hit {
            let (x, y, _, _) = boxes[i];
            self.before_drag = Some(self.doc.clone());
            self.drag = Drag::Move {
                index: i,
                grab: (px_, py_),
                start: (x, y),
            };
        }
        cx.notify();
    }

    fn move_canvas(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // Let go outside the window, where the release does not arrive.
            self.release_canvas(cx);
            return;
        }
        let Some((px_, py_)) = self.to_skin(event.position) else {
            return;
        };
        let boxes = self.boxes();
        let size = self.skin_size();
        let free = event.modifiers.alt;
        match self.drag {
            Drag::None => {}
            Drag::Move { index, grab, start } => {
                let Some(&(_, _, w, h)) = boxes.get(index) else {
                    return;
                };
                let x = start.0 + px_ - grab.0;
                let y = start.1 + py_ - grab.1;
                let others: Vec<_> = boxes
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != index)
                    .map(|(_, b)| *b)
                    .collect();
                // Alt held: no snapping.
                let ((x, y), gx, gy) = if free {
                    ((x.round(), y.round()), Vec::new(), Vec::new())
                } else {
                    doc::snap(
                        (x, y, w, h),
                        &others,
                        size,
                        4.0 / self.zoom().max(0.5) * 2.0,
                    )
                };
                self.guides = (gx, gy);
                if let Some(e) = self.element_mut(index) {
                    doc::set_number(e, "x", f64::from(x));
                    doc::set_number(e, "y", f64::from(y));
                }
                self.reread();
                cx.notify();
            }
            Drag::Resize { index, grab, start } => {
                let w = (start.0 + px_ - grab.0).round().max(2.0);
                let h = (start.1 + py_ - grab.1).round().max(2.0);
                if let Some(e) = self.element_mut(index) {
                    let boxed = e
                        .get("type")
                        .and_then(Value::as_str)
                        .is_some_and(doc::uses_box);
                    doc::set_number(e, "w", f64::from(w));
                    if boxed || e.contains_key("height") {
                        doc::set_number(e, "h", f64::from(h));
                    }
                }
                self.reread();
                cx.notify();
            }
        }
    }

    fn release_canvas(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.drag, Drag::None) {
            self.drag = Drag::None;
            self.guides = (Vec::new(), Vec::new());
            cx.notify();
        }
        // A click without a move changes nothing: no undo step, and what was undone can still
        // be redone.
        if let Some(before) = self.before_drag.take()
            && before != self.doc
        {
            self.remember(before);
            self.save(cx);
        }
    }

    fn drop_files(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        let at = self
            .to_skin(window.mouse_position())
            .unwrap_or((10.0, 10.0));
        for path in paths.paths() {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(
                ext.as_str(),
                "png" | "svg" | "jpg" | "jpeg" | "webp" | "gif" | "ttf" | "otf"
            ) {
                self.status = Some(
                    crate::i18n::t(
                        "Qui vanno immagini (PNG, SVG, JPG, WebP, GIF) e font (TTF, OTF).",
                    )
                    .into(),
                );
                continue;
            }
            let name = match doc::import_file(&self.folder, path) {
                Ok(name) => name,
                Err(e) => {
                    self.status = Some(
                        crate::tr!(
                            "Non riesco a copiare il file: {e}",
                            "Can't copy the file: {e}",
                            "Não foi possível copiar o arquivo: {e}",
                            "Impossible de copier le fichier : {e}",
                            "Die Datei lässt sich nicht kopieren: {e}",
                            "No se puede copiar el archivo: {e}"
                        )
                        .into(),
                    );
                    continue;
                }
            };
            match ext.as_str() {
                "png" | "svg" | "jpg" | "jpeg" | "webp" | "gif" => {
                    let size = doc::picture_size(path, self.skin_size());
                    self.add_picture(name, (f64::from(at.0), f64::from(at.1)), size, cx);
                }
                "ttf" | "otf" => {
                    self.change(cx, |this| {
                        let root = this.root();
                        let fonts = root.entry("fonts").or_insert_with(|| json!([]));
                        if let Some(list) = fonts.as_array_mut()
                            && !list.iter().any(|f| f.as_str() == Some(name.as_str()))
                        {
                            list.push(json!(name));
                        }
                    });
                    self.status = Some(
                        crate::tr!(
                            "Font aggiunto: {name}. Scrivi il nome della sua famiglia in \"Font\".",
                            "Font added: {name}. Write its family name in \"Font\".", "Fonte adicionada: {name}. Escreva o nome da família em \"Fonte\".", "Police ajoutée : {name}. Écrivez le nom de sa famille dans \"Police\".", "Schrift hinzugefügt: {name}. Schreib den Namen ihrer Familie in \"Schrift\".", "Fuente añadida: {name}. Escribe el nombre de su familia en \"Fuente\"."
                        )
                        .into(),
                    );
                }
                _ => {}
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || !matches!(self.drag, Drag::None) {
            return;
        }
        let k = &event.keystroke;
        let command = k.modifiers.control || k.modifiers.platform;
        let step = if k.modifiers.shift { 10.0 } else { 1.0 };
        match k.key.as_str() {
            "left" => self.nudge(-step, 0.0, cx),
            "right" => self.nudge(step, 0.0, cx),
            "up" => self.nudge(0.0, -step, cx),
            "down" => self.nudge(0.0, step, cx),
            "delete" | "backspace" => {
                if let Some(i) = self.selected {
                    self.remove(i, cx);
                }
            }
            "escape" => {
                // One thing at a time: the menu, the colours, then the selection.
                if self.popup.take().is_none() && self.color_open.take().is_none() {
                    self.selected = None;
                }
                cx.notify();
            }
            "z" if command && k.modifiers.shift => self.redo(cx),
            "z" if command => self.undo(cx),
            "y" if command => self.redo(cx),
            "d" if command => {
                if let Some(i) = self.selected {
                    self.duplicate(i, cx);
                }
            }
            _ => return,
        }
        let _ = window;
        cx.stop_propagation();
    }

    // Files --------------------------------------------------------------------------------------

    fn sample(&self, cx: &App) -> doc::Sample {
        let p = playback(cx).read(cx);
        let now = p.now();
        doc::Sample {
            title: now
                .map(|n| n.title.to_string())
                .unwrap_or_else(|| crate::i18n::t("Titolo del brano").into()),
            artist: now
                .and_then(|n| n.artist.clone())
                .map(|a| a.to_string())
                .unwrap_or_else(|| crate::i18n::t("Artista").into()),
            album: now
                .and_then(|n| n.album.clone())
                .map(|a| a.to_string())
                .unwrap_or_else(|| crate::i18n::t("Album").into()),
            cover: now.and_then(|n| n.cover.clone()).map(|c| c.bytes.clone()),
        }
    }

    /// Draws preview.png from the skin as it is now.
    fn write_preview(&self, cx: &App) -> Result<(), String> {
        let skin = self
            .skin
            .as_ref()
            .ok_or(crate::i18n::t("la skin ha un errore"))?;
        let svg = doc::preview_svg(skin, &self.sample(cx), 2.0, &|name| {
            crate::assets::icon_svg(name).map(|b| String::from_utf8_lossy(b).into_owned())
        });
        doc::render_png(&svg, &skin.font_files, &self.folder.join("preview.png"))
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        if self.problem.is_some() {
            self.status = Some(crate::i18n::t("Prima sistema l'errore della skin.").into());
            cx.notify();
            return;
        }
        if let Err(e) = self.write_preview(cx) {
            log::warn!("skin preview: {e}");
        }
        let name = self
            .skin
            .as_ref()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "skin".into());
        let start = dirs::document_dir().unwrap_or_else(|| self.folder.clone());
        // Characters Windows does not take in a file's name.
        let name = name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
        let answer = cx.prompt_for_new_path(&start, Some(&format!("{name}.lumiskin")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = answer.await else {
                return;
            };
            if path.extension().is_none_or(|e| e != "lumiskin") {
                // Added, not swapped: "Skin 1.2" is not a name with the extension "2".
                path.as_mut_os_string().push(".lumiskin");
            }
            let _ = this.update(cx, |this, cx| {
                this.status = Some(match doc::export(&this.folder, &path) {
                    Ok(()) => crate::tr!(
                        "Esportata: {}",
                        "Exported: {}",
                        "Exportada: {}",
                        "Exportée : {}",
                        "Exportiert: {}",
                        "Exportada: {}",
                        path.display()
                    )
                    .into(),
                    Err(e) => crate::tr!(
                        "Non riesco a esportare: {e}",
                        "Can't export: {e}",
                        "Não foi possível exportar: {e}",
                        "Impossible d'exporter : {e}",
                        "Exportieren nicht möglich: {e}",
                        "No se puede exportar: {e}"
                    )
                    .into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Installs the skin as it is now and puts it on the mini player.
    fn use_skin(&mut self, cx: &mut Context<Self>) {
        self.finish_editing(cx);
        if self.problem.is_some() {
            self.status = Some(crate::i18n::t("Prima sistema l'errore della skin.").into());
            cx.notify();
            return;
        }
        if let Err(e) = self.write_preview(cx) {
            log::warn!("skin preview: {e}");
        }
        let file = std::env::temp_dir().join(format!("lumifi-{}.lumiskin", std::process::id()));
        let installed = self
            .folder
            .strip_prefix(skin::skins_dir())
            .ok()
            .and_then(|f| f.to_str())
            .filter(|f| !f.is_empty())
            .map(str::to_owned);
        let result = match installed {
            // Opened from the installed ones: it is already in its place.
            Some(folder) => Ok(folder),
            None => doc::export(&self.folder, &file)
                .map_err(|e| e.to_string())
                .and_then(|()| skin::install_again(&file).map_err(|e| e.0)),
        };
        let _ = std::fs::remove_file(&file);
        match result {
            Ok(folder) => {
                // The editor no longer drives the mini player: it keeps the installed skin.
                self.previous = None;
                self.live = false;
                settings(cx).update(cx, |s, cx| {
                    s.update(cx, |v| {
                        v.skin = folder;
                        v.skin_folder = None;
                    })
                });
                skin::active(cx).update(cx, |a, cx| a.reload(cx));
                self.status = Some(crate::i18n::t("Installata e messa sul mini player.").into());
            }
            Err(e) => {
                self.status = Some(
                    crate::tr!(
                        "Non riesco a installarla: {e}",
                        "Can't install it: {e}",
                        "Não foi possível instalar: {e}",
                        "Impossible de l'installer : {e}",
                        "Installieren nicht möglich: {e}",
                        "No se puede instalar: {e}"
                    )
                    .into(),
                )
            }
        }
        cx.notify();
    }

    fn new_skin(&mut self, cx: &mut Context<Self>) {
        match doc::create_skin(crate::i18n::t("Nuova skin")) {
            Ok(folder) => self.open(folder, cx),
            Err(e) => {
                self.status = Some(
                    crate::tr!(
                        "Non riesco a creare la skin: {e}",
                        "Can't create the skin: {e}",
                        "Não foi possível criar a skin: {e}",
                        "Impossible de créer la skin : {e}",
                        "Die Skin lässt sich nicht erstellen: {e}",
                        "No se puede crear la skin: {e}"
                    )
                    .into(),
                );
                cx.notify();
            }
        }
    }

    fn open_other(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(crate::i18n::t("Apri questa skin").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if folder.join("skin.json").is_file() {
                    this.open(folder, cx);
                } else {
                    this.status = Some(
                        crate::i18n::t("In questa cartella non c'è una skin (manca skin.json).")
                            .into(),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn fmt_number(n: f64) -> String {
    let r = (n * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r}").replace('.', ",")
    }
}

// Drawing ------------------------------------------------------------------------------------------

impl SkinEditor {
    fn button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        theme: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_none()
            .h(px(30.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.hairline)
            .text_size(px(12.))
            .cursor_pointer()
            .hover(|d| d.bg(theme.hover))
            .child(label.into())
    }

    fn toolbar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let name: SharedString = self
            .doc
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(crate::i18n::t("Skin"))
            .to_owned()
            .into();
        let status = self
            .status
            .clone()
            .map(|s| (s, theme.muted))
            .or_else(|| self.problem.clone().map(|p| (p, theme.accent_text)))
            .unwrap_or_else(|| (crate::i18n::t("Salvato").into(), theme.faint));
        div()
            .h(px(52.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(theme.hairline)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(140.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.faint)
                            .truncate()
                            .max_w(px(260.))
                            .child(self.folder.display().to_string()),
                    ),
            )
            .child(
                self.button("ed-new", crate::i18n::t("Nuova"), theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.new_skin(cx))),
            )
            .child(
                self.button("ed-open", crate::i18n::t("Apri…"), theme)
                    .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                        this.popup = Some(Popup::Open(window.mouse_position()));
                        let _ = e;
                        cx.notify();
                    })),
            )
            .child(
                self.button("ed-undo", crate::i18n::t("Annulla"), theme)
                    .when(self.history.is_empty(), |d| d.opacity(0.4))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx))),
            )
            .child(
                self.button("ed-redo", crate::i18n::t("Ripeti"), theme)
                    .when(self.future.is_empty(), |d| d.opacity(0.4))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.redo(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .text_size(px(12.))
                    .text_color(status.1)
                    .truncate()
                    .child(status.0),
            )
            .child(
                div()
                    .id("ed-live")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .child(crate::i18n::t("Anteprima sul mini player"))
                    .child(switch(self.live, theme))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let on = !this.live;
                        this.show_live(on, cx);
                        cx.notify();
                    })),
            )
            .child(
                self.button("ed-export", crate::i18n::t("Esporta .lumiskin…"), theme)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(cx))),
            )
            .child(
                self.button("ed-use", crate::i18n::t("Usa questa skin"), theme)
                    .bg(theme.accent)
                    .border_color(theme.accent)
                    .text_color(theme.on_accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.use_skin(cx))),
            )
    }

    fn layers(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.elements().len();
        // Top of the list = drawn last = in front.
        let rows = (0..count).rev().map(|i| {
            let label: SharedString = doc::element_label(&self.elements()[i]).into();
            let selected = self.selected == Some(i);
            let small = |id: (&'static str, usize), name: &'static str| {
                div()
                    .id(id)
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.hover))
                    .child(icon(name, 11., theme.muted))
            };
            div()
                .id(("ed-layer", i))
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(theme.accent_soft).text_color(theme.accent_text)
                })
                .when(!selected, |d| d.hover(|d| d.bg(theme.hover)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.5))
                        .child(label),
                )
                .when(selected, |d| {
                    d.child(small(("ed-up", i), "triangle-up").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.reorder(i, true, cx)
                        },
                    )))
                    .child(small(("ed-down", i), "triangle-down").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.reorder(i, false, cx)
                        },
                    )))
                    .child(small(("ed-dup", i), "plus").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.duplicate(i, cx)
                        },
                    )))
                    .child(small(("ed-del", i), "trash").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            // Not to the row too: it would select the element just taken away.
                            cx.stop_propagation();
                            this.remove(i, cx)
                        },
                    )))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.finish_editing(cx);
                    this.selected = Some(i);
                    cx.notify();
                }))
        });
        div()
            .w(px(250.))
            .flex_none()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.hairline)
            .bg(theme.sidebar)
            .child(
                div()
                    .id("ed-skin-row")
                    .m(px(8.))
                    .h(px(34.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(self.selected.is_none(), |d| d.bg(theme.hover))
                    .child(icon("settings", 13., theme.muted))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::i18n::t("La skin")),
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.finish_editing(cx);
                        this.selected = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .px(px(18.))
                    .pb(px(4.))
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child(crate::i18n::t("ELEMENTI (IN ALTO = DAVANTI)")),
            )
            .child(
                div()
                    .id("ed-layers")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows),
            )
            .child(
                div().p(px(8.)).child(
                    self.button("ed-add", crate::i18n::t("+ Aggiungi elemento"), theme)
                        .w_full()
                        .justify_center()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.popup = Some(Popup::Add(window.mouse_position()));
                            cx.notify();
                        })),
                ),
            )
    }

    fn canvas(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let (w, h) = self.skin_size();
        let z = self.zoom();
        let skin = self.skin.clone();
        let sample = self.sample(cx);
        let cover = playback(cx).read(cx).now().and_then(|n| n.cover.clone());
        let mut layers: Vec<AnyElement> = Vec::new();
        if let Some(skin) = &skin {
            for (i, e) in skin.elements.iter().enumerate() {
                if !self.shown(i, e) {
                    continue;
                }
                let (x, y, bw, bh) = doc::element_box(e);
                layers.push(
                    div()
                        .absolute()
                        .left(px(x * z))
                        .top(px(y * z))
                        .w(px(bw * z))
                        .h(px(bh * z))
                        .opacity(e.opacity)
                        .child(draw_element(e, z, &sample, cover.clone(), theme))
                        .into_any_element(),
                );
                if self.selected == Some(i) {
                    layers.push(
                        div()
                            .absolute()
                            .left(px(x * z - 1.))
                            .top(px(y * z - 1.))
                            .w(px(bw * z + 2.))
                            .h(px(bh * z + 2.))
                            .border_2()
                            .border_color(theme.accent)
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-6.))
                                    .bottom(px(-6.))
                                    .size(px(10.))
                                    .bg(theme.accent)
                                    .border_1()
                                    .border_color(gpui::rgb(0xffffff)),
                            )
                            .into_any_element(),
                    );
                }
            }
        }
        for gx in &self.guides.0 {
            layers.push(
                div()
                    .absolute()
                    .left(px(gx * z))
                    .top(px(-2000.))
                    .w(px(1.))
                    .h(px(4000.))
                    .bg(gpui::rgb(0xff3fa4))
                    .into_any_element(),
            );
        }
        for gy in &self.guides.1 {
            layers.push(
                div()
                    .absolute()
                    .top(px(gy * z))
                    .left(px(-2000.))
                    .h(px(1.))
                    .w(px(4000.))
                    .bg(gpui::rgb(0xff3fa4))
                    .into_any_element(),
            );
        }
        let background = skin
            .as_ref()
            .and_then(|s| s.background)
            .unwrap_or(theme.surface);
        let background_image = skin.as_ref().and_then(|s| s.background_image.clone());
        let radius = skin.as_ref().map(|s| s.corner_radius).unwrap_or(0.0);
        let frame = self.frame.clone();
        let room = self.room.clone();
        let this = cx.weak_entity();
        let outline = skin
            .as_ref()
            .and_then(|s| doc::outline(&s.shape, (s.width, s.height)));
        let line = theme.accent;
        div()
            .id("ed-room")
            .flex_1()
            .min_w_0()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.ground)
            .overflow_hidden()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.drop_files(paths, window, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_canvas))
            .on_mouse_move(cx.listener(Self::move_canvas))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.release_canvas(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.release_canvas(cx)))
            .child(
                gpui::canvas(
                    move |b, _, cx| {
                        // The zoom comes from it: draw again when it changes.
                        if room.replace(Some(b)) != Some(b) {
                            let this = this.clone();
                            cx.defer(move |cx| {
                                let _ = this.update(cx, |_, cx| cx.notify());
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .relative()
                    .w(px(w * z))
                    .h(px(h * z))
                    .rounded(px(radius * z))
                    .bg(background)
                    .shadow_lg()
                    .child(gpui::canvas(move |b, _, _| frame.set(Some(b)), |_, _, _, _| {}).absolute().size_full())
                    .children(background_image.map(|p| {
                        img(p).absolute().size_full().rounded(px(radius * z)).object_fit(ObjectFit::Fill)
                    }))
                    .children(layers)
                    // A skin with its own shape: where the window is cut.
                    .children(outline.map(|points| {
                        gpui::canvas(
                            |_, _, _| {},
                            move |b, _, window, _| {
                                let mut path = gpui::PathBuilder::stroke(px(1.5));
                                for (i, (x, y)) in points.iter().enumerate() {
                                    let at = b.origin + gpui::point(px(x * z), px(y * z));
                                    if i == 0 {
                                        path.move_to(at);
                                    } else {
                                        path.line_to(at);
                                    }
                                }
                                path.close();
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, line);
                                }
                            },
                        )
                        .absolute()
                        .size_full()
                    })),
            )
            // How the skin looks without and with the mouse over the player.
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        segments(theme)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(segment("ed-rest", crate::i18n::t("A riposo"), !self.hover_view, theme).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.hover_view = false;
                                    cx.notify();
                                }),
                            ))
                            .child(
                                segment("ed-hover", crate::i18n::t("Col mouse sopra"), self.hover_view, theme).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.hover_view = true;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(10.))
                    .left(px(14.))
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child(crate::tr!(
                        "{}% · frecce per spostare di 1 (Maiusc: 10) · Alt mentre trascini: senza calamita · trascina qui immagini e font",
                        "{}% · arrows move by 1 (Shift: 10) · Alt while dragging: no snapping · drop pictures and fonts here", "{}% · setas movem 1 (Shift: 10) · Alt ao arrastar: sem ímã · arraste aqui imagens e fontes", "{}% · flèches pour déplacer de 1 (Maj : 10) · Alt en glissant : sans magnétisme · déposez ici images et polices", "{}% · Pfeile verschieben um 1 (Umschalt: 10) · Alt beim Ziehen: ohne Einrasten · Bilder und Schriften hierher ziehen", "{}% · flechas para mover 1 (Mayús: 10) · Alt al arrastrar: sin imán · arrastra aquí imágenes y fuentes",
                        (z * 100.0).round()
                    )),
            )
    }

    fn inspector(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.selected.and_then(|i| self.elements().get(i));
        let (title, fields): (SharedString, Vec<Field>) = match chosen {
            None => (crate::i18n::t("La skin").into(), doc::SKIN_FIELDS.to_vec()),
            Some(element) => {
                let kind = element.get("type").and_then(Value::as_str).unwrap_or("");
                (
                    crate::i18n::t(doc::type_label(kind)).into(),
                    doc::fields(kind),
                )
            }
        };
        let rows = fields.into_iter().map(|field| {
            let f = FieldRef {
                element: self.selected.filter(|_| chosen.is_some()),
                field,
            };
            self.field_row(f, theme, cx)
        });
        div()
            .w(px(320.))
            .flex_none()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.hairline)
            .bg(theme.sidebar)
            .child(
                div()
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .id("ed-fields")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(rows),
            )
    }

    fn field_row(&self, f: FieldRef, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let key = f.field.key;
        let id = |part: &str| SharedString::from(format!("ed-{part}-{key}"));
        let value = self.text_of(f);
        let editing = self
            .editing
            .as_ref()
            .filter(|(e, _)| *e == f)
            .map(|(_, input)| input.clone());
        let field_box = |content: AnyElement| {
            div()
                .h(px(28.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.hairline)
                .bg(theme.field)
                .text_size(px(12.5))
                .child(content)
        };
        let text_box = |cx: &mut Context<Self>, shown: SharedString, grow: bool| -> AnyElement {
            match &editing {
                Some(input) => field_box(input.clone().into_any_element())
                    .border_color(theme.accent)
                    .when(grow, |d| d.flex_1())
                    .into_any_element(),
                None => field_box(div().truncate().child(shown).into_any_element())
                    .id(id("text"))
                    .cursor_text()
                    .when(grow, |d| d.flex_1())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.start_editing(f, window, cx)
                    }))
                    .into_any_element(),
            }
        };
        let control: AnyElement = match f.field.kind {
            FieldKind::Number { step, .. } => {
                let bump = move |dir: f64| {
                    move |this: &mut Self,
                          _: &ClickEvent,
                          _: &mut Window,
                          cx: &mut Context<Self>| {
                        this.bump(f, dir * f64::from(step), cx)
                    }
                };
                let stepper = |part: &str, label: &'static str| {
                    div()
                        .id(id(part))
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(theme.muted)
                        .hover(|d| d.bg(theme.hover).text_color(theme.text))
                        .child(label)
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(stepper("minus", "−").on_click(cx.listener(bump(-1.0))))
                    .child(
                        div()
                            .w(px(70.))
                            .child(text_box(cx, value.clone().into(), true)),
                    )
                    .child(stepper("plus", "+").on_click(cx.listener(bump(1.0))))
                    .into_any_element()
            }
            FieldKind::Text => div()
                .w(px(170.))
                .flex()
                .child(text_box(cx, value.clone().into(), true))
                .into_any_element(),
            FieldKind::Bool => {
                let on = value == "true";
                div()
                    .id(id("bool"))
                    .cursor_pointer()
                    .child(switch(on, theme))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pick(f, Some(json!(!on)), cx)
                    }))
                    .into_any_element()
            }
            FieldKind::Color => {
                let swatch = skin::parse_color(&value);
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id(id("swatch"))
                            .size(px(24.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.hairline_strong)
                            .cursor_pointer()
                            .when_some(swatch, |d, c| d.bg(c))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.color_open = if this.color_open == Some(f) {
                                    None
                                } else {
                                    Some(f)
                                };
                                cx.notify();
                            })),
                    )
                    .child(div().w(px(100.)).flex().child(text_box(
                        cx,
                        if value.is_empty() {
                            "—".into()
                        } else {
                            value.clone().into()
                        },
                        true,
                    )))
                    .into_any_element()
            }
            FieldKind::Choice(options) => {
                let current = if value.is_empty() {
                    options.first().map(|o| o.0).unwrap_or("")
                } else {
                    value.as_str()
                };
                if options.len() <= 3 {
                    segments(theme)
                        .children(options.iter().map(|(v, label)| {
                            let v = *v;
                            segment(
                                id(&format!("seg-{v}")),
                                crate::i18n::t(label),
                                v == current,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| this.pick(f, Some(json!(v)), cx),
                            ))
                        }))
                        .into_any_element()
                } else {
                    let label = options
                        .iter()
                        .find(|(v, _)| *v == current)
                        .map(|(_, l)| crate::i18n::t(l))
                        .unwrap_or(current)
                        .to_owned();
                    field_box(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(div().truncate().child(label))
                            .child(icon("triangle-down", 7., theme.muted))
                            .into_any_element(),
                    )
                    .id(id("choice"))
                    .w(px(170.))
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.popup = Some(Popup::Choice(f, window.mouse_position()));
                        cx.notify();
                    }))
                    .into_any_element()
                }
            }
            FieldKind::Image => div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .w(px(86.))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(if value.is_empty() {
                            theme.faint
                        } else {
                            theme.text
                        })
                        .child(if value.is_empty() {
                            crate::i18n::t("Nessuna").to_owned()
                        } else {
                            value.clone()
                        }),
                )
                .child(
                    self.button(id("pick"), crate::i18n::t("Scegli…"), theme)
                        .px(px(8.))
                        .h(px(26.))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.choose_file(cx, move |this, name, _, cx| {
                                this.set_value(f, Some(json!(name)), cx)
                            })
                        })),
                )
                .when(!value.is_empty() && key != "src", |d| {
                    d.child(
                        div()
                            .id(id("clear"))
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|d| d.bg(theme.hover))
                            .child(icon("close", 9., theme.muted))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.pick(f, None, cx)
                            })),
                    )
                })
                .into_any_element(),
        };
        let palette = (self.color_open == Some(f)).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .px(px(4.))
                .pb(px(8.))
                .children(SWATCHES.iter().map(|c| {
                    let color = skin::parse_color(c).unwrap_or(gpui::rgb(0));
                    div()
                        .id(SharedString::from(format!("ed-sw-{key}-{c}")))
                        .size(px(20.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .bg(color)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick(f, Some(json!(*c)), cx)
                        }))
                }))
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .min_h(px(38.))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(crate::i18n::t(f.field.label)),
                    )
                    .child(control),
            )
            .children(palette)
            .into_any_element()
    }

    fn popup_view(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let popup = self.popup.as_ref()?;
        let item = |id: SharedString, label: SharedString, on: bool| {
            div()
                .id(id)
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.5))
                .when(on, |d| {
                    d.text_color(theme.accent_text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .hover(|d| d.bg(theme.hover))
                .child(label)
        };
        let (position, items): (Point<Pixels>, Vec<AnyElement>) = match popup {
            Popup::Choice(f, at) => {
                let f = *f;
                let FieldKind::Choice(options) = f.field.kind else {
                    return None;
                };
                let mut current = self.text_of(f);
                if current.is_empty()
                    && let Some((first, _)) = options.first()
                {
                    current = (*first).to_owned();
                }
                (
                    *at,
                    options
                        .iter()
                        .map(|(v, label)| {
                            let v = *v;
                            item(
                                format!("ed-pick-{v}").into(),
                                crate::i18n::t(label).into(),
                                current == v,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.popup = None;
                                if v.is_empty() {
                                    this.pick(f, None, cx)
                                } else {
                                    this.pick(f, Some(json!(v)), cx)
                                }
                            }))
                            .into_any_element()
                        })
                        .collect(),
                )
            }
            Popup::Add(at) => (
                *at,
                doc::TYPES
                    .iter()
                    .map(|(kind, label)| {
                        let kind = *kind;
                        item(
                            format!("ed-add-{kind}").into(),
                            crate::i18n::t(label).into(),
                            false,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.popup = None;
                            this.add(kind, cx)
                        }))
                        .into_any_element()
                    })
                    .collect(),
            ),
            Popup::Open(at) => {
                let mut items: Vec<AnyElement> = skin::installed()
                    .into_iter()
                    .filter_map(|(folder, read)| read.ok().map(|s| (folder, s.name)))
                    .map(|(folder, name)| {
                        let path = skin::skins_dir().join(&folder);
                        item(
                            format!("ed-open-{folder}").into(),
                            name.into(),
                            path == self.folder,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.popup = None;
                            this.open(path.clone(), cx)
                        }))
                        .into_any_element()
                    })
                    .collect();
                items.push(
                    item(
                        "ed-open-folder".into(),
                        crate::i18n::t("Un'altra cartella…").into(),
                        false,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.popup = None;
                        this.open_other(cx)
                    }))
                    .into_any_element(),
                );
                (*at, items)
            }
        };
        Some(
            div()
                .id("ed-popup-layer")
                .absolute()
                .inset_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        this.popup = None;
                        cx.notify();
                    }),
                )
                .child(deferred(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            div()
                                .id("ed-popup")
                                .occlude()
                                .min_w(px(200.))
                                .max_h(px(420.))
                                .overflow_y_scroll()
                                .p(px(4.))
                                .rounded(px(10.))
                                .bg(theme.raised)
                                .border_1()
                                .border_color(theme.hairline_strong)
                                .shadow_lg()
                                .children(items),
                        ),
                ))
                .into_any_element(),
        )
    }
}

/// An element drawn in the editor (positions are the caller's; `z` is the zoom).
fn draw_element(
    e: &Element,
    z: f32,
    sample: &doc::Sample,
    cover: Option<std::sync::Arc<gpui::Image>>,
    theme: &Theme,
) -> AnyElement {
    use crate::skin::{Align, TextSource, TimeMode};
    match &e.kind {
        Kind::Cover { radius } => div()
            .size_full()
            .rounded(px(radius * z))
            .overflow_hidden()
            .bg(theme.accent)
            .flex()
            .items_center()
            .justify_center()
            .child(match cover {
                Some(image) => img(image)
                    .size_full()
                    .rounded(px(radius * z))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => icon("waves", 24. * z, theme.on_accent).into_any_element(),
            })
            .into_any_element(),
        Kind::Text { source, style } => {
            let text = match source {
                TextSource::Title => sample.title.clone(),
                TextSource::Artist => sample.artist.clone(),
                TextSource::Album => sample.album.clone(),
                TextSource::TitleArtist => format!("{} · {}", sample.title, sample.artist),
                TextSource::Fixed(t) => t.clone(),
                TextSource::Time(TimeMode::Elapsed) => "1:42".into(),
                TextSource::Time(TimeMode::Remaining) => "−2:27".into(),
                TextSource::Time(TimeMode::Total) => "4:09".into(),
                TextSource::Time(TimeMode::Both) => "1:42 / 4:09".into(),
            };
            let text = if style.uppercase {
                text.to_uppercase()
            } else {
                text
            };
            div()
                .size_full()
                .flex()
                .overflow_hidden()
                .when(style.align == Align::Center, |d| d.justify_center())
                .when(style.align == Align::Right, |d| d.justify_end())
                .child(
                    div()
                        .whitespace_nowrap()
                        .truncate()
                        .text_size(px(style.size * z))
                        .line_height(px(style.size * 1.35 * z))
                        .text_color(style.color)
                        .font_weight(FontWeight(f32::from(style.weight)))
                        .when_some(style.font.clone(), |d, f| d.font_family(f))
                        .child(text),
                )
                .into_any_element()
        }
        Kind::Progress(bar) | Kind::Volume(bar) => {
            let fraction = if matches!(e.kind, Kind::Progress(_)) {
                0.4
            } else {
                0.7
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .child(
                    div()
                        .w_full()
                        .h(px(bar.thickness * z))
                        .relative()
                        .rounded(px(bar.radius * z))
                        .when(bar.track_image.is_none(), |d| d.bg(bar.track))
                        .children(
                            bar.track_image
                                .clone()
                                .map(|p| img(p).absolute().size_full().object_fit(ObjectFit::Fill)),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .h_full()
                                .w(gpui::relative(fraction))
                                .map(|d| match &bar.fill_image {
                                    Some(path) => d.overflow_hidden().child(
                                        img(path.clone())
                                            .h_full()
                                            .w(px(doc::element_box(e).2 * z))
                                            .object_fit(ObjectFit::Fill),
                                    ),
                                    None => d.rounded(px(bar.radius * z)).bg(bar.fill),
                                }),
                        )
                        .children(bar.knob.as_ref().map(|k| {
                            let s = k.size * z;
                            div()
                                .absolute()
                                .top(px(bar.thickness * z / 2. - s / 2.))
                                .left(gpui::relative(fraction))
                                .ml(px(-s / 2.))
                                .size(px(s))
                                .when(k.image.is_none(), |d| d.rounded_full().bg(k.color))
                                .children(
                                    k.image
                                        .clone()
                                        .map(|p| img(p).size_full().object_fit(ObjectFit::Contain)),
                                )
                        })),
                )
                .into_any_element()
        }
        Kind::Button(b) => div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(b.radius * z))
            .when_some(b.background, |d, c| d.bg(c))
            .children(
                b.image
                    .clone()
                    .map(|p| img(p).absolute().size_full().object_fit(ObjectFit::Contain)),
            )
            .children(
                b.icon
                    .as_deref()
                    .map(|name| icon(name, b.icon_size * z, b.color)),
            )
            .into_any_element(),
        Kind::Image { src, radius } => img(src.clone())
            .size_full()
            .rounded(px(radius * z))
            .object_fit(ObjectFit::Fill)
            .into_any_element(),
        Kind::Rect {
            color,
            border,
            border_color,
            radius,
        } => div()
            .size_full()
            .bg(*color)
            .rounded(px(radius * z))
            .when(*border > 0.0, |d| {
                d.border(px(border * z)).border_color(*border_color)
            })
            .into_any_element(),
        Kind::Spectrum {
            bars,
            color,
            gap,
            radius,
        } => {
            let n = *bars;
            div()
                .size_full()
                .flex()
                .items_end()
                .gap(px(gap * z))
                .children((0..n).map(|b| {
                    let level = 0.25
                        + 0.7
                            * ((b as f32 * 1.7).sin().abs() * 0.8 + 0.2)
                            * (1.0 - b as f32 / n as f32 * 0.6);
                    div()
                        .flex_1()
                        .h(gpui::relative(level))
                        .rounded(px(radius * z))
                        .bg(*color)
                }))
                .into_any_element()
        }
    }
}

impl Render for SkinEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        // Done typing: the keys (arrows, Canc, Ctrl+Z) are the editor's again.
        if self.editing.is_none() && !self.focus.is_focused(window) {
            window.focus(&self.focus);
        }
        let stop = |_: &MouseDownEvent, _: &mut Window, cx: &mut App| cx.stop_propagation();
        let window_button = |id: &'static str, icon_name: &'static str, close: bool| {
            let group = SharedString::from(format!("{id}-group"));
            div()
                .id(id)
                .group(group.clone())
                .w(px(46.))
                .h(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .when(close, |d| d.hover(|d| d.bg(gpui::rgb(0xe81123))))
                .when(!close, |d| d.hover(|d| d.bg(theme.hover)))
                .child(
                    gpui::svg()
                        .path(SharedString::from(format!("icons/{icon_name}.svg")))
                        .size(px(14.))
                        .text_color(theme.muted)
                        .when(close, |s| {
                            s.group_hover(group, |s| s.text_color(gpui::rgb(0xffffff)))
                        }),
                )
                .on_mouse_down(MouseButton::Left, stop)
        };
        let bar = div()
            .h(px(40.))
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .bg(theme.bar)
            .border_b_1()
            .border_color(theme.hairline)
            .child(
                div()
                    .id("ed-title-drag")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, |_: &MouseDownEvent, window, _| {
                        crate::platform::start_drag(window)
                    }),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted)
                    .child(crate::i18n::t("Editor skin")),
            )
            .child(div().flex_1())
            .when(!cfg!(target_os = "macos"), |d| {
                d.child(
                    window_button("ed-win-min", "win-min", false)
                        .on_click(|_, window, _| window.minimize_window()),
                )
                .child(
                    window_button("ed-win-max", "win-max", false)
                        .on_click(|_, window, _| window.zoom_window()),
                )
                .child(
                    window_button("ed-win-close", "win-close", true).on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.finish_editing(cx);
                            window.remove_window()
                        },
                    )),
                )
            });
        div()
            .id("skin-editor")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.ground)
            .text_color(theme.text)
            .text_size(px(13.))
            .font_family(crate::theme::ui_font(cx))
            .on_key_down(cx.listener(Self::key))
            .child(bar)
            .child(self.toolbar(&theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.layers(&theme, cx))
                    .child(self.canvas(&theme, cx))
                    .child(self.inspector(&theme, cx)),
            )
            .children(self.popup_view(&theme, cx))
    }
}
