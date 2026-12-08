use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_core::prelude::*;

use super::icons::{IconName, icon};
use super::surface::{FinishKind, apply_finish, focus_ring};
use super::tokens::{Palette, pointer, radius_card, spacing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationTone {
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
        Self::with_timings(Duration::from_millis(2200), Duration::from_millis(260))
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
        let live: Vec<&Notification> = items.iter().filter(|i| !i.leaving).collect();
        let visible_cap = if expanded {
            live.len()
        } else {
            live.len().min(3)
        };
        let visible: Vec<Notification> = live.into_iter().take(visible_cap).cloned().collect();
        let mut painted_prev = c_entries.inner.painted.borrow().clone();
        let leaving: Vec<Notification> = items
            .iter()
            .filter(|i| i.leaving && painted_prev.contains(&i.id))
            .cloned()
            .collect();
        painted_prev.clear();
        for it in &visible {
            painted_prev.insert(it.id);
        }
        for it in &leaving {
            painted_prev.insert(it.id);
        }
        *c_entries.inner.painted.borrow_mut() = painted_prev;

        let mut out = Vec::with_capacity(visible.len() + leaving.len());
        for (idx, it) in visible.into_iter().enumerate() {
            out.push(VisibleToast {
                item: it,
                index: idx,
            });
        }
        for it in leaving {
            out.push(VisibleToast { item: it, index: 0 });
        }
        out
    });

    when(
        move || active.get() && !entries.get().is_empty(),
        move || {
            let insets = safe_area();
            let wide = is_desktop() || window().width.0 >= 768.0;
            let top_pad = (if wide || modal {
                spacing::SM
            } else {
                spacing::XS
            }) + insets.top.0;
            let left_pad = spacing::LG + insets.left.0;
            let right_pad = spacing::LG + insets.right.0;
            let list_now = entries.get();
            let expanded_now = center.expanded().get();
            let deck_h = if expanded_now {
                (list_now.len() as f32) * 72.0
            } else {
                88.0
            };
            let max_w = if wide { 380.0 } else { 360.0 };

            let c_cards = center.clone();
            let d_lbl = dismiss_lbl.clone();
            let cards = each(
                entries,
                |e| e.item.id,
                move |entry_sig, _| {
                    let e = entry_sig.get();
                    toast_card(c_cards.clone(), e.item, e.index, &d_lbl)
                },
            );

            view()
                .test_id("sonner-viewport")
                .pointer_events(PointerEvents::BoxNone)
                .absolute()
                .top(px(top_pad))
                .left(px(left_pad))
                .right(px(right_pad))
                .items_center()
                .z_index(10000)
                .child(
                    view()
                        .pointer_events(PointerEvents::BoxNone)
                        .w_full()
                        .max_w(px(max_w))
                        .h(px(deck_h))
                        .child(cards),
                )
        },
    )
    .into_element()
}

fn toast_card(
    center: NotificationCenter,
    item: Notification,
    index: usize,
    dismiss_label: &str,
) -> AnyElement {
    let front = index == 0 || center.expanded().get();
    let offset_y = (index as f32) * if center.expanded().get() { 72.0 } else { 12.0 };
    let border_col = match item.tone {
        NotificationTone::Danger => Palette::DANGER,
        NotificationTone::Warning => Palette::WARNING,
        NotificationTone::Info => Palette::BORDER,
    };
    let icon_name = match item.tone {
        NotificationTone::Danger | NotificationTone::Warning => IconName::TriangleAlert,
        NotificationTone::Info => IconName::Info,
    };
    let icon_col = match item.tone {
        NotificationTone::Danger => Palette::DANGER,
        NotificationTone::Warning => Palette::WARNING,
        NotificationTone::Info => Palette::ACCENT,
    };
    let z = if item.leaving {
        200
    } else {
        100 - (index as i32)
    };
    let id = item.id;

    let mut card_view = view()
        .test_id(&format!("toast-{id}"))
        .role(AccessibilityRole::Alert)
        .label(item.message.clone())
        .pointer_events(if front && !item.leaving {
            PointerEvents::Auto
        } else {
            PointerEvents::None
        })
        .absolute()
        .top(px(offset_y))
        .left(percentage(if center.expanded().get() {
            0.0
        } else {
            (index as f32) * 2.5
        }))
        .w(percentage(if center.expanded().get() {
            100.0
        } else {
            100.0 - (index as f32) * 5.0
        }))
        .min_h(px(if is_desktop() { 36.0 } else { 44.0 }))
        .py(px(if is_desktop() { 5.0 } else { 6.0 }))
        .pl(px(12.0))
        .pr(px(6.0))
        .border_1()
        .border_color(border_col)
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .flex_row()
        .items_center()
        .z_index(z)
        .opacity(if item.leaving { 0.0 } else { 1.0 });

    card_view = apply_finish(card_view, FinishKind::Overlay);

    if front {
        let btn_sz = if is_desktop() { 28.0 } else { 32.0 };
        let c_btn = center.clone();
        let dismiss_btn = view()
            .test_id(&format!("dismiss-toast-{id}"))
            .role(AccessibilityRole::Button)
            .label(dismiss_label.to_owned())
            .focus_visible(focus_ring)
            .hover(|s| s.bg(Palette::SOFT))
            .active(|s| s.bg(Palette::SOFT))
            .hit_slop(EdgeInsets::all(px(if pointer() { 0.0 } else { 6.0 })))
            .w(px(btn_sz))
            .h(px(btn_sz))
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .border_curve(BorderCurve::Continuous)
            .on_press(move || c_btn.dismiss(id))
            .child(icon(IconName::X, 15.0, Palette::MUTED));

        card_view = card_view
            .child(
                view()
                    .w(px(24.0))
                    .h(px(32.0))
                    .justify_center()
                    .child(icon(icon_name, 16.0, icon_col)),
            )
            .child(
                text(item.message)
                    .number_of_lines(2)
                    .flex_1()
                    .text_size(px(13.0))
                    .line_height(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Palette::TEXT),
            )
            .child(dismiss_btn);
    }

    card_view.into_element()
}
