//! The equalizer, as in the design: on/off, presets, the response curve, ten bands, bass boost
//! and output gain. The same panel is shown in Impostazioni › Equalizzatore and in its own small
//! window, opened from the EQ button of the player bar.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    anchored, deferred, div, prelude::*, px,
};
use lumifi_engine::dsp::{BASS_BOOST_MAX_DB, EqSettings, GAIN_RANGE_DB};

use crate::playback::playback;
use crate::settings::{EQ_BANDS, EQ_PRESETS, EqPreset, Settings, SettingsModel, settings};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::Theme;
use crate::widgets::{SlideEvent, icon, segment, segments, slider, switch, vertical_slider};

/// "+4,5 dB", "−2 dB", "0 dB".
pub fn format_db(db: f32) -> String {
    let rounded = (db * 10.0).round() / 10.0;
    let sign = if rounded > 0.0 {
        "+"
    } else if rounded < 0.0 {
        "−"
    } else {
        ""
    };
    let number = format!("{}", rounded.abs()).replace('.', ",");
    format!("{sign}{number} dB")
}

fn band_label(frequency: f32) -> String {
    if frequency >= 1000.0 {
        format!("{}k", frequency / 1000.0)
    } else {
        format!("{frequency}")
    }
}

/// Where a frequency sits across the graph, 0 to 1 (20 Hz to 20 kHz, logarithmic).
fn graph_x(frequency: f32) -> f32 {
    (frequency.log10() - 20f32.log10()) / 3.0
}

/// Where a gain sits down the graph, 0 to 1 (+12 dB at the top, −12 dB at the bottom).
fn graph_y(db: f32) -> f32 {
    (12.0 - db.clamp(-12.0, 12.0)) / 24.0
}

/// Rounds to half a decibel, the step of every control here.
fn half_db(db: f32) -> f32 {
    (db * 2.0).round() / 2.0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    None,
    Band(usize),
    Bass,
    Gain,
    /// A node of the advanced view, dragged on the graph.
    Node(usize),
}

pub struct EqPanel {
    settings: Entity<SettingsModel>,
    /// Shown in its own window (otherwise inside the settings, with a button to open it).
    in_window: bool,
    drag: Drag,
    /// The preset list is open.
    menu_open: bool,
    /// Naming a new preset.
    naming: Option<Entity<TextInput>>,
    /// Where the graph was drawn last, for dragging its nodes.
    graph_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// A problem with the last AutoEq import.
    import_error: Option<SharedString>,
    /// The live spectrum behind the curve (only in the equalizer window), in dB per band.
    spectrum: Vec<f32>,
    _spectrum_task: Option<gpui::Task<()>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EqPanel {
    pub fn new(in_window: bool, cx: &mut Context<Self>) -> Self {
        let settings = settings(cx);
        let mut subscriptions = vec![
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&playback(cx), |_, _, cx| cx.notify()),
        ];
        // The spectrum runs only while the equalizer window is open: 25 pictures a second,
        // none while paused.
        let spectrum_task = in_window.then(|| {
            playback(cx).read(cx).set_spectrum(true);
            subscriptions.push(cx.on_release(|_, cx| playback(cx).read(cx).set_spectrum(false)));
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(30))
                        .await;
                    let Ok(()) = this.update(cx, |this, cx| this.update_spectrum(cx)) else {
                        break;
                    };
                }
            })
        });
        Self {
            settings,
            in_window,
            drag: Drag::None,
            menu_open: false,
            naming: None,
            graph_bounds: Default::default(),
            import_error: None,
            spectrum: vec![SPECTRUM_FLOOR; SPECTRUM_BANDS],
            _spectrum_task: spectrum_task,
            _subscriptions: subscriptions,
        }
    }

    fn change(
        &mut self,
        cx: &mut Context<Self>,
        quietly: bool,
        change: impl FnOnce(&mut Settings),
    ) {
        self.settings.update(cx, |s, cx| {
            if quietly {
                s.update_quietly(cx, change)
            } else {
                s.update(cx, change)
            }
        });
    }

    fn slide(&mut self, target: Drag, event: SlideEvent, cx: &mut Context<Self>) {
        let (fraction, done) = match event {
            SlideEvent::Move(f) => (f, false),
            SlideEvent::End(f) => (f, true),
        };
        self.drag = if done { Drag::None } else { target };
        self.change(cx, !done, move |v| {
            let profile = v.eq_profile_mut();
            profile.enabled = true;
            match target {
                Drag::Band(band) => profile.gains[band] = half_db((fraction * 2.0 - 1.0) * 12.0),
                Drag::Bass => {
                    profile.bass_boost = half_db(fraction * BASS_BOOST_MAX_DB);
                    if profile.bass_boost > 0.0 {
                        profile.bass_amount = profile.bass_boost;
                    }
                }
                Drag::Gain => {
                    let (low, high) = GAIN_RANGE_DB;
                    profile.gain_db = half_db(low + fraction * (high - low));
                }
                Drag::None | Drag::Node(_) => {}
            }
        });
    }

    /// A new picture of the spectrum: levels rise at once and fall slowly, as on a meter.
    fn update_spectrum(&mut self, cx: &mut Context<Self>) {
        let fresh = playback(cx).read(cx).spectrum(SPECTRUM_BANDS);
        let mut moved = false;
        for (shown, new) in self.spectrum.iter_mut().zip(fresh) {
            // Up quickly but not in one jump, down slowly: smooth like a meter.
            let next = if new > *shown {
                *shown + (new - *shown) * 0.55
            } else {
                (*shown - 1.4).max(new)
            }
            .max(SPECTRUM_FLOOR);
            if (next - *shown).abs() > 0.05 {
                moved = true;
            }
            *shown = next;
        }
        if moved {
            cx.notify();
        }
    }

    /// Where on the graph a point is, as frequency and gain (None outside the graph).
    fn graph_value(&self, position: gpui::Point<gpui::Pixels>) -> Option<(f32, f32)> {
        let bounds = self.graph_bounds.get()?;
        let fx = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width))
            .clamp(0.0, 1.0);
        let fy = (f32::from(position.y - bounds.origin.y) / f32::from(bounds.size.height))
            .clamp(0.0, 1.0);
        let frequency = 10f32.powf(20f32.log10() + fx * 3.0);
        let gain = 12.0 - fy * 24.0;
        Some((frequency, gain))
    }

    /// The nodes on the graph, in screen coordinates: one per filter in the advanced view,
    /// one per band in the simple view.
    fn node_points(&self, cx: &Context<Self>) -> Vec<(usize, f32, f32)> {
        let Some(bounds) = self.graph_bounds.get() else {
            return Vec::new();
        };
        let profile = self.settings.read(cx).value.eq_profile();
        let curve = EqSettings {
            enabled: true,
            ..profile.engine()
        };
        let frequencies: Vec<f32> = if profile.advanced {
            profile.filters.iter().map(|f| f.frequency).collect()
        } else {
            EQ_BANDS.to_vec()
        };
        frequencies
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let x = f32::from(bounds.origin.x) + graph_x(f) * f32::from(bounds.size.width);
                let y = f32::from(bounds.origin.y)
                    + graph_y(curve.curve_db(f, 48_000.0)) * f32::from(bounds.size.height);
                (i, x, y)
            })
            .collect()
    }

    /// The node within reach of the mouse, if any.
    fn node_at(&self, position: gpui::Point<gpui::Pixels>, cx: &Context<Self>) -> Option<usize> {
        let (px_, py_) = (f32::from(position.x), f32::from(position.y));
        self.node_points(cx)
            .into_iter()
            .map(|(i, x, y)| (i, ((x - px_).powi(2) + (y - py_).powi(2)).sqrt()))
            .filter(|(_, d)| *d < 16.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Mouse down on the graph, as in FL Studio: grab a node; a double click on a node takes
    /// it away (simple view: back to 0 dB), on an empty spot adds a filter there (advanced).
    fn press_graph(&mut self, event: &gpui::MouseDownEvent, cx: &mut Context<Self>) {
        let advanced = self.settings.read(cx).value.eq_profile().advanced;
        let node = self.node_at(event.position, cx);
        // Exactly the second click: a third one (a double click to add a filter, then a press
        // to drag it) grabs the new node instead of taking it away again.
        if event.click_count == 2 {
            match (node, advanced) {
                (Some(i), true) => self.change(cx, false, move |v| {
                    let p = v.eq_profile_mut();
                    if i < p.filters.len() {
                        p.filters.remove(i);
                        p.filters_name.clear();
                    }
                }),
                (Some(i), false) => self.change(cx, false, move |v| {
                    v.eq_profile_mut().gains[i] = 0.0;
                }),
                (None, true) => {
                    if let Some((frequency, gain)) = self.graph_value(event.position) {
                        self.change(cx, false, move |v| {
                            let p = v.eq_profile_mut();
                            if p.filters.len() < lumifi_engine::dsp::MAX_FILTERS {
                                p.filters.push(crate::settings::FilterSetting {
                                    kind: crate::settings::FilterType::Peak,
                                    frequency: frequency.round(),
                                    gain: half_db(gain).clamp(-12.0, 12.0),
                                    q: 1.0,
                                });
                                p.filters_name.clear();
                                p.enabled = true;
                            }
                        });
                    }
                }
                (None, false) => {}
            }
            self.drag = Drag::None;
            return;
        }
        if let Some(i) = node {
            self.drag = Drag::Node(i);
            cx.notify();
        }
    }

    /// The wheel over a node of the advanced view makes its bell narrower or wider (Q).
    fn wheel_graph(&mut self, event: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        if !self.settings.read(cx).value.eq_profile().advanced {
            return;
        }
        let Some(i) = self.node_at(event.position, cx) else {
            return;
        };
        let notches = match event.delta {
            gpui::ScrollDelta::Lines(l) => l.y,
            gpui::ScrollDelta::Pixels(p) => f32::from(p.y) / 40.0,
        };
        if notches.abs() < 0.01 {
            return;
        }
        let factor = 1.15f32.powf(notches);
        self.change(cx, false, move |v| {
            if let Some(f) = v.eq_profile_mut().filters.get_mut(i) {
                f.q = ((f.q * factor * 100.0).round() / 100.0).clamp(0.1, 10.0);
            }
        });
    }

    fn move_node(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        done: bool,
        cx: &mut Context<Self>,
    ) {
        let Drag::Node(index) = self.drag else {
            return;
        };
        let Some((frequency, gain)) = self.graph_value(position) else {
            return;
        };
        if done {
            self.drag = Drag::None;
        }
        self.change(cx, !done, move |v| {
            let p = v.eq_profile_mut();
            p.enabled = true;
            if p.advanced {
                if let Some(f) = p.filters.get_mut(index) {
                    f.frequency = (frequency.round()).clamp(20.0, 20_000.0);
                    f.gain = half_db(gain).clamp(-12.0, 12.0);
                    p.filters_name.clear();
                }
            } else if let Some(band) = p.gains.get_mut(index) {
                // The bands keep their frequency: only up and down.
                *band = half_db(gain).clamp(-12.0, 12.0);
            }
        });
    }

    fn import_autoeq(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(crate::i18n::t("Importa").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let filters = crate::settings::parse_autoeq(&text);
            let name = path
                .file_stem()
                .map(|s| {
                    s.to_string_lossy()
                        .replace("ParametricEQ", "")
                        .trim()
                        .to_owned()
                })
                .unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if filters.is_empty() {
                    this.import_error = Some(
                        crate::i18n::t(
                            "Questo file non sembra un profilo AutoEq (ParametricEQ.txt).",
                        )
                        .into(),
                    );
                    cx.notify();
                    return;
                }
                this.import_error = None;
                this.change(cx, false, move |v| {
                    let p = v.eq_profile_mut();
                    p.filters = filters;
                    p.filters_name = name;
                    p.advanced = true;
                    p.enabled = true;
                });
            });
        })
        .detach();
    }

    fn start_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = false;
        let count = self.settings.read(cx).value.eq_presets.len();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(crate::i18n::t("Nome del preset"), cx);
            input.set_text(
                crate::tr!(
                    "Il mio preset {}",
                    "My preset {}",
                    "Minha predefinição {}",
                    "Mon préréglage {}",
                    "Meine Voreinstellung {}",
                    "Mi preajuste {}",
                    count + 1
                ),
                cx,
            );
            input.select_all_text(cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event, cx| match event {
            InputEvent::Submit => this.save_preset(&input, cx),
            InputEvent::Cancel => {
                this.naming = None;
                cx.notify();
            }
            InputEvent::Changed => {}
        });
        self._subscriptions.push(subscription);
        let focus = input.read(cx).focus_handle_ref().clone();
        window.focus(&focus);
        self.naming = Some(input);
        cx.notify();
    }

    fn save_preset(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        let name = input.read(cx).text().trim().to_owned();
        self.naming = None;
        if name.is_empty() {
            cx.notify();
            return;
        }
        self.change(cx, false, move |v| {
            let gains = v.eq_profile().gains;
            match v.eq_presets.iter_mut().find(|p| p.name == name) {
                Some(existing) => existing.gains = gains,
                None => v.eq_presets.push(EqPreset { name, gains }),
            }
        });
    }

    pub fn render_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(window, cx);
        let value = self.settings.read(cx).value.clone();
        let profile = value.eq_profile();
        let enabled = profile.enabled;
        let gains = profile.gains;
        let bypass = playback(cx).read(cx).eq_bypassed();
        let device: SharedString = value
            .output_device
            .clone()
            .unwrap_or_else(|| crate::i18n::t("uscita di sistema").into())
            .into();
        let curve_settings = EqSettings {
            enabled: true,
            ..profile.engine()
        };
        let preamp = curve_settings.preamp_db();
        let level = curve_settings.level_db();
        let same = |curve: &[f32; 10]| curve.iter().zip(gains).all(|(a, b)| (a - b).abs() < 0.01);
        let preset_name: SharedString = EQ_PRESETS
            .iter()
            .find(|(_, curve)| same(curve))
            .map(|(name, _)| SharedString::from(*name))
            .or_else(|| {
                value
                    .eq_presets
                    .iter()
                    .find(|p| same(&p.gains))
                    .map(|p| p.name.clone().into())
            })
            .unwrap_or_else(|| crate::i18n::t("Personalizzato").into());
        let line = if enabled { theme.accent } else { theme.muted };
        let grid = theme.hairline;
        let zero = theme.hairline_strong;
        let area = gpui::Rgba {
            a: if enabled { 0.16 } else { 0.08 },
            ..line
        };

        // The response curve, drawn as in the design (without preamp and gain: the shape).
        let graph_bounds = self.graph_bounds.clone();
        let spectrum = self.in_window.then(|| self.spectrum.clone());
        let spectrum_color = gpui::Rgba {
            a: 0.10,
            ..theme.text
        };
        let graph = gpui::canvas(
            move |bounds, _, _| graph_bounds.set(Some(bounds)),
            move |bounds, _, window, _| {
                let left = f32::from(bounds.origin.x);
                let top = f32::from(bounds.origin.y);
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                let at =
                    |fx: f32, fy: f32| gpui::point(px(left + fx * width), px(top + fy * height));
                // What is playing, in grey behind everything: −84 dB at the bottom, 0 at the top.
                if let Some(levels) = spectrum
                    .as_ref()
                    .filter(|l| l.iter().any(|&v| v > SPECTRUM_FLOOR))
                {
                    let n = levels.len() as f32;
                    let points: Vec<_> = levels
                        .iter()
                        .enumerate()
                        .map(|(i, level)| {
                            let fy =
                                1.0 - ((level - SPECTRUM_FLOOR) / -SPECTRUM_FLOOR).clamp(0.0, 1.0);
                            at((i as f32 + 0.5) / n, fy)
                        })
                        .collect();
                    // A soft outline: curves through the midpoints between bands.
                    let mut b = gpui::PathBuilder::fill();
                    b.move_to(at(0.0, 1.0));
                    b.line_to(points[0]);
                    for pair in points.windows(2) {
                        let mid =
                            gpui::point((pair[0].x + pair[1].x) / 2., (pair[0].y + pair[1].y) / 2.);
                        b.curve_to(mid, pair[0]);
                    }
                    b.line_to(*points.last().unwrap_or(&at(1.0, 1.0)));
                    b.line_to(at(1.0, 1.0));
                    b.close();
                    if let Ok(path) = b.build() {
                        window.paint_path(path, spectrum_color);
                    }
                }
                for f in [
                    20., 50., 100., 200., 500., 1000., 2000., 5000., 10000., 20000.,
                ] {
                    let mut b = gpui::PathBuilder::stroke(px(1.));
                    b.move_to(at(graph_x(f), 0.0));
                    b.line_to(at(graph_x(f), 1.0));
                    if let Ok(path) = b.build() {
                        window.paint_path(path, grid);
                    }
                }
                for db in [12., 6., 0., -6., -12.] {
                    let mut b = gpui::PathBuilder::stroke(px(1.));
                    b.move_to(at(0.0, graph_y(db)));
                    b.line_to(at(1.0, graph_y(db)));
                    if let Ok(path) = b.build() {
                        window.paint_path(path, if db == 0.0 { zero } else { grid });
                    }
                }
                let points: Vec<_> = (0..=140)
                    .map(|i| {
                        let f = 20.0 * 1000f32.powf(i as f32 / 140.0);
                        at(graph_x(f), graph_y(curve_settings.curve_db(f, 48_000.0)))
                    })
                    .collect();
                let mut fill = gpui::PathBuilder::fill();
                fill.move_to(at(0.0, graph_y(0.0)));
                for p in &points {
                    fill.line_to(*p);
                }
                fill.line_to(at(1.0, graph_y(0.0)));
                fill.close();
                if let Ok(path) = fill.build() {
                    window.paint_path(path, area);
                }
                let mut stroke = gpui::PathBuilder::stroke(px(2.5));
                stroke.move_to(points[0]);
                for p in &points[1..] {
                    stroke.line_to(*p);
                }
                if let Ok(path) = stroke.build() {
                    window.paint_path(path, line);
                }
            },
        )
        .absolute()
        .top(px(8.))
        .bottom(px(24.))
        .left(px(34.))
        .right(px(14.));

        let freq_labels = [
            20., 50., 100., 200., 500., 1000., 2000., 5000., 10000., 20000.,
        ]
        .into_iter()
        .map(|f| {
            div()
                .absolute()
                .bottom(px(5.))
                .left(gpui::relative(graph_x(f)))
                .w(px(30.))
                .ml(px(-15.))
                .flex()
                .justify_center()
                .text_size(px(10.))
                .text_color(theme.muted)
                .child(band_label(f))
        });
        let db_labels = [12., 6., 0., -6., -12.].into_iter().map(|db: f32| {
            div()
                .absolute()
                .left(px(-30.))
                .w(px(24.))
                .top(gpui::relative(graph_y(db)))
                .mt(px(-7.))
                .flex()
                .justify_end()
                .text_size(px(10.))
                .text_color(theme.muted)
                .child(if db > 0.0 {
                    format!("+{db}")
                } else if db < 0.0 {
                    format!("−{}", -db)
                } else {
                    "0".into()
                })
        });
        let advanced = profile.advanced;
        let node_points: Vec<(usize, f32)> = if advanced {
            profile
                .filters
                .iter()
                .enumerate()
                .map(|(i, f)| (i, f.frequency))
                .collect()
        } else {
            // Every band has its node, as in FL Studio: drag it up or down.
            EQ_BANDS.iter().enumerate().map(|(i, f)| (i, *f)).collect()
        };
        let dragged_node = match self.drag {
            Drag::Node(i) => Some(i),
            _ => None,
        };
        let nodes = node_points.into_iter().map(|(i, f)| {
            let f = &f;
            {
                let db = curve_settings.curve_db(*f, 48_000.0);
                div()
                    .absolute()
                    .left(gpui::relative(graph_x(*f)))
                    .top(gpui::relative(graph_y(db)))
                    .ml(px(-9.))
                    .mt(px(-9.))
                    .size(px(18.))
                    .rounded_full()
                    .bg(if dragged_node == Some(i) {
                        line
                    } else {
                        theme.surface
                    })
                    .border_2()
                    .border_color(line)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.5))
                    .font_weight(FontWeight::BOLD)
                    .child((i + 1).to_string())
            }
        });

        let entity = cx.entity().downgrade();
        let drag = self.drag;
        let knob_color = if enabled { theme.accent } else { theme.muted };
        let bands: Vec<_> = EQ_BANDS
            .iter()
            .zip(gains)
            .enumerate()
            .map(|(i, (f, gain))| {
                let fraction = (gain + 12.0) / 24.0;
                let this = entity.clone();
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(if gain.abs() > 0.01 {
                                theme.accent_text
                            } else {
                                theme.muted
                            })
                            .child(format_db(gain)),
                    )
                    .child(vertical_slider(
                        ("eq-band", i),
                        drag == Drag::Band(i),
                        div().w(px(28.)).h(px(120.)).flex().justify_center().child(
                            div()
                                .w(px(4.))
                                .h_full()
                                .rounded(px(2.))
                                .bg(theme.track)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(-1.))
                                        .w(px(6.))
                                        .h(px(1.))
                                        .top(gpui::relative(0.5))
                                        .bg(theme.muted),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(-6.))
                                        .size(px(16.))
                                        .mt(px(-8.))
                                        .top(gpui::relative(1.0 - fraction))
                                        .rounded_full()
                                        .bg(knob_color)
                                        .border_2()
                                        .border_color(theme.surface),
                                ),
                        ),
                        move |event, _, cx| {
                            let _ =
                                this.update(cx, |this, cx| this.slide(Drag::Band(i), event, cx));
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(band_label(*f)),
                    )
            })
            .collect();

        // A horizontal slider with its value, for bass boost and gain.
        let hslider = |id: &'static str, fraction: f32, target: Drag, active: bool| {
            let this = entity.clone();
            slider(
                id,
                drag == target,
                div().w_full().h(px(20.)).flex().items_center().child(
                    div()
                        .w_full()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(theme.track)
                        .relative()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(fraction.clamp(0.0, 1.0)))
                                .rounded(px(2.))
                                .bg(if active { theme.accent } else { theme.muted }),
                        )
                        .child(
                            div()
                                .absolute()
                                .top(px(-6.))
                                .left(gpui::relative(fraction.clamp(0.0, 1.0)))
                                .ml(px(-8.))
                                .size(px(16.))
                                .rounded_full()
                                .bg(if active { theme.accent } else { theme.muted })
                                .border_2()
                                .border_color(theme.surface),
                        ),
                ),
                move |event, _, cx| {
                    let _ = this.update(cx, |this, cx| this.slide(target, event, cx));
                },
            )
        };
        let bass_on = profile.bass_boost > 0.01;
        let (gain_low, gain_high) = GAIN_RANGE_DB;
        let gain_fraction = (profile.gain_db - gain_low) / (gain_high - gain_low);
        let may_clip = level > 0.05;
        let extra_card = |label: &'static str, hint: &'static str| {
            div()
                .flex_1()
                .min_w_0()
                .px(px(14.))
                .py(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.hairline)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(div().text_size(px(12.)).text_color(theme.muted).child(hint)),
                )
        };
        let bass_card = extra_card(
            crate::i18n::t("Bass boost"),
            crate::i18n::t("Bassi più pieni sotto i 100 Hz."),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(switch(bass_on, &theme).id("bass-on").on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.change(cx, false, |v| {
                            let p = v.eq_profile_mut();
                            if p.bass_boost > 0.01 {
                                p.bass_amount = p.bass_boost;
                                p.bass_boost = 0.0;
                            } else {
                                p.bass_boost = if p.bass_amount > 0.01 {
                                    p.bass_amount
                                } else {
                                    6.0
                                };
                                p.enabled = true;
                            }
                        })
                    },
                )))
                .child(div().flex_1().min_w_0().child(hslider(
                    "bass-amount",
                    profile.bass_boost / BASS_BOOST_MAX_DB,
                    Drag::Bass,
                    enabled && bass_on,
                )))
                .child(
                    div()
                        .w(px(56.))
                        .flex()
                        .justify_end()
                        .text_size(px(12.))
                        .text_color(if bass_on {
                            theme.accent_text
                        } else {
                            theme.muted
                        })
                        .child(format_db(profile.bass_boost)),
                ),
        );
        let gain_card = extra_card(
            crate::i18n::t("Gain"),
            crate::i18n::t("Alza o abbassa tutto, dopo il preamp automatico."),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().child(hslider(
                    "gain",
                    gain_fraction,
                    Drag::Gain,
                    enabled,
                )))
                .child(
                    div()
                        .w(px(56.))
                        .flex()
                        .justify_end()
                        .text_size(px(12.))
                        .child(format_db(profile.gain_db)),
                ),
        )
        .when(may_clip, |d| {
            d.child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.accent_text)
                    .child(crate::i18n::t("Sopra 0 dB può distorcere.")),
            )
        });

        // The preset selector and its list.
        let mut menu_items: Vec<AnyElement> = Vec::new();
        if self.menu_open {
            let item = |id: SharedString, label: SharedString, checked: bool| {
                div()
                    .id(id)
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.hover))
                    .child(
                        div()
                            .w(px(14.))
                            .when(checked, |d| d.child(icon("check", 13., theme.accent_text))),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(label))
            };
            let heading = |text: &'static str| {
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .text_size(px(11.))
                    .text_color(theme.faint)
                    .child(text)
            };
            menu_items.push(heading(crate::i18n::t("Pronti")).into_any_element());
            for (name, curve) in EQ_PRESETS {
                menu_items.push(
                    item(
                        format!("eq-preset-{name}").into(),
                        name.into(),
                        preset_name.as_ref() == name,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.menu_open = false;
                        this.change(cx, false, |v| {
                            let p = v.eq_profile_mut();
                            p.gains = curve;
                            p.enabled = true;
                        })
                    }))
                    .into_any_element(),
                );
            }
            if !value.eq_presets.is_empty() {
                menu_items.push(heading(crate::i18n::t("I tuoi")).into_any_element());
                for (index, preset) in value.eq_presets.iter().enumerate() {
                    let gains = preset.gains;
                    let checked = preset_name.as_ref() == preset.name.as_str();
                    menu_items.push(
                        item(
                            format!("eq-user-{index}").into(),
                            preset.name.clone().into(),
                            checked,
                        )
                        .child(
                            div()
                                .id(("eq-user-delete", index))
                                .size(px(22.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(5.))
                                .hover(|d| d.bg(theme.hover))
                                .child(icon("trash", 12., theme.muted))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.change(cx, false, |v| {
                                        if index < v.eq_presets.len() {
                                            v.eq_presets.remove(index);
                                        }
                                    })
                                })),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.menu_open = false;
                            this.change(cx, false, |v| {
                                let p = v.eq_profile_mut();
                                p.gains = gains;
                                p.enabled = true;
                            })
                        }))
                        .into_any_element(),
                    );
                }
            }
            menu_items.push(
                div()
                    .my(px(4.))
                    .h(px(1.))
                    .bg(theme.hairline)
                    .into_any_element(),
            );
            menu_items.push(
                item(
                    "eq-save".into(),
                    crate::i18n::t("Salva come preset…").into(),
                    false,
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.start_naming(window, cx)),
                )
                .into_any_element(),
            );
        }
        let selector = div()
            .relative()
            .child(
                div()
                    .id("eq-preset")
                    .h(px(32.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.hairline)
                    .bg(theme.field)
                    .text_size(px(12.5))
                    .cursor_pointer()
                    .hover(|d| d.bg(theme.hover))
                    .child(
                        div()
                            .text_color(theme.muted)
                            .child(crate::i18n::t("Preset")),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(preset_name.clone()),
                    )
                    .child(icon("chevron-down", 12., theme.muted))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })),
            )
            .when(self.menu_open, |d| {
                d.child(deferred(
                    anchored().snap_to_window_with_margin(px(8.)).child(
                        div()
                            .id("eq-preset-menu")
                            .occlude()
                            .mt(px(36.))
                            .w(px(240.))
                            .p(px(4.))
                            .rounded(px(10.))
                            .bg(theme.raised)
                            .border_1()
                            .border_color(theme.hairline)
                            .shadow_lg()
                            .text_size(px(12.5))
                            .children(menu_items)
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.menu_open = false;
                                cx.notify();
                            })),
                    ),
                ))
            });

        let naming_row = self.naming.clone().map(|input| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .h(px(32.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(theme.accent)
                        .bg(theme.field)
                        .child(input.clone()),
                )
                .child(
                    div()
                        .id("eq-save-confirm")
                        .h(px(32.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(theme.accent)
                        .text_color(theme.on_accent)
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .child(crate::i18n::t("Salva"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.save_preset(&input, cx)
                        })),
                )
                .child(
                    outline_button("eq-save-cancel", crate::i18n::t("Annulla"), &theme).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.naming = None;
                            cx.notify();
                        }),
                    ),
                )
        });

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_family(crate::theme::display_font(cx))
                                    .text_size(px(22.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::t("Equalizzatore")),
                            )
                            .child(switch(enabled, &theme).id("eq-on").on_click(cx.listener(
                                |this, _: &ClickEvent, _, cx| {
                                    this.change(cx, false, |v| {
                                        let p = v.eq_profile_mut();
                                        p.enabled = !p.enabled;
                                    })
                                },
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                segments(&theme)
                                    .child(
                                        segment(
                                            "eq-simple",
                                            crate::i18n::t("Semplice"),
                                            !advanced,
                                            &theme,
                                        )
                                        .on_click(
                                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.change(cx, false, |v| {
                                                    v.eq_profile_mut().advanced = false
                                                })
                                            }),
                                        ),
                                    )
                                    .child(
                                        segment(
                                            "eq-advanced",
                                            crate::i18n::t("Avanzata"),
                                            advanced,
                                            &theme,
                                        )
                                        .on_click(
                                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.change(cx, false, |v| {
                                                    v.eq_profile_mut().advanced = true
                                                })
                                            }),
                                        ),
                                    ),
                            )
                            .when(!self.in_window, |d| {
                                d.child(
                                    outline_button(
                                        "eq-window",
                                        crate::i18n::t("Apri in una finestra"),
                                        &theme,
                                    )
                                    .on_click(|_, _, cx| cx.defer(crate::windows::open_equalizer)),
                                )
                            })
                            .child(
                                outline_button(
                                    "eq-ab",
                                    crate::i18n::t("Ascolta senza (A/B)"),
                                    &theme,
                                )
                                .when(bypass, |d| {
                                    d.bg(theme.accent_soft)
                                        .border_color(theme.accent)
                                        .text_color(theme.accent_text)
                                })
                                .on_click(|_, _, cx| {
                                    playback(cx).update(cx, |p, cx| p.toggle_eq_bypass(cx))
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(!advanced, |d| d.child(selector))
                    .when(advanced, |d| {
                        d.child(
                            div()
                                .h(px(32.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(theme.hairline)
                                .bg(theme.field)
                                .text_size(px(12.5))
                                .child(
                                    div()
                                        .text_color(theme.muted)
                                        .child(crate::i18n::t("Profilo")),
                                )
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                    if profile.filters_name.is_empty() {
                                        SharedString::from(crate::i18n::t("Personalizzato"))
                                    } else {
                                        SharedString::from(format!(
                                            "{} · AutoEq",
                                            profile.filters_name
                                        ))
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id("eq-import")
                                .h(px(32.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .rounded(px(8.))
                                .bg(theme.accent_soft)
                                .text_color(theme.accent_text)
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .child(crate::i18n::t("Importa profilo AutoEq"))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.import_autoeq(cx)
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(SharedString::from(crate::tr!(
                                "Salvato per: {device}",
                                "Saved for: {device}",
                                "Salvo para: {device}",
                                "Enregistré pour : {device}",
                                "Gespeichert für: {device}",
                                "Guardado para: {device}"
                            ))),
                    ),
            )
            .children(naming_row)
            .child(
                div()
                    .relative()
                    .h(px(220.))
                    .rounded(px(10.))
                    .bg(theme.ground)
                    .border_1()
                    .border_color(theme.hairline)
                    .child(graph)
                    .child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .bottom(px(24.))
                            .left(px(34.))
                            .right(px(14.))
                            .children(db_labels)
                            .children(nodes)
                            .child(
                                div()
                                    .id("eq-graph-drag")
                                    .absolute()
                                    .inset_0()
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                                            this.press_graph(e, cx)
                                        }),
                                    )
                                    .on_scroll_wheel(cx.listener(
                                        |this, e: &gpui::ScrollWheelEvent, _, cx| {
                                            this.wheel_graph(e, cx)
                                        },
                                    ))
                                    .on_mouse_move(cx.listener(
                                        |this, e: &gpui::MouseMoveEvent, _, cx| {
                                            if e.pressed_button == Some(MouseButton::Left) {
                                                this.move_node(e.position, false, cx)
                                            }
                                        },
                                    ))
                                    .on_mouse_up(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &gpui::MouseUpEvent, _, cx| {
                                            this.move_node(e.position, true, cx)
                                        }),
                                    )
                                    .on_mouse_up_out(
                                        MouseButton::Left,
                                        cx.listener(|this, e: &gpui::MouseUpEvent, _, cx| {
                                            this.move_node(e.position, true, cx)
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .h(px(24.))
                            .left(px(34.))
                            .right(px(14.))
                            .children(freq_labels),
                    ),
            )
            .when(!advanced, |d| {
                d.child(
                    div()
                        .px(px(8.))
                        .py(px(12.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(theme.hairline)
                        .flex()
                        .when(!enabled, |d| d.opacity(0.6))
                        .children(bands),
                )
            })
            .when(advanced, |d| {
                d.child(self.filter_cards(&profile, &theme, cx))
            })
            .children(self.import_error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(theme.accent_text)
                    .child(error)
            }))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .when(!enabled, |d| d.opacity(0.6))
                    .child(bass_card)
                    .child(gain_card),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .text_color(theme.muted)
                            .child(crate::i18n::t("Preamp automatico"))
                            .child(
                                div()
                                    .text_color(theme.text)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format_db(preamp)),
                            )
                            .child(crate::i18n::t("· niente clipping")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(
                                advanced && profile.filters.len() < lumifi_engine::dsp::MAX_FILTERS,
                                |d| {
                                    d.child(
                                        outline_button(
                                            "eq-add",
                                            crate::i18n::t("Aggiungi filtro"),
                                            &theme,
                                        )
                                        .on_click(
                                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                                this.change(cx, false, |v| {
                                                    let p = v.eq_profile_mut();
                                                    p.filters.push(
                                                        crate::settings::FilterSetting {
                                                            kind: crate::settings::FilterType::Peak,
                                                            frequency: 1_000.0,
                                                            gain: 0.0,
                                                            q: 1.0,
                                                        },
                                                    );
                                                    p.filters_name.clear();
                                                    p.enabled = true;
                                                })
                                            }),
                                        ),
                                    )
                                },
                            )
                            .child(
                                outline_button("eq-reset", crate::i18n::t("Azzera"), &theme)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.change(cx, false, move |v| {
                                            let p = v.eq_profile_mut();
                                            if advanced {
                                                p.filters.clear();
                                                p.filters_name.clear();
                                            } else {
                                                p.gains = [0.0; 10];
                                            }
                                            p.bass_boost = 0.0;
                                            p.gain_db = 0.0;
                                        })
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// Bands of the live spectrum and its lowest level, in dB.
const SPECTRUM_BANDS: usize = 96;
const SPECTRUM_FLOOR: f32 = -84.0;

impl EqPanel {
    /// The advanced view's filters as cards, as in the design: number and shape, Q, frequency,
    /// gain. Click the shape to change it, − and + to change Q, × to remove.
    fn filter_cards(
        &self,
        profile: &crate::settings::EqProfile,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if profile.filters.is_empty() {
            return div()
                .px(px(16.))
                .py(px(18.))
                .rounded(px(10.))
                .border_1()
                .border_color(theme.hairline)
                .text_color(theme.muted)
                .child(crate::i18n::t(
                    "Nessun filtro. Aggiungine uno, o importa il profilo AutoEq delle tue cuffie.",
                ))
                .into_any_element();
        }
        let fmt_f = |f: f32| {
            if f >= 1000.0 {
                format!(
                    "{} kHz",
                    ((f / 100.0).round() / 10.0).to_string().replace('.', ",")
                )
            } else {
                format!("{} Hz", f.round())
            }
        };
        let cards = profile.filters.iter().enumerate().map(|(i, f)| {
            let f = *f;
            let group = SharedString::from(format!("eq-card-{i}"));
            let small = |id: (&'static str, usize), label: &'static str| {
                div()
                    .id(id)
                    .size(px(18.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .text_color(theme.muted)
                    .hover(|d| d.bg(theme.hover).text_color(theme.text))
                    .child(label)
            };
            let change_q = move |factor: f32| {
                move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                    this.change(cx, false, move |v| {
                        if let Some(f) = v.eq_profile_mut().filters.get_mut(i) {
                            f.q = ((f.q * factor * 100.0).round() / 100.0).clamp(0.1, 10.0);
                        }
                    })
                }
            };
            div()
                .group(group.clone())
                .relative()
                .w(px(143.))
                .px(px(9.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(theme.hairline)
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .text_size(px(10.5))
                        .text_color(theme.muted)
                        .child(
                            div()
                                .id(("eq-kind", i))
                                .cursor_pointer()
                                .hover(|d| d.text_color(theme.text))
                                .child(format!("{} · {}", i + 1, f.kind.label()))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.change(cx, false, move |v| {
                                        if let Some(f) = v.eq_profile_mut().filters.get_mut(i) {
                                            f.kind = f.kind.next();
                                        }
                                    })
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    small(("eq-q-down", i), "−")
                                        .on_click(cx.listener(change_q(1.0 / 1.2))),
                                )
                                .child(format!("Q {}", format!("{:.2}", f.q).replace('.', ",")))
                                .child(
                                    small(("eq-q-up", i), "+").on_click(cx.listener(change_q(1.2))),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(fmt_f(f.frequency)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if f.gain >= 0.0 {
                            theme.accent_text
                        } else {
                            theme.muted
                        })
                        .child(format_db(f.gain)),
                )
                .child(
                    div()
                        .id(("eq-remove", i))
                        .absolute()
                        .top(px(-7.))
                        .right(px(-7.))
                        .size(px(18.))
                        .rounded_full()
                        .bg(theme.raised)
                        .border_1()
                        .border_color(theme.hairline_strong)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .child(icon("close", 9., theme.muted))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.change(cx, false, move |v| {
                                let p = v.eq_profile_mut();
                                if i < p.filters.len() {
                                    p.filters.remove(i);
                                    p.filters_name.clear();
                                }
                            })
                        })),
                )
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(cards)
            .child(
                div()
                    .w_full()
                    .text_size(px(11.5))
                    .text_color(theme.faint)
                    .child(crate::i18n::t("Trascina i punti per cambiare frequenza e guadagno. Rotella sul punto: più stretto o più largo. Doppio clic: aggiungi o togli un filtro.")),
            )
            .into_any_element()
    }
}

fn outline_button(
    id: &'static str,
    label: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.hairline)
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|d| d.bg(theme.hover))
        .child(label)
}

impl Render for EqPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_panel(window, cx)
    }
}

/// The equalizer's own window: the panel on the window's background, with room around it.
pub struct EqWindow {
    panel: Entity<EqPanel>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EqWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let panel = cx.new(|cx| EqPanel::new(true, cx));
        Self {
            _subscriptions: vec![
                cx.observe(&panel, |_, _, cx| cx.notify()),
                cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            ],
            panel,
        }
    }
}

impl Render for EqWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(window, cx);
        let content = self.panel.update(cx, |p, cx| p.render_panel(window, cx));
        let stop =
            |_: &gpui::MouseDownEvent, _: &mut Window, cx: &mut gpui::App| cx.stop_propagation();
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
        // The bar drawn by LumiFi, as in the library: drag to move, the title in the middle.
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
                    .id("eq-title-drag")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, |_: &gpui::MouseDownEvent, window, _| {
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
                    .child(crate::i18n::t("Equalizzatore")),
            )
            .child(div().flex_1())
            .when(!cfg!(target_os = "macos"), |d| {
                d.child(
                    window_button("eq-win-min", "win-min", false)
                        .on_click(|_, window, _| window.minimize_window()),
                )
                .child(
                    window_button("eq-win-close", "win-close", true)
                        .on_click(|_, window, _| window.remove_window()),
                )
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.ground)
            .text_color(theme.text)
            .text_size(px(13.))
            .font_family(crate::theme::ui_font(cx))
            .child(bar)
            .child(
                div()
                    .id("eq-window")
                    .key_context(crate::actions::PLAYER_CONTEXT)
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(div().px(px(24.)).pt(px(18.)).pb(px(24.)).child(content)),
            )
    }
}
