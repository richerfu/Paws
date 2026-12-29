use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_core::prelude::*;

use super::icons::{IconName, icon};
use super::surface::{FinishKind, apply_finish, focus_ring};
use super::tokens::{Palette, spacing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationTone {
    Success,
    Info,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub message: String,
    pub tone: NotificationTone,
    pub created: Instant,
    pub leaving: bool,
}

struct NotificationCenterInner {
    pub items: Signal<Vec<Notification>>,
    pub expanded: Signal<bool>,
    pub layers: Signal<Vec<u64>>,
    next_id: Cell<u64>,
    next_layer: Cell<u64>,
    timers: RefCell<HashMap<u64, Spawned<()>>>,
    painted: RefCell<BTreeSet<u64>>,
    owner: Owner,
    duration: Duration,
    exit: Duration,
}

#[derive(Clone)]
pub struct NotificationCenter {
    inner: Rc<NotificationCenterInner>,
}

impl NotificationCenter {
    pub fn new() -> Self {
        Self::with_timings(Duration::from_millis(2400), Duration::from_millis(220))
    }

    pub fn with_timings(duration: Duration, exit: Duration) -> Self {
        Self {
            inner: Rc::new(NotificationCenterInner {
                items: signal(Vec::new()),
                expanded: signal(false),
                layers: signal(Vec::new()),
                next_id: Cell::new(0),
                next_layer: Cell::new(0),
                timers: RefCell::new(HashMap::new()),
                painted: RefCell::new(BTreeSet::new()),
                owner: Owner::current(),
                duration,
                exit,
            }),
        }
    }

    pub fn items(&self) -> Signal<Vec<Notification>> {
        self.inner.items
    }

    pub fn expanded(&self) -> Signal<bool> {
        self.inner.expanded
    }

    pub fn layers(&self) -> Signal<Vec<u64>> {
        self.inner.layers
    }

    pub fn publish(&self, message: impl Into<String>, tone: NotificationTone) -> u64 {
        let id = self.inner.next_id.get() + 1;
        self.inner.next_id.set(id);
        let msg = message.into();

        self.inner.items.update(|list| {
            if list.len() >= 32 {
                let oldest = list.remove(0);
                if let Some(t) = self.inner.timers.borrow_mut().remove(&oldest.id) {
                    t.cancel();
                }
            }
            list.push(Notification {
                id,
                message: msg,
                tone,
                created: Instant::now(),
                leaving: false,
            });
        });

        if self.inner.owner.is_live() {
            let center = self.clone();
            let handle = self.inner.owner.run(|| {
                set_timeout(self.inner.duration, move || {
                    center.dismiss(id);
                })
            });
            if let Some(prev) = self.inner.timers.borrow_mut().insert(id, handle) {
                prev.cancel();
            }
        }
        id
    }

    pub fn dismiss(&self, id: u64) {
        let has_live = self
            .inner
            .items
            .with_untracked(|list| list.iter().any(|it| it.id == id && !it.leaving));
        if !has_live {
            return;
        }
        if let Some(prev) = self.inner.timers.borrow_mut().remove(&id) {
            prev.cancel();
        }
        self.inner.items.update(|list| {
            for item in list.iter_mut() {
                if item.id == id {
                    item.leaving = true;
                }
            }
        });
        if self.inner.owner.is_live() {
            let center = self.clone();
            let handle = self.inner.owner.run(|| {
                set_timeout(self.inner.exit, move || {
                    center.remove(id);
                })
            });
            self.inner.timers.borrow_mut().insert(id, handle);
        }
    }

    pub fn remove(&self, id: u64) {
        if let Some(prev) = self.inner.timers.borrow_mut().remove(&id) {
            prev.cancel();
        }
        self.inner.items.update(|list| {
            list.retain(|it| it.id != id);
            if list.len() <= 1 {
                self.inner.expanded.set(false);
            }
        });
    }

    pub fn open_layer(&self) -> u64 {
        let id = self.inner.next_layer.get() + 1;
        self.inner.next_layer.set(id);
        self.inner.layers.update(|list| list.push(id));
        id
    }

    pub fn close_layer(&self, id: u64) {
        self.inner.layers.update(|list| list.retain(|l| *l != id));
    }

    pub fn dispose(&self) {
        let drained: HashMap<u64, Spawned<()>> =
            std::mem::take(&mut *self.inner.timers.borrow_mut());
        for (_, h) in drained {
            h.cancel();
        }
        self.inner.items.set(Vec::new());
    }
}

impl Default for NotificationCenter {
    fn default() -> Self {
        Self::new()
    }
}

pub fn provide_notifications(center: NotificationCenter) {
    provide_context(center);
}

pub fn use_notifications() -> Option<NotificationCenter> {
    use_context::<NotificationCenter>()
}

pub fn use_notification_layer() -> u64 {
    let Some(center) = use_notifications() else {
        return 0;
    };
    let id = center.open_layer();
    cleanup(move || center.close_layer(id));
    id
}

#[derive(Debug, Clone, PartialEq)]
struct VisibleToast {
    item: Notification,
    index: usize,
}

pub fn notification_viewport(owner: u64, modal: bool, dismiss_label: &str) -> AnyElement {
    let Some(center) = use_notifications() else {
        return view().into_element();
    };
    let dismiss_lbl = if dismiss_label.is_empty() {
        "Dismiss notification".to_owned()
    } else {
        dismiss_label.to_owned()
    };

    let c_active = center.clone();
    let active = computed(move || {
        let layers = c_active.layers().get();
        layers.last().copied().unwrap_or(0) == owner
    });

    let c_entries = center.clone();
    let entries = computed(move || {
        let mut items = c_entries.items().get();
        items.reverse();
        let expanded = c_entries.expanded().get();
        let cap = if expanded {
            usize::MAX
        } else if is_desktop() {
            3
        } else {
            2
        };
        let painted_prev = c_entries.inner.painted.borrow().clone();
        let mut next_painted = BTreeSet::new();
        let mut live_seen = 0usize;
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            if !it.leaving {
                if live_seen < cap {
                    next_painted.insert(it.id);
                    out.push(VisibleToast {
                        item: it,
                        index: live_seen,
                    });
                    live_seen += 1;
                }
            } else if painted_prev.contains(&it.id) {
                next_painted.insert(it.id);
                out.push(VisibleToast { item: it, index: 0 });
            }
        }
        *c_entries.inner.painted.borrow_mut() = next_painted;
        out
    });

    when(
        move || active.get() && !entries.get().is_empty(),
        move || {
            let desktop_or_modal = is_desktop() || modal;
            let c_cards = center.clone();
            let d_lbl = dismiss_lbl.clone();
            let cards = each(
                entries,
                |e| e.item.id,
                move |entry_sig, _| toast_card(c_cards.clone(), entry_sig, &d_lbl),
            );

            view()
                .test_id("sonner-viewport")
                .pointer_events(PointerEvents::BoxNone)
                .absolute()
                .top(move || px(safe_area().top.0 + if desktop_or_modal { 12.0 } else { 10.0 }))
                .left(move || px(spacing::LG + safe_area().left.0))
                .right(move || px(spacing::LG + safe_area().right.0))
                .items_center()
                .z_index(10000)
                .child(
                    view()
                        .pointer_events(PointerEvents::BoxNone)
                        .items_center()
                        .gap(px(8.0))
                        .child(cards),
                )
        },
    )
    .into_element()
}

fn toast_card(
    center: NotificationCenter,
    entry_sig: ReadSignal<VisibleToast>,
    dismiss_label: &str,
) -> AnyElement {
    let initial = entry_sig.get_untracked().item;
    let id = initial.id;
    let tone = initial.tone;
    let msg = initial.message;
    let desktop = is_desktop();

    let (badge_bg, icon_name, icon_col) = match tone {
        NotificationTone::Success => (Palette::accent_fill(), IconName::Check, Palette::ACCENT),
        NotificationTone::Info => (Palette::info_fill(), IconName::Info, Palette::INFO),
        NotificationTone::Warning => (
            Palette::warning_fill(),
            IconName::TriangleAlert,
            Palette::WARNING,
        ),
        NotificationTone::Danger => (
            Palette::danger_fill(),
            IconName::TriangleAlert,
            Palette::DANGER,
        ),
    };

    let entered = signal(reduce_motion());
    if !reduce_motion() {
        let h = set_timeout(Duration::ZERO, move || {
            entered.set(true);
        });
        cleanup(move || h.cancel());
    }

    let surface_bg = AdaptiveColor::rgb(0xffffff, 0x252830);
    let hairline_border = AdaptiveColor::new(rgba(0x10131914), rgba(0xffffff1c));

    let badge = view()
        .w(px(22.0))
        .h(px(22.0))
        .flex_shrink_0()
        .rounded_full()
        .bg(badge_bg)
        .items_center()
        .justify_center()
        .child(icon(icon_name, 13.5, icon_col));

    let msg_text = text(msg.clone())
        .flex_shrink(1.0)
        .min_w_0()
        .number_of_lines(2)
        .text_size(px(if desktop { 13.0 } else { 13.5 }))
        .line_height(px(18.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(Palette::TEXT);

    let mut card_view = view()
        .test_id(&format!("toast-{id}"))
        .role(AccessibilityRole::Alert)
        .label(msg)
        .pointer_events(move || {
            if entry_sig.with(|e| e.item.leaving) {
                PointerEvents::None
            } else {
                PointerEvents::Auto
            }
        })
        .max_w(move || {
            let sa = safe_area();
            let usable = window().width.0 - sa.left.0 - sa.right.0 - 32.0;
            px(if desktop {
                380.0_f32.min(usable.max(200.0))
            } else {
                usable.clamp(200.0, 340.0)
            })
        })
        .min_h(px(if desktop { 36.0 } else { 38.0 }))
        .px(px(14.0))
        .py(px(8.5))
        .gap(px(9.0))
        .flex_row()
        .items_center()
        .rounded(px(if desktop { 12.0 } else { 20.0 }))
        .border_curve(BorderCurve::Continuous)
        .bg(surface_bg)
        .border_1()
        .border_color(hairline_border)
        .transition_all()
        .duration(move || if reduce_motion() { 0.0_f32 } else { 180.0_f32 })
        .opacity(move || {
            if !entered.get() || entry_sig.with(|e| e.item.leaving) {
                0.0_f32
            } else {
                1.0_f32
            }
        })
        .translate_y(move || {
            px(if !entered.get() {
                -6.0
            } else if entry_sig.with(|e| e.item.leaving) {
                -8.0
            } else {
                0.0
            })
        })
        .child(badge)
        .child(msg_text);

    card_view = apply_finish(card_view, FinishKind::Toast);

    if desktop {
        let c_btn = center;
        let dismiss_btn = view()
            .test_id(&format!("dismiss-toast-{id}"))
            .role(AccessibilityRole::Button)
            .label(dismiss_label.to_owned())
            .focus_visible(focus_ring)
            .hover(|s| s.bg(Palette::SOFT))
            .active(|s| s.bg(Palette::SOFT))
            .w(px(22.0))
            .h(px(22.0))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_curve(BorderCurve::Continuous)
            .on_press(move || c_btn.dismiss(id))
            .child(icon(IconName::X, 13.0, Palette::MUTED));
        card_view = card_view.child(dismiss_btn);
    } else {
        let c_tap = center;
        card_view = card_view
            .active(|s| s.opacity(0.86))
            .on_press(move || c_tap.dismiss(id));
    }

    card_view.into_element()
}
