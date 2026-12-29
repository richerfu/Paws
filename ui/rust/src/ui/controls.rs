use std::rc::Rc;

use nsh_base::{button, checkbox, dialog, radio, switch, tab, tabs};
use nsh_core::element::{IntoReactive, Reactive, input};
use nsh_core::prelude::*;

use super::context::{OverlayGuard, open_external_url, try_use_app};
use super::icons::{IconName, icon};
use super::notifications::{notification_viewport, use_notification_layer};
use super::surface::{
    FinishKind, apply_finish, finish_shadows, focus_ring, hint_text, spinner_view,
};
use super::tokens::{
    Palette, control_box, control_compact, control_field, control_height, control_icon,
    control_large, control_menu_radius, control_menu_row, control_row, control_row_padding,
    control_segment, control_segment_small, control_select, control_small, font_note, font_sm,
    font_xs, hit_slop, motion, pointer, radius, radius_card, radius_control, radius_lg, radius_md,
    radius_sm, spacing, use_wide_popover,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActionKind {
    Primary,
    #[default]
    Secondary,
    Stop,
    Ghost,
}

#[derive(Clone)]
pub struct ActionProps {
    pub id: Option<String>,
    pub label: String,
    pub icon: Option<IconName>,
    pub kind: ActionKind,
    pub small: bool,
    pub fill: bool,
    pub loading: bool,
    pub disabled: bool,
    pub on_press: Rc<dyn Fn()>,
}

impl Default for ActionProps {
    fn default() -> Self {
        Self {
            id: None,
            label: String::new(),
            icon: None,
            kind: ActionKind::Secondary,
            small: false,
            fill: false,
            loading: false,
            disabled: false,
            on_press: Rc::new(|| {}),
        }
    }
}

pub fn action_button(props: ActionProps) -> AnyElement {
    let large =
        !props.small && props.fill && matches!(props.kind, ActionKind::Primary | ActionKind::Stop);
    let min_h = if props.small {
        control_small()
    } else if large {
        control_large()
    } else {
        control_height()
    };
    let kind = if props.kind == ActionKind::Primary && props.disabled && !props.loading {
        ActionKind::Secondary
    } else {
        props.kind
    };
    let fg = match kind {
        ActionKind::Primary => Palette::PRIMARY_TEXT,
        ActionKind::Stop => Palette::ON_STOP,
        ActionKind::Secondary | ActionKind::Ghost => Palette::TEXT,
    };
    let disabled = props.disabled || props.loading;
    let icon_sz = if large {
        if pointer() { 15.0 } else { 18.0 }
    } else if props.small {
        if pointer() { 12.0 } else { 14.0 }
    } else if pointer() {
        14.0
    } else {
        16.0
    };

    let mut btn = button()
        .accessibility_label(props.label.clone())
        .max_w(percentage(1.0))
        .disabled(disabled)
        .busy(props.loading)
        .hit_slop(EdgeInsets::all(px(hit_slop(min_h))))
        .min_h(px(min_h))
        .px(px(if props.small {
            if pointer() { 10.0 } else { spacing::MD }
        } else if pointer() {
            12.0
        } else {
            spacing::LG
        }))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(spacing::XS))
        .rounded(px(if props.small {
            if pointer() { 6.0 } else { 8.0 }
        } else {
            radius_control()
        }))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .transition_colors()
        .duration(motion::feedback)
        .focus_visible(focus_ring);

    if let Some(ref id) = props.id {
        btn = btn.test_id(id);
    }
    if props.fill {
        btn = btn.flex_1().min_w_0();
    }
    if disabled && !props.loading {
        btn = btn.opacity(0.5);
    }

    match kind {
        ActionKind::Primary => {
            btn = apply_finish(btn, FinishKind::Accent);
            if !disabled {
                let is_dark = dark();
                btn = btn
                    .hover(move |s| {
                        s.bg(Palette::BRAND_HOVER)
                            .shadow(finish_shadows(FinishKind::Accent, is_dark))
                    })
                    .active(|s| s.bg(Palette::BRAND_PRESSED));
            }
        }
        ActionKind::Stop => {
            btn = apply_finish(btn, FinishKind::Stop);
            if !disabled {
                let is_dark = dark();
                btn = btn
                    .hover(move |s| {
                        s.bg(Palette::STOP_HOVER)
                            .shadow(finish_shadows(FinishKind::StopHover, is_dark))
                    })
                    .active(move |s| {
                        s.bg(Palette::STOP_PRESSED)
                            .shadow(finish_shadows(FinishKind::StopPressed, is_dark))
                    });
            }
        }
        ActionKind::Secondary => {
            btn = apply_finish(btn, FinishKind::Raised);
            if !disabled {
                let is_dark = dark();
                btn = btn
                    .hover(move |s| {
                        s.bg(Palette::RAISED_HOVER)
                            .shadow(finish_shadows(FinishKind::Hover, is_dark))
                    })
                    .active(move |s| {
                        s.bg(Palette::RAISED_PRESSED)
                            .shadow(finish_shadows(FinishKind::Pressed, is_dark))
                    });
            }
        }
        ActionKind::Ghost => {
            btn = btn
                .border_color(AdaptiveColor::TRANSPARENT)
                .bg(AdaptiveColor::TRANSPARENT);
            if !disabled {
                btn = btn
                    .hover(|s| s.bg(Palette::hover()))
                    .active(|s| s.bg(Palette::SOFT));
            }
        }
    }

    if props.loading {
        btn = btn.child(spinner_view(icon_sz, fg));
    } else if let Some(ic) = props.icon {
        btn = btn.child(icon(ic, icon_sz, fg));
    }

    let on_press = props.on_press;
    btn.on_press(move || on_press())
        .child(
            text(props.label)
                .min_w_0()
                .flex_shrink(1.0)
                .number_of_lines(2)
                .text_size(px(if props.small { font_note() } else { font_sm() }))
                .line_height(px(if props.small { 18.0 } else { 20.0 }))
                .font_weight(if props.kind == ActionKind::Ghost {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::SEMIBOLD
                })
                .text_color(fg),
        )
        .into_element()
}

/// The workspace already reserves the safe area below secondary pages.
pub fn keyboard_inset() -> Points {
    px((keyboard_height().0 - safe_area().bottom.0).max(0.0))
}

pub fn action_row(children: Vec<AnyElement>) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(spacing::SM))
        .children(children)
        .into_element()
}

pub struct IconBtnProps {
    pub id: Option<String>,
    pub icon: IconName,
    pub label: String,
    pub large: bool,
    pub loading: bool,
    pub disabled: bool,
    pub on_press: Rc<dyn Fn()>,
}

pub fn icon_button(props: IconBtnProps) -> AnyElement {
    let sz = if props.large {
        control_large()
    } else {
        control_icon()
    };
    let disabled = props.disabled || props.loading;
    let on_press = props.on_press;
    let mut btn = button()
        .accessibility_label(props.label.clone())
        .disabled(disabled)
        .busy(props.loading)
        .hit_slop(EdgeInsets::all(px(hit_slop(sz))))
        .w(px(sz))
        .h(px(sz))
        .items_center()
        .justify_center()
        .rounded(px(radius_control()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(AdaptiveColor::TRANSPARENT)
        .bg(AdaptiveColor::TRANSPARENT)
        .focus_visible(focus_ring)
        .on_press(move || on_press());

    if let Some(ref id) = props.id {
        btn = btn.test_id(id);
    }
    if pointer() {
        btn = btn.tooltip(
            nsh_base::tooltip().child(
                view()
                    .px(px(spacing::SM))
                    .py(px(spacing::XS))
                    .rounded(px(radius_sm()))
                    .bg(Palette::POPOVER)
                    .border_1()
                    .border_color(Palette::BORDER)
                    .child(
                        text(props.label)
                            .text_size(px(font_xs()))
                            .text_color(Palette::TEXT),
                    ),
            ),
        );
    }
    if !disabled {
        btn = btn
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT));
    }
    if disabled && !props.loading {
        btn = btn.opacity(0.45);
    }
    let icon_size = if pointer() { 15.0 } else { 18.0 };
    let inner = if props.loading {
        spinner_view(icon_size, Palette::TEXT)
    } else {
        icon(props.icon, icon_size, Palette::TEXT)
    };
    btn.child(inner).into_element()
}

pub fn external_link_button(
    id: Option<&str>,
    label: impl Into<String>,
    url: impl Into<String>,
    small: bool,
) -> AnyElement {
    let min_h = if small {
        control_small()
    } else {
        control_height()
    };
    let label_str = label.into();
    let url_str = url.into();
    let mut btn = button()
        .role(AccessibilityRole::Link)
        .accessibility_label(label_str.clone())
        .hit_slop(EdgeInsets::all(px(hit_slop(min_h))))
        .min_h(px(min_h))
        .px(px(spacing::SM))
        .flex_row()
        .items_center()
        .gap(px(spacing::SM))
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .focus_visible(focus_ring)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .on_press(move || open_external_url(&url_str))
        .max_w(percentage(1.0))
        .child(
            text(label_str)
                .flex_shrink(1.0)
                .min_w_0()
                .text_size(px(font_sm()))
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::ACCENT),
        )
        .child(icon(IconName::ExternalLink, 14.0, Palette::MUTED));

    if let Some(tid) = id {
        btn = btn.test_id(tid);
    }
    btn.into_element()
}

#[derive(Clone)]
pub struct FieldProps {
    pub id: Option<String>,
    pub label: String,
    pub accessibility_label: Option<String>,
    pub value: Signal<String>,
    pub placeholder: Option<String>,
    pub description: Option<String>,
    pub error: Option<String>,
    pub disabled: bool,
    pub password: bool,
    pub clearable: bool,
    pub multiline: bool,
    pub editor_height: Option<f32>,
    pub mono: bool,
    pub auto_focus: bool,
    pub keyboard_type: KeyboardType,
    pub return_key_type: ReturnKeyType,
    pub leading_icon: Option<IconName>,
    pub on_change: Rc<dyn Fn(String)>,
    pub on_submit: Option<Rc<dyn Fn()>>,
}

impl FieldProps {
    pub fn with_signal(label: impl Into<String>, value: Signal<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            accessibility_label: None,
            value,
            placeholder: None,
            description: None,
            error: None,
            disabled: false,
            password: false,
            clearable: false,
            multiline: false,
            editor_height: None,
            mono: false,
            auto_focus: false,
            keyboard_type: KeyboardType::Default,
            return_key_type: ReturnKeyType::Default,
            leading_icon: None,
            on_change: Rc::new(move |next| value.set(next)),
            on_submit: None,
        }
    }
}

pub fn text_field(props: FieldProps) -> AnyElement {
    let focused = signal(false);
    let pw_visible = signal(false);
    let embedded = (control_field() - 6.0).max(20.0);
    let min_h = if props.multiline {
        props.editor_height.unwrap_or(112.0)
    } else {
        control_field().max(20.0 * font_scale().max(1.0) + 18.0)
    };
    let has_lead = props.leading_icon.is_some();
    let val_sig = props.value;
    let on_change = props.on_change.clone();
    let on_submit = props.on_submit.clone();
    let has_error = props.error.is_some();

    let mut inp = input()
        .value(move || val_sig.get())
        .label(
            props
                .accessibility_label
                .clone()
                .unwrap_or_else(|| props.label.clone()),
        )
        .placeholder(props.placeholder.clone().unwrap_or_default())
        .placeholder_color(move || {
            if dark() {
                Palette::MUTED.dark
            } else {
                Palette::MUTED.light
            }
        })
        .masked(move || props.password && !pw_visible.get())
        .keyboard_type(props.keyboard_type)
        .return_key_type(props.return_key_type)
        .auto_capitalize(AutoCapitalize::None)
        .auto_correct(false)
        .multiline(props.multiline)
        .readonly(props.disabled)
        .auto_focus(props.auto_focus)
        .w_full()
        .min_h(px(min_h))
        .pl(px(if has_lead { 36.0 } else { spacing::MD }))
        .pr(px(if props.password || props.clearable {
            40.0
        } else {
            spacing::MD
        }))
        .py(px(if props.multiline { spacing::SM } else { 0.0 }))
        .bg(Palette::FIELD)
        .border_1()
        .border_color(move || {
            if has_error {
                Palette::DANGER
            } else if focused.get() {
                Palette::RING
            } else if props.disabled {
                Palette::LINE
            } else {
                Palette::FIELD_BORDER
            }
        })
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .text_size(px(if props.mono { 12.0 } else { font_sm() }))
        .text_color(Palette::TEXT)
        .on_focus(move || focused.set(true))
        .on_blur(move || focused.set(false))
        .on_change(move |next: &str| on_change(next.to_owned()));

    if let Some(ref id) = props.id {
        inp = inp.test_id(id);
    }
    if let Some(sub) = on_submit {
        inp = inp.on_submit(move |_: &str| sub());
    }
    inp = apply_finish(inp, FinishKind::Field);

    let mut box_wrap = view().relative().w_full().min_w_0().child(inp);
    if let Some(ic) = props.leading_icon {
        box_wrap = box_wrap.child(
            view()
                .pointer_events(PointerEvents::None)
                .absolute()
                .left(px(spacing::MD))
                .top(px(0.0))
                .bottom(px(0.0))
                .justify_center()
                .child(icon(ic, 16.0, Palette::MUTED)),
        );
    }
    if props.password {
        let dis = props.disabled;
        let vis = pw_visible;
        let pw_btn = view()
            .absolute()
            .right(px(1.0))
            .top(px(0.0))
            .bottom(px(0.0))
            .justify_center()
            .child(dynamic(move || {
                let ic = if vis.get() {
                    IconName::EyeOff
                } else {
                    IconName::Eye
                };
                icon_button(IconBtnProps {
                    id: None,
                    icon: ic,
                    label: try_use_app()
                        .map(|u| u.tr("显示或隐藏密码", "Show or hide password"))
                        .unwrap_or_else(|| "Show or hide password".to_owned()),
                    large: false,
                    loading: false,
                    disabled: dis,
                    on_press: Rc::new(move || vis.update(|v| *v = !*v)),
                })
            }));
        box_wrap = box_wrap.child(pw_btn);
    } else if props.clearable {
        let on_clr = props.on_change;
        let dis = props.disabled;
        let clear_wrap = when(
            move || !dis && !val_sig.get().is_empty(),
            move || {
                let cb = on_clr.clone();
                view()
                    .absolute()
                    .right(px(1.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .justify_center()
                    .w(px(embedded))
                    .child(icon_button(IconBtnProps {
                        id: None,
                        icon: IconName::X,
                        label: try_use_app()
                            .map(|u| u.tr("清除输入", "Clear input"))
                            .unwrap_or_else(|| "Clear input".to_owned()),
                        large: false,
                        loading: false,
                        disabled: false,
                        on_press: Rc::new(move || cb(String::new())),
                    }))
            },
        );
        box_wrap = box_wrap.child(clear_wrap);
    }

    let mut col = view().w_full().min_w_0().gap(px(spacing::XS));
    if !props.label.is_empty() {
        col = col.child(
            text(props.label)
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::TEXT),
        );
    }
    col = col.child(box_wrap);
    if let Some(err) = props.error {
        col = col.child(hint_text(err, true));
    } else if let Some(desc) = props.description
        && !desc.is_empty()
    {
        col = col.child(hint_text(desc, false));
    }
    col.into_element()
}

pub fn search_field(
    id: Option<&str>,
    label: Option<&str>,
    value: Signal<String>,
    placeholder: impl Into<String>,
    disabled: bool,
    on_submit: Option<Rc<dyn Fn()>>,
) -> AnyElement {
    let ph = placeholder.into();
    let mut fp = FieldProps::with_signal("", value);
    fp.id = id.map(ToOwned::to_owned);
    fp.accessibility_label = Some(label.unwrap_or(&ph).to_owned());
    fp.placeholder = Some(ph);
    fp.disabled = disabled;
    fp.leading_icon = Some(IconName::Search);
    fp.clearable = true;
    fp.return_key_type = ReturnKeyType::Search;
    fp.on_submit = on_submit;
    text_field(fp)
}

pub enum ChoiceRow {
    Plain,
    Divided,
    Inset { divider: bool },
}

impl ChoiceRow {
    fn padding(&self) -> f32 {
        if matches!(self, Self::Inset { .. }) {
            spacing::MD
        } else {
            0.0
        }
    }

    fn divider(&self) -> bool {
        matches!(self, Self::Divided | Self::Inset { divider: true })
    }
}

fn choice_label(title: &str, subtitle: Option<&str>) -> AnyElement {
    let mut text_col = view().flex_1().min_w_0().gap(px(spacing::XXS)).child(
        text(title.to_owned())
            .text_size(px(font_sm()))
            .line_height(px(20.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(Palette::TEXT),
    );
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        text_col = text_col.child(
            text(sub.to_owned())
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .text_color(Palette::MUTED),
        );
    }

    text_col.into_element()
}

pub fn toggle_switch(
    id: Option<&str>,
    title: impl Into<String>,
    subtitle: Option<&str>,
    value: impl Fn() -> bool + 'static,
    disabled: bool,
    layout: ChoiceRow,
    on_change: impl Fn(bool) + 'static,
) -> AnyElement {
    let title_str = title.into();
    let min_h = control_row();
    let py_v = if pointer() {
        control_row_padding() - 1.0
    } else {
        control_row_padding()
    };
    let track_w = if pointer() { 38.0 } else { 44.0 };
    let track_h = if pointer() { 22.0 } else { 26.0 };
    let knob_sz = if pointer() { 18.0 } else { 22.0 };

    let text_col = choice_label(&title_str, subtitle);
    let checked = computed(value);
    let mut row = switch()
        .accessibility_label(title_str)
        .checked(checked)
        .on_change(move |&on: &bool| on_change(on))
        .track_style(move |s| {
            s.w(px(track_w))
                .h(px(track_h))
                .flex_shrink_0()
                .rounded(px(track_h / 2.0))
                .border_1()
                .p(px(1.0))
                .border_color(move || {
                    if checked.get() {
                        Palette::BRAND_BORDER
                    } else {
                        Palette::TRACK_BORDER
                    }
                })
                .bg(move || {
                    if checked.get() {
                        Palette::BRAND_FILL
                    } else {
                        Palette::TRACK
                    }
                })
                .transition_colors()
                .duration(motion::feedback)
        })
        .thumb_style(move |s| {
            s.size(px(knob_sz))
                .rounded(px(knob_sz / 2.0))
                .bg(Palette::KNOB)
                .border_1()
                .border_color(Palette::BORDER)
                .translate_x(move || {
                    px(if checked.get() {
                        track_w - track_h
                    } else {
                        0.0
                    })
                })
                .transition_transform()
                .duration(motion::feedback)
        })
        .disabled(disabled)
        .w_full()
        .min_w_0()
        .min_h(px(min_h))
        .px(px(layout.padding()))
        .py(px(py_v))
        .flex_row_reverse()
        .items_center()
        .gap(px(spacing::MD))
        .focus_visible(focus_ring);

    if layout.divider() {
        row = row.border_b_1().border_color(Palette::LINE);
    }
    if !disabled {
        row = row
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT));
    } else {
        row = row.opacity(0.5);
    }
    if let Some(tid) = id {
        row = row.test_id(tid);
    }
    row.child(text_col).into_element()
}

pub fn check_box(
    id: Option<&str>,
    label: impl Into<String>,
    subtitle: Option<&str>,
    value: impl Fn() -> bool + 'static,
    disabled: bool,
    layout: ChoiceRow,
    on_change: impl Fn(bool) + 'static,
) -> AnyElement {
    let lbl = label.into();
    let checked = computed(value);
    let text_col = choice_label(&lbl, subtitle);
    let min_h = control_row();
    let py_v = if pointer() {
        control_row_padding() - 1.0
    } else {
        control_row_padding()
    };
    let box_sz = control_box();

    let mut row = checkbox()
        .accessibility_label(lbl)
        .checked(checked)
        .on_change(move |&next: &bool| on_change(next))
        .indicator_style(move |s| {
            s.size(px(box_sz))
                .flex_shrink_0()
                .rounded(px(radius_sm()))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .items_center()
                .justify_center()
                .border_color(Palette::FIELD_BORDER)
                .bg(Palette::FIELD)
                .checked(|s| {
                    s.border_color(Palette::BRAND_BORDER)
                        .bg(Palette::BRAND_FILL)
                })
        })
        .indicator(when(
            move || checked.get(),
            || icon(IconName::Check, 13.0, Palette::PRIMARY_TEXT),
        ))
        .disabled(disabled)
        .w_full()
        .min_w_0()
        .min_h(px(min_h))
        .px(px(layout.padding()))
        .py(px(py_v))
        .flex_row()
        .items_center()
        .gap(px(spacing::MD))
        .focus_visible(focus_ring);
    if layout.divider() {
        row = row.border_b_1().border_color(Palette::LINE);
    }
    if !disabled {
        row = row
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT));
    } else {
        row = row.opacity(0.5);
    }
    if let Some(tid) = id {
        row = row.test_id(tid);
    }
    row.child(text_col).into_element()
}

pub fn radio_mark(selected: bool) -> AnyElement {
    let sz = control_box();
    let inner_sz = if pointer() { 7.0 } else { 9.0 };
    let mut ring = view()
        .w(px(sz))
        .h(px(sz))
        .rounded(px(radius::FULL))
        .border_1()
        .items_center()
        .justify_center()
        .border_color(if selected {
            Palette::BRAND_BORDER
        } else {
            Palette::FIELD_BORDER
        })
        .bg(if selected {
            Palette::BRAND_FILL
        } else {
            Palette::FIELD
        });
    if selected {
        ring = apply_finish(ring, FinishKind::Accent).child(
            view()
                .w(px(inner_sz))
                .h(px(inner_sz))
                .rounded(px(radius::FULL))
                .bg(Palette::PRIMARY_TEXT),
        );
    }
    ring.into_element()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
    pub disabled: bool,
}

impl ChoiceOption {
    pub fn simple(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
            disabled: false,
        }
    }
}

pub fn radio_group(
    label: String,
    options: Vec<ChoiceOption>,
    value: impl Fn() -> String + 'static,
    on_change: impl Fn(String) + 'static,
    inset_row: bool,
    id_prefix: Option<&str>,
) -> AnyElement {
    let val_fn = Rc::new(value);
    let on_chg = Rc::new(on_change);
    let prefix = id_prefix.map(ToOwned::to_owned);
    let len = options.len();
    let mut children = Vec::with_capacity(len);
    for (idx, opt) in options.into_iter().enumerate() {
        let opt_val = opt.value.clone();
        let opt_lbl = opt.label.clone();
        let opt_desc = opt.description.clone();
        let opt_dis = opt.disabled;
        let vf = val_fn.clone();
        let cb = on_chg.clone();
        let tid = prefix.as_ref().map(|p| format!("{p}-{}", opt_val));
        let last = idx + 1 == len;

        let mark_val = opt_val.clone();
        let mark_vf = vf.clone();
        let checked = computed(move || mark_vf() == mark_val);
        let mark_view = dynamic(move || radio_mark(checked.get()));

        let mut text_col = view().flex_1().min_w_0().gap(px(spacing::XXS)).child(
            text(opt_lbl.clone())
                .text_size(px(font_sm()))
                .line_height(px(20.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::TEXT),
        );
        if let Some(d) = opt_desc
            && !d.is_empty()
        {
            text_col = text_col.child(
                text(d)
                    .text_size(px(font_note()))
                    .line_height(px(18.0))
                    .text_color(Palette::MUTED),
            );
        }

        let click_val = opt_val.clone();
        let mut row = radio()
            .accessibility_label(opt_lbl)
            .checked(checked)
            .disabled(opt_dis)
            .w_full()
            .min_w_0()
            .min_h(px(control_row()))
            .px(px(spacing::MD))
            .py(px(if pointer() {
                control_row_padding() - 1.0
            } else {
                control_row_padding()
            }))
            .rounded(px(if inset_row { 0.0 } else { radius_md() }))
            .border_curve(BorderCurve::Continuous)
            .flex_row()
            .items_center()
            .gap(px(spacing::MD))
            .focus_visible(focus_ring)
            .on_change(move |_: &bool| cb(click_val.clone()));

        if inset_row && !last {
            row = row.border_b_1().border_color(Palette::LINE);
        }
        if !opt_dis {
            row = row
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT));
        } else {
            row = row.opacity(0.5);
        }
        if let Some(t) = tid {
            row = row.test_id(&t);
        }
        children.push(row.child(text_col).child(mark_view).into_element());
    }

    nsh_base::radio_group()
        .accessibility_label(label)
        .axis(nsh_core::geometry::Axis::Vertical)
        .w_full()
        .gap(px(if inset_row { 0.0 } else { spacing::XXS }))
        .children(children)
        .into_element()
}

pub fn choice_tile(
    id: Option<&str>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    ic: IconName,
    loading: bool,
    disabled: bool,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let title_str = title.into();
    let sub_str = subtitle.into();
    let is_dis = disabled || loading;
    let is_dark = dark();
    let icon_box = view()
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::FIELD_BORDER)
        .bg(Palette::FIELD)
        .items_center()
        .justify_center()
        .child(if loading {
            spinner_view(17.0, Palette::TEXT)
        } else {
            icon(ic, 17.0, Palette::TEXT)
        });

    let mut tile = button()
        .accessibility_label(title_str.clone())
        .disabled(is_dis)
        .busy(loading)
        .flex_1()
        .min_w_0()
        .p(px(spacing::MD))
        .gap(px(spacing::MD))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .focus_visible(focus_ring)
        .on_press(on_press);
    tile = apply_finish(tile, FinishKind::Raised);
    if !is_dis {
        tile = tile
            .hover(move |s| {
                s.bg(Palette::RAISED_HOVER)
                    .shadow(finish_shadows(FinishKind::Hover, is_dark))
            })
            .active(move |s| {
                s.bg(Palette::RAISED_PRESSED)
                    .shadow(finish_shadows(FinishKind::Pressed, is_dark))
            });
    } else if !loading {
        tile = tile.opacity(0.5);
    }
    if let Some(tid) = id {
        tile = tile.test_id(tid);
    }
    tile.child(
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(spacing::SM))
            .child(icon_box)
            .child(icon(IconName::ChevronRight, 15.0, Palette::FAINT)),
    )
    .child(
        view()
            .gap(px(spacing::XXS))
            .child(
                text(title_str)
                    .number_of_lines(1)
                    .text_size(px(font_sm()))
                    .line_height(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Palette::TEXT),
            )
            .child(
                text(sub_str)
                    .number_of_lines(2)
                    .text_size(px(font_note()))
                    .line_height(px(18.0))
                    .text_color(Palette::MUTED),
            ),
    )
    .into_element()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabOption {
    pub value: String,
    pub label: String,
    pub count: Option<usize>,
}

impl TabOption {
    pub fn simple(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            count: None,
        }
    }

    pub fn with_count(value: impl Into<String>, label: impl Into<String>, count: usize) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            count: Some(count),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SegmentWidth {
    Full,
    Inline,
    Flex,
}

impl SegmentWidth {
    pub fn inline_if(inline: bool) -> Self {
        if inline { Self::Inline } else { Self::Full }
    }
}

pub fn segmented_tabs(
    options: Vec<TabOption>,
    value: impl Fn() -> String + 'static,
    on_change: impl Fn(String) + 'static,
    id_prefix: Option<&str>,
    disabled: bool,
    width: SegmentWidth,
    small: bool,
) -> AnyElement {
    let val_fn = Rc::new(value);
    let on_chg = Rc::new(on_change);
    let is_inline = width == SegmentWidth::Inline;
    let h = if small {
        control_segment_small()
    } else {
        control_segment()
    };
    let prefix = id_prefix.map(ToOwned::to_owned);

    let mut list_items = Vec::with_capacity(options.len());
    for opt in options {
        let ov = opt.value.clone();
        let lbl = opt.label.clone();
        let cnt = opt.count;
        let vf = val_fn.clone();
        let cb = on_chg.clone();
        let tid = prefix.as_ref().map(|p| format!("{p}-{}", ov));
        let ov_active = ov.clone();

        let content = dynamic(move || {
            let active = vf() == ov_active;
            let mut row = view()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(5.0))
                .min_h(px((h - 6.0).max(18.0)))
                .px(px(if is_inline {
                    if pointer() { 9.0 } else { 10.0 }
                } else {
                    7.0
                }))
                .rounded(px(if pointer() { 6.0 } else { 7.0 }))
                .border_curve(BorderCurve::Continuous)
                .border_1();
            if active {
                row = apply_finish(row, FinishKind::Thumb);
            } else {
                row = row
                    .border_color(AdaptiveColor::TRANSPARENT)
                    .bg(AdaptiveColor::TRANSPARENT);
            }
            row = row.child(
                text(lbl.clone())
                    .number_of_lines(1)
                    .flex_shrink(1.0)
                    .min_w_0()
                    .text_size(px(if pointer() {
                        12.0
                    } else if small {
                        13.0
                    } else {
                        14.0
                    }))
                    .line_height(px(if small || pointer() { 18.0 } else { 20.0 }))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if active {
                        Palette::TEXT
                    } else {
                        Palette::MUTED
                    }),
            );
            if let Some(n) = cnt {
                row = row.child(
                    text(n.to_string())
                        .flex_shrink_0()
                        .text_size(px(font_xs()))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::MEDIUM)
                        .tabular_nums()
                        .text_color(Palette::MUTED),
                );
            }
            row
        });

        let ov_sel = ov.clone();
        let vf_sel = val_fn.clone();
        let ov_press = ov.clone();
        let mut t = tab()
            .selected(move || vf_sel() == ov_sel)
            .accessibility_label(opt.label.clone())
            .hit_slop(EdgeInsets {
                top: px(hit_slop(h - 6.0)),
                bottom: px(hit_slop(h - 6.0)),
                ..Default::default()
            })
            .disabled(disabled)
            .focus_visible(focus_ring)
            .on_press(move || cb(ov_press.clone()))
            .child(content);
        if !disabled {
            t = t
                .rounded(px(radius_sm()))
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT));
        }
        if !is_inline {
            t = t.flex_1().min_w_0();
        }
        if disabled {
            t = t.opacity(0.5);
        }
        if let Some(id) = tid {
            t = t.test_id(&id);
        }
        list_items.push(t.into_element());
    }

    let mut container = tabs()
        .max_w(percentage(1.0))
        .min_h(px(h))
        .p(px(2.0))
        .flex_row()
        .bg(Palette::INSET)
        .rounded(px(if pointer() { 9.0 } else { 10.0 }))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::BORDER);
    if width == SegmentWidth::Flex {
        container = container.flex_1().min_w_0();
    } else if !is_inline {
        container = container.w_full();
    }
    container = apply_finish(container, FinishKind::Track);
    container.children(list_items).into_element()
}

pub struct DialogProps {
    pub title: String,
    pub subtitle: Option<String>,
    pub on_close: Rc<dyn Fn()>,
    pub footer: Option<AnyElement>,
    pub content: Vec<AnyElement>,
}

pub fn dialog_modal(props: DialogProps) -> AnyElement {
    let layer = use_notification_layer();
    let wide = use_wide_popover() || is_desktop();
    let dismiss_lbl = try_use_app()
        .map(|u| u.tr("关闭通知", "Dismiss notification"))
        .unwrap_or_else(|| "Dismiss notification".to_owned());
    let close_lbl = try_use_app()
        .map(|u| u.tr("关闭", "Close"))
        .unwrap_or_else(|| "Close".to_owned());

    let on_close_cancel = props.on_close.clone();
    let on_close_backdrop = props.on_close.clone();
    let on_close_btn = props.on_close.clone();

    let mut head_left = view().flex_1().min_w_0().gap(px(spacing::XXS)).child(
        text(props.title.clone())
            .role(AccessibilityRole::Header)
            .text_size(px(if wide { 16.0 } else { 17.0 }))
            .line_height(px(22.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(Palette::TEXT),
    );
    if let Some(ref sub) = props.subtitle
        && !sub.is_empty()
    {
        head_left = head_left.child(
            text(sub.clone())
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .text_color(Palette::MUTED),
        );
    }

    let mut card_box = view()
        .w_full()
        .max_w(px(if wide { 460.0 } else { 520.0 }))
        .max_h(move || percentage(if keyboard_height().0 > 0.0 { 1.0 } else { 0.85 }))
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_1()
        .border_color(Palette::BORDER)
        .p(px(spacing::LG))
        .gap(px(spacing::MD))
        .child(
            view()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(px(spacing::SM))
                .child(head_left)
                .child(icon_button(IconBtnProps {
                    id: None,
                    icon: IconName::X,
                    label: close_lbl,
                    large: false,
                    loading: false,
                    disabled: false,
                    on_press: on_close_btn,
                })),
        )
        .child(
            scroll()
                .flex_shrink(1.0)
                .min_h_0()
                .child(view().gap(px(spacing::MD)).children(props.content)),
        );
    if let Some(foot) = props.footer {
        card_box = card_box.child(foot);
    }
    card_box = apply_finish(card_box, FinishKind::Overlay);

    let container = view()
        .flex_1()
        .items_center()
        .justify_center()
        .pt_safe_area_plus(px(spacing::LG))
        .pb(move || px(keyboard_height().0.max(safe_area().bottom.0) + spacing::LG))
        .pl_safe_area_plus(px(spacing::LG))
        .pr_safe_area_plus(px(spacing::LG))
        .child(
            view()
                .absolute()
                .top(px(0.0))
                .right(px(0.0))
                .bottom(px(0.0))
                .left(px(0.0))
                .bg(Palette::scrim())
                .on_press(move || on_close_backdrop()),
        )
        .child(card_box)
        .child(notification_viewport(layer, true, &dismiss_lbl));

    dialog()
        .label(props.title)
        .close_on_escape(true)
        .on_cancel(move || on_close_cancel())
        .child(container)
        .into_element()
}

pub type DialogAction = AnyElement;
pub type DialogButton = AnyElement;

pub fn bottom_sheet(
    title: impl Into<String>,
    subtitle: Option<&str>,
    on_close: Rc<dyn Fn()>,
    children: Vec<AnyElement>,
) -> AnyElement {
    sheet_with_footer(DialogProps {
        title: title.into(),
        subtitle: subtitle.map(str::to_owned),
        on_close,
        footer: None,
        content: children,
    })
}

pub fn sheet_with_footer(props: DialogProps) -> AnyElement {
    let DialogProps {
        title: title_str,
        subtitle,
        on_close,
        content,
        footer,
    } = props;
    let layer = use_notification_layer();
    let dismiss_lbl = try_use_app()
        .map(|u| u.tr("关闭通知", "Dismiss notification"))
        .unwrap_or_else(|| "Dismiss notification".to_owned());
    let close_lbl = try_use_app()
        .map(|u| u.tr("关闭", "Close"))
        .unwrap_or_else(|| "Close".to_owned());

    let on_cancel = on_close.clone();
    let on_bg = on_close.clone();
    let on_btn = on_close.clone();

    let mut head_col = view().flex_1().min_w_0().gap(px(2.0)).child(
        text(title_str.clone())
            .role(AccessibilityRole::Header)
            .text_size(px(16.0))
            .line_height(px(22.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(Palette::TEXT),
    );
    if let Some(sub) = subtitle.as_deref()
        && !sub.is_empty()
    {
        head_col = head_col.child(
            text(sub.to_owned())
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .text_color(Palette::MUTED),
        );
    }

    let mut sheet = view()
        .w_full()
        .max_w(px(560.0))
        .max_h(move || percentage(if keyboard_height().0 > 0.0 { 1.0 } else { 0.82 }))
        .rounded_t(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .border_t_1()
        .border_color(Palette::BORDER)
        .pt(px(spacing::MD))
        .px(px(spacing::LG))
        .pb(move || px(safe_area().bottom.0.max(spacing::LG)))
        .gap(px(spacing::MD))
        .child(
            view()
                .w(px(36.0))
                .h(px(4.0))
                .rounded(px(radius::FULL))
                .bg(Palette::BORDER)
                .self_center(),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(spacing::SM))
                .child(head_col)
                .child(icon_button(IconBtnProps {
                    id: None,
                    icon: IconName::X,
                    label: close_lbl,
                    large: false,
                    loading: false,
                    disabled: false,
                    on_press: on_btn,
                })),
        )
        .child(
            scroll().flex_shrink(1.0).min_h_0().child(
                view()
                    .gap(px(if footer.is_some() {
                        spacing::MD
                    } else {
                        spacing::XXS
                    }))
                    .children(content),
            ),
        );
    if let Some(footer) = footer {
        sheet = sheet.child(footer);
    }
    sheet = apply_finish(sheet, FinishKind::Overlay);

    dialog()
        .label(title_str)
        .close_on_escape(true)
        .on_cancel(move || on_cancel())
        .child(
            view()
                .flex_1()
                .pt_safe_area()
                .pl_safe_area()
                .pr_safe_area()
                // The sheet already pads its content by the bottom safe area.
                .pb(keyboard_inset)
                .justify_end()
                .items_center()
                .child(
                    view()
                        .absolute()
                        .top(px(0.0))
                        .right(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .bg(Palette::scrim())
                        .on_press(move || on_bg()),
                )
                .child(sheet)
                .child(notification_viewport(layer, true, &dismiss_lbl)),
        )
        .into_element()
}

pub fn sheet_action_item(
    id: Option<&str>,
    label: impl Into<String>,
    ic: Option<IconName>,
    danger: bool,
    selected: bool,
    disabled: impl IntoReactive<bool>,
    on_press: impl Fn() + 'static,
) -> AnyElement {
    let lbl = label.into();
    let disabled = disabled.into_reactive();
    let fg = if danger {
        Palette::DANGER
    } else if selected {
        Palette::ACCENT
    } else {
        Palette::TEXT
    };
    let mut row = button()
        .accessibility_label(lbl.clone())
        .disabled(disabled.clone())
        .opacity(disabled.map(|off| if off { 0.5_f32 } else { 1.0 }))
        .w_full()
        .min_h(px(control_row()))
        .px(px(spacing::MD))
        .py(px(spacing::SM))
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .flex_row()
        .items_center()
        .gap(px(spacing::MD))
        .focus_visible(focus_ring)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .on_press(on_press);
    if selected {
        row = row.bg(Palette::accent_fill());
    }
    if let Some(tid) = id {
        row = row.test_id(tid);
    }
    if let Some(icon_name) = ic {
        row = row.child(icon(icon_name, 16.0, fg));
    }
    row.child(
        text(lbl)
            .flex_1()
            .min_w_0()
            .number_of_lines(1)
            .text_size(px(font_sm()))
            .line_height(px(20.0))
            .font_weight(if selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(fg),
    )
    .children(selected.then(|| icon(IconName::Check, 15.0, Palette::ACCENT)))
    .into_element()
}

#[derive(Clone)]
pub struct ObjectCommand {
    pub id: String,
    pub label: String,
    pub icon: Option<IconName>,
    pub danger: bool,
    pub disabled: Reactive<bool>,
    pub run: Rc<dyn Fn()>,
}

/// A virtual cell can be reassigned to another item. Only close its menu
/// when the *identity* changes, never for telemetry or command readiness.
pub fn item_menu_state(key: impl Fn() -> Option<String> + 'static) -> Signal<bool> {
    let key = computed(key);
    let open = signal(false);
    effect(move || {
        key.with(|_| ());
        if open.get_untracked() {
            open.set(false);
        }
    });
    open
}

pub fn object_menu(
    id: Option<&str>,
    title: impl Into<String>,
    commands: Vec<ObjectCommand>,
    small_trigger: bool,
    open: Signal<bool>,
) -> AnyElement {
    let title_str = title.into();
    let ov = OverlayGuard::bind(move || open.get());
    let anchor = element_ref();
    let anchor_pop = anchor;
    let in_popover = use_wide_popover() || is_desktop();
    let row_h = control_menu_row();
    let trigger_size = if small_trigger { 28.0 } else { control_icon() };

    let mut trigger = button()
        .element_ref(&anchor)
        .accessibility_label(title_str.clone())
        .hit_slop(EdgeInsets::all(px(hit_slop(trigger_size))))
        .size(px(trigger_size))
        .items_center()
        .justify_center()
        .rounded(px(radius_control()))
        .border_curve(BorderCurve::Continuous)
        .focus_visible(focus_ring)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .style_when(move || open.get(), |s| s.bg(Palette::accent_fill()))
        .on_press(move || open.set(true))
        .child(icon(IconName::Ellipsis, 17.0, Palette::MUTED));

    if let Some(tid) = id {
        trigger = trigger.test_id(tid);
    }

    let cmds_rc = Rc::new(commands);
    let t_pop = title_str.clone();
    let popup = when(
        move || open.get(),
        move || {
            let cmds = cmds_rc.clone();
            if in_popover {
                let mut items = Vec::with_capacity(cmds.len());
                for cmd in cmds.iter() {
                    let c = cmd.clone();
                    let ov_press = ov.clone();
                    let fg = if c.danger {
                        Palette::DANGER
                    } else {
                        Palette::TEXT
                    };
                    let mut item = button()
                        .test_id(&c.id)
                        .accessibility_label(c.label.clone())
                        .disabled(c.disabled.clone())
                        .opacity(c.disabled.map(|off| if off { 0.45_f32 } else { 1.0 }))
                        .hover(|s| s.bg(Palette::hover()))
                        .active(|s| s.bg(Palette::SOFT))
                        .w_full()
                        .min_h(px(row_h))
                        .px(px(spacing::SM))
                        .rounded(px(control_menu_radius()))
                        .border_curve(BorderCurve::Continuous)
                        .flex_row()
                        .items_center()
                        .gap(px(spacing::SM))
                        .focus_visible(focus_ring)
                        .on_press(move || {
                            open.set(false);
                            ov_press.release_now();
                            (c.run)();
                        });
                    if let Some(ic) = c.icon {
                        item = item.child(icon(ic, 14.0, fg));
                    }
                    item = item.child(
                        text(c.label.clone())
                            .number_of_lines(1)
                            .text_size(px(font_note()))
                            .line_height(px(18.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(fg),
                    );
                    items.push(item.into_element());
                }

                let mut menu_box = view()
                    .min_w(px(164.0))
                    .max_w(px(260.0))
                    .p(px(4.0))
                    .gap(px(2.0))
                    .rounded(px(radius_lg()))
                    .border_curve(BorderCurve::Continuous)
                    .border_1()
                    .children(items);
                menu_box = apply_finish(menu_box, FinishKind::Menu);

                overlay()
                    .anchor(&anchor_pop)
                    .placement(Placement::Bottom)
                    .align(Align::End)
                    .offset(px(4.0))
                    .margin(px(spacing::SM))
                    .on_press_outside(move |_: &Point<Points>| open.set(false))
                    .on_cancel(move || open.set(false))
                    .child(menu_box)
                    .into_element()
            } else {
                let items: Vec<AnyElement> = cmds
                    .iter()
                    .map(|c| {
                        let c = c.clone();
                        let ov_press = ov.clone();
                        sheet_action_item(
                            Some(&c.id),
                            c.label.clone(),
                            c.icon,
                            c.danger,
                            false,
                            c.disabled,
                            move || {
                                open.set(false);
                                ov_press.release_now();
                                (c.run)();
                            },
                        )
                    })
                    .collect();
                bottom_sheet(t_pop.clone(), None, Rc::new(move || open.set(false)), items)
            }
        },
    );

    view().child(trigger).child(popup).into_element()
}

pub fn select_menu(
    id: Option<&str>,
    label: impl Into<String>,
    value: impl Fn() -> String + 'static,
    options: Vec<ChoiceOption>,
    disabled: bool,
    on_change: impl Fn(String) + 'static,
) -> AnyElement {
    let disabled = disabled || options.is_empty();
    let lbl = label.into();
    let open = signal(false);
    let _ov = OverlayGuard::bind(move || open.get());
    let anchor = element_ref();
    let anchor_pop = anchor;
    let in_popover = use_wide_popover() || is_desktop();
    let val_fn = Rc::new(value);
    let on_chg = Rc::new(on_change);
    let opts_rc = Rc::new(options);

    let opts_trig = opts_rc.clone();
    let vf_trig = val_fn.clone();
    let trig_label = dynamic(move || {
        let cur = vf_trig();
        let display = opts_trig
            .iter()
            .find(|o| o.value == cur)
            .map(|o| o.label.clone())
            .unwrap_or_else(|| {
                if cur.is_empty() {
                    try_use_app()
                        .map(|u| u.tr("请选择", "Choose an option"))
                        .unwrap_or_else(|| "Choose an option".to_owned())
                } else {
                    cur
                }
            });
        text(display)
            .flex_1()
            .min_w_0()
            .number_of_lines(1)
            .text_size(px(font_sm()))
            .line_height(px(20.0))
            .text_color(Palette::TEXT)
    });

    let mut trigger = button()
        .element_ref(&anchor)
        .accessibility_label(lbl.clone())
        .disabled(disabled)
        .hit_slop(EdgeInsets::all(px(hit_slop(control_select()))))
        .w_full()
        .min_h(px(control_select()))
        .px(px(spacing::MD))
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::FIELD_BORDER)
        .bg(Palette::FIELD)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(spacing::SM))
        .focus_visible(focus_ring)
        .on_press(move || open.set(true))
        .child(trig_label)
        .style_when(move || open.get(), |s| s.border_color(Palette::RING))
        .child(icon(IconName::ChevronDown, 15.0, Palette::MUTED));

    if !disabled {
        trigger = trigger
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT));
    } else {
        trigger = trigger.opacity(0.5);
    }
    if let Some(tid) = id {
        trigger = trigger.test_id(tid);
    }
    trigger = apply_finish(trigger, FinishKind::Field);

    let lbl_pop = lbl.clone();
    let popup = when(
        move || open.get(),
        move || {
            let cur = val_fn();
            if in_popover {
                let mut rows = Vec::with_capacity(opts_rc.len());
                for opt in opts_rc.iter() {
                    let ov = opt.value.clone();
                    let selected = cur == ov;
                    let cb = on_chg.clone();
                    let mut row = button()
                        .test_id(&format!("select-option-{}", opt.value))
                        .accessibility_label(opt.label.clone())
                        .disabled(opt.disabled)
                        .w_full()
                        .min_h(px(control_menu_row()))
                        .px(px(spacing::SM))
                        .rounded(px(control_menu_radius()))
                        .border_curve(BorderCurve::Continuous)
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(spacing::SM))
                        .focus_visible(focus_ring)
                        .on_press(move || {
                            open.set(false);
                            cb(ov.clone());
                        });
                    if selected {
                        row = row.bg(Palette::accent_fill());
                    } else if !opt.disabled {
                        row = row
                            .hover(|s| s.bg(Palette::hover()))
                            .active(|s| s.bg(Palette::SOFT));
                    }
                    row = row
                        .child(
                            text(opt.label.clone())
                                .number_of_lines(1)
                                .flex_1()
                                .min_w_0()
                                .text_size(px(font_note()))
                                .line_height(px(18.0))
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if selected {
                                    Palette::ACCENT
                                } else {
                                    Palette::TEXT
                                }),
                        )
                        .children(selected.then(|| icon(IconName::Check, 14.0, Palette::ACCENT)));
                    rows.push(row.into_element());
                }

                let mut menu_box = view()
                    .test_id("select-popover")
                    .min_w(px(180.0))
                    .max_w(px(320.0))
                    .max_h(px(280.0))
                    .p(px(4.0))
                    .rounded(px(radius_lg()))
                    .border_curve(BorderCurve::Continuous)
                    .border_1()
                    .child(scroll().child(view().gap(px(2.0)).children(rows)));
                menu_box = apply_finish(menu_box, FinishKind::Menu);

                overlay()
                    .anchor(&anchor_pop)
                    .placement(Placement::Bottom)
                    .align(Align::Start)
                    .offset(px(4.0))
                    .margin(px(spacing::SM))
                    .on_press_outside(move |_: &Point<Points>| open.set(false))
                    .on_cancel(move || open.set(false))
                    .child(menu_box)
                    .into_element()
            } else {
                let rows: Vec<AnyElement> = opts_rc
                    .iter()
                    .map(|opt| {
                        let ov = opt.value.clone();
                        let cb = on_chg.clone();
                        let selected = cur == ov;
                        sheet_action_item(
                            Some(&format!("select-option-{}", opt.value)),
                            opt.label.clone(),
                            None,
                            false,
                            selected,
                            opt.disabled,
                            move || {
                                open.set(false);
                                cb(ov.clone());
                            },
                        )
                    })
                    .collect();
                bottom_sheet(
                    lbl_pop.clone(),
                    None,
                    Rc::new(move || open.set(false)),
                    rows,
                )
            }
        },
    );

    let mut col = view().w_full().min_w_0().gap(px(spacing::XS));
    if !lbl.is_empty() {
        col = col.child(
            text(lbl)
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::TEXT),
        );
    }
    col.child(trigger).child(popup).into_element()
}

pub fn compact_picker(
    id: Option<&str>,
    label: impl Into<String>,
    value: impl Fn() -> String + 'static,
    options: Vec<ChoiceOption>,
    on_change: impl Fn(String) + 'static,
) -> AnyElement {
    let lbl = label.into();
    let open = signal(false);
    let _ov = OverlayGuard::bind(move || open.get());
    let anchor = element_ref();
    let anchor_pop = anchor;
    let in_popover = use_wide_popover() || is_desktop();
    let val_fn = Rc::new(value);
    let on_chg = Rc::new(on_change);
    let opts_rc = Rc::new(options);
    let h = control_compact();

    let opts_trig = opts_rc.clone();
    let vf_trig = val_fn.clone();
    let mut trigger = button()
        .element_ref(&anchor)
        .accessibility_label(lbl.clone())
        .hit_slop(EdgeInsets::all(px(hit_slop(h))))
        .min_h(px(h))
        .px(px(spacing::SM))
        .rounded(px(radius_md()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .focus_visible(focus_ring)
        .hover(|s| s.bg(Palette::RAISED_HOVER))
        .active(|s| s.bg(Palette::RAISED_PRESSED))
        .on_press(move || open.set(true))
        .child(dynamic(move || {
            let cur = vf_trig();
            let display = opts_trig
                .iter()
                .find(|o| o.value == cur)
                .map(|o| o.label.clone())
                .unwrap_or(cur);
            text(display)
                .number_of_lines(1)
                .text_size(px(font_note()))
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(Palette::TEXT)
        }))
        .child(icon(IconName::ChevronDown, 13.0, Palette::MUTED));
    trigger = apply_finish(trigger, FinishKind::Raised).style_when(
        move || open.get(),
        |s| s.border_color(Palette::RING).bg(Palette::SELECTED_CONTROL),
    );
    if let Some(tid) = id {
        trigger = trigger.test_id(tid);
    }

    let id_prefix = id.map(ToOwned::to_owned);
    let lbl_pop = lbl.clone();
    let popup = when(
        move || open.get(),
        move || {
            let cur = val_fn();
            if in_popover {
                let rows: Vec<AnyElement> = opts_rc
                    .iter()
                    .map(|opt| {
                        let ov = opt.value.clone();
                        let cb = on_chg.clone();
                        let selected = cur == ov;
                        let tid = id_prefix
                            .as_ref()
                            .map(|p| format!("{p}-option-{}", opt.value));
                        let mut row = button()
                            .accessibility_label(opt.label.clone())
                            .w_full()
                            .min_h(px(control_menu_row()))
                            .px(px(spacing::SM))
                            .rounded(px(control_menu_radius()))
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(spacing::SM))
                            .on_press(move || {
                                open.set(false);
                                cb(ov.clone());
                            });
                        if selected {
                            row = row.bg(Palette::accent_fill());
                        } else {
                            row = row.hover(|s| s.bg(Palette::hover()));
                        }
                        if let Some(ref t) = tid {
                            row = row.test_id(t);
                        }
                        row.child(
                            text(opt.label.clone())
                                .text_size(px(font_note()))
                                .text_color(if selected {
                                    Palette::ACCENT
                                } else {
                                    Palette::TEXT
                                }),
                        )
                        .children(selected.then(|| icon(IconName::Check, 14.0, Palette::ACCENT)))
                        .into_element()
                    })
                    .collect();

                let mut menu_box = view()
                    .min_w(px(140.0))
                    .max_w(px(260.0))
                    .p(px(4.0))
                    .gap(px(2.0))
                    .rounded(px(radius_lg()))
                    .border_curve(BorderCurve::Continuous)
                    .border_1()
                    .children(rows);
                menu_box = apply_finish(menu_box, FinishKind::Menu);

                overlay()
                    .anchor(&anchor_pop)
                    .placement(Placement::Bottom)
                    .align(Align::End)
                    .offset(px(4.0))
                    .margin(px(spacing::SM))
                    .on_press_outside(move |_: &Point<Points>| open.set(false))
                    .on_cancel(move || open.set(false))
                    .child(menu_box)
                    .into_element()
            } else {
                let rows: Vec<AnyElement> = opts_rc
                    .iter()
                    .map(|opt| {
                        let ov = opt.value.clone();
                        let cb = on_chg.clone();
                        let selected = cur == ov;
                        let tid = id_prefix
                            .as_ref()
                            .map(|p| format!("{p}-option-{}", opt.value));
                        sheet_action_item(
                            tid.as_deref(),
                            opt.label.clone(),
                            None,
                            false,
                            selected,
                            opt.disabled,
                            move || {
                                open.set(false);
                                cb(ov.clone());
                            },
                        )
                    })
                    .collect();
                bottom_sheet(
                    lbl_pop.clone(),
                    None,
                    Rc::new(move || open.set(false)),
                    rows,
                )
            }
        },
    );

    view().child(trigger).child(popup).into_element()
}
