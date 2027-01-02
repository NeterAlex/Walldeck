use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::animation::EffectTransition;
use gpui_kit::base::{
    Button as BaseButton, Toast, ToastManager, ToastMotion, ToastOptions, ToastStack,
    ToastStackState, ToastTransitionStatus,
};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::{
    Anchor, AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px, transparent_black,
};

use crate::theme::FluentTokens;
use crate::views::primitives::{
    FONT_CAPTION_PX, MOTION_TOAST_ENTER, MOTION_TOAST_EXIT, RADIUS_SM_PX, TOAST_AUTOHIDE_DELAY,
    TOAST_UNDO_AUTOHIDE_DELAY, focus_ring_visible, popover_card, rem_px, rem_scale,
};

use super::{MainWindow, ui_tooltip};

const TOAST_MAX_VISIBLE: usize = 4;
const TOAST_TRANSITION_INTERVAL: Duration = Duration::from_millis(50);
const TOAST_IDLE_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Success,
    Info,
    Progress,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ToastUndo {
    Blacklist { key: String },
    ClearBlacklist { keys: Rc<[String]> },
    RemoveFolder { path: PathBuf },
}

#[derive(Debug, Clone)]
pub(super) struct ToastItem {
    kind: ToastKind,
    text: SharedString,
    autohide: bool,
    action: Option<ToastUndo>,
    toast_id: SharedString,
    close_id: SharedString,
    action_id: SharedString,
    enter_id: SharedString,
    exit_id: SharedString,
}

fn toast_motion(scale: f32) -> ToastMotion {
    ToastMotion {
        duration: MOTION_TOAST_ENTER,
        exit_duration: MOTION_TOAST_EXIT,
        collapsed_peek: px(12.0 * scale),
        expanded_gap: px(10.0 * scale),
        collapsed_scale_step: 0.04,
        collapsed_visible: 3,
    }
}

pub(super) fn new_toast_manager() -> ToastManager<SharedString, ToastItem> {
    ToastManager::new(toast_motion(1.0))
}

impl MainWindow {
    pub(super) fn push_toast(
        &mut self,
        kind: ToastKind,
        text: impl Into<SharedString>,
        key: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.push_toast_with_action(kind, text, key, None, cx);
    }

    pub(super) fn push_toast_with_action(
        &mut self,
        kind: ToastKind,
        text: impl Into<SharedString>,
        key: Option<&str>,
        action: Option<ToastUndo>,
        cx: &mut Context<Self>,
    ) {
        let seq = self.toast.seq.wrapping_add(1);
        self.toast.seq = seq;
        let id = match key {
            Some(k) => SharedString::from(k.to_string()),
            None => SharedString::from(format!("auto-{seq}")),
        };
        let toast_id = SharedString::from(format!("toast-{id}"));
        let close_id = SharedString::from(format!("toast-close-{id}"));
        let action_id = SharedString::from(format!("toast-action-{id}"));
        let enter_id = SharedString::from(format!("toast-enter-{id}-{seq}"));
        let exit_id = SharedString::from(format!("toast-exit-{id}-{seq}"));
        let autohide = !matches!(kind, ToastKind::Progress);
        let delay = if action.is_some() {
            TOAST_UNDO_AUTOHIDE_DELAY
        } else {
            TOAST_AUTOHIDE_DELAY
        };
        let options = ToastOptions {
            timeout: autohide.then_some(delay),
        };
        let now = cx.background_executor().now();
        self.toast.items.push(
            id,
            ToastItem {
                kind,
                text: text.into(),
                autohide,
                action,
                toast_id,
                close_id,
                action_id,
                enter_id,
                exit_id,
            },
            options,
            now,
        );
        self.ensure_toast_clock(cx);
    }

    pub(super) fn dismiss_toast(&mut self, key: &str, cx: &mut Context<Self>) {
        let id = SharedString::from(key.to_string());
        if self
            .toast
            .items
            .dismiss(&id, cx.background_executor().now())
        {
            self.ensure_toast_clock(cx);
        }
    }

    fn next_toast_tick(&self) -> Option<Duration> {
        let mut has_countdown = false;
        for (_, item, status) in self.toast.items.iter() {
            match status {
                ToastTransitionStatus::Starting | ToastTransitionStatus::Ending => {
                    return Some(TOAST_TRANSITION_INTERVAL);
                }
                ToastTransitionStatus::Present if item.autohide => {
                    has_countdown = true;
                }
                ToastTransitionStatus::Present => {}
            }
        }
        has_countdown.then_some(TOAST_IDLE_INTERVAL)
    }

    fn advance_toasts(&mut self, cx: &mut Context<Self>) -> Option<Duration> {
        let now = cx.background_executor().now();
        let paused = self.toast.stack_state.is_expanded();
        let changes = self.toast.items.advance(now, paused);
        if self.toast.items.is_empty() {
            // Reset transient hover/focus state once ToastStack unmounts so the next
            // toast never spawns expanded with its auto-hide countdown stuck paused.
            self.toast.stack_state = ToastStackState::default();
        }
        if changes.changed {
            cx.notify();
        }
        let next_tick = self.next_toast_tick();
        self.toast.clock_interval = next_tick;
        if next_tick.is_none() {
            self.toast.clock_task = None;
        }
        next_tick
    }

    fn ensure_toast_clock(&mut self, cx: &mut Context<Self>) {
        let Some(initial_tick) = self.next_toast_tick() else {
            return;
        };
        if self
            .toast
            .clock_interval
            .is_some_and(|cur| cur <= initial_tick)
        {
            return;
        }
        self.toast.clock_interval = Some(initial_tick);
        let mut sleep_dur = initial_tick;
        // Uses 50ms ticks only during enter/exit transitions and backs off to 250ms while idle.
        self.toast.clock_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(sleep_dur).await;
                let next = this.update(cx, |view, cx| view.advance_toasts(cx));
                match next {
                    Ok(Some(dur)) => sleep_dur = dur,
                    _ => break,
                }
            }
        }));
    }

    pub(super) fn render_toasts(
        &self,
        window: &Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.toast.items.is_empty() {
            return None;
        }
        let scale = rem_scale(window);
        let success_color = cx.theme().success;
        let info_color = cx.theme().info;

        let mut stack = ToastStack::new("toast-stack", self.toast.stack_state.clone())
            .placement(Anchor::BottomRight)
            .motion(toast_motion(scale))
            .focus_handle(self.toast.focus.clone())
            .absolute()
            .bottom(rem_px(16.0))
            .right(rem_px(16.0))
            .w(rem_px(320.0));

        for (id, item, status) in self.toast.items.visible(TOAST_MAX_VISIBLE) {
            let icon = match item.kind {
                ToastKind::Success => Icon::default()
                    .path("icons/check.svg")
                    .small()
                    .text_color(success_color)
                    .into_any_element(),
                ToastKind::Info => Icon::new(IconName::Info)
                    .small()
                    .text_color(info_color)
                    .into_any_element(),
                ToastKind::Progress => Spinner::new().xsmall().color(info_color).into_any_element(),
            };

            let id_for_close = id.clone();
            let id_for_mid = id.clone();
            let close_btn = focus_ring_visible(
                BaseButton::new(item.close_id.clone())
                    .accessibility_label("关闭通知")
                    .tooltip(ui_tooltip("关闭通知"))
                    .flex_none()
                    .size(rem_px(26.0))
                    .rounded(rem_px(RADIUS_SM_PX))
                    .border_1()
                    .border_color(transparent_black())
                    .hover(|style| style.bg(tokens.hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.dismiss_toast(&id_for_close, cx);
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::Close).xsmall().text_color(tokens.muted)),
                tokens.ring,
            );

            let mut card = popover_card(tokens)
                .relative()
                .w_full()
                .overflow_hidden()
                .px(rem_px(12.0))
                .py(rem_px(10.0))
                .occlude()
                .flex()
                .flex_row()
                .items_center()
                .gap(rem_px(8.0))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .text_color(tokens.text)
                        .child(item.text.clone()),
                );

            if let Some(action) = item.action.clone() {
                let aria_label = match &action {
                    ToastUndo::Blacklist { .. } => "撤销拉黑",
                    ToastUndo::ClearBlacklist { .. } => "撤销清空黑名单",
                    ToastUndo::RemoveFolder { .. } => "撤销移除目录",
                };
                card = card.child(focus_ring_visible(
                    BaseButton::new(item.action_id.clone())
                        .accessibility_label(aria_label)
                        .flex_none()
                        .h(rem_px(24.0))
                        .px(rem_px(8.0))
                        .rounded(rem_px(RADIUS_SM_PX))
                        .bg(tokens.segment_track)
                        .border_1()
                        .border_color(tokens.control_border)
                        .hover(|style| style.bg(tokens.hover))
                        .text_size(rem_px(FONT_CAPTION_PX))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            match &action {
                                ToastUndo::Blacklist { key } => {
                                    // Replaces the keyed "blacklist" toast with the restored confirmation.
                                    this.remove_blacklist_key(key, cx);
                                }
                                ToastUndo::ClearBlacklist { keys } => {
                                    this.restore_blacklist_keys(keys, cx);
                                }
                                ToastUndo::RemoveFolder { path } => {
                                    this.undo_remove_local_folder(path.clone(), cx);
                                }
                            }
                        }))
                        .child("撤销"),
                    tokens.ring,
                ));
            }
            card = card.child(close_btn);

            let animated_card = if status == ToastTransitionStatus::Ending {
                EffectTransition::new(MOTION_TOAST_EXIT)
                    .fade(1.0, 0.0)
                    .slide_y(px(0.0), px(8.0 * scale))
                    .apply(card, item.exit_id.clone())
            } else {
                EffectTransition::new(MOTION_TOAST_ENTER)
                    .fade(0.15, 1.0)
                    .slide_y(px(8.0 * scale), px(0.0))
                    .apply(card, item.enter_id.clone())
            };

            let toast_el = Toast::new(item.toast_id.clone())
                .transition_status(status)
                .aria_label(item.text.clone())
                .w_full()
                .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.is_middle_click() {
                        this.dismiss_toast(&id_for_mid, cx);
                        cx.notify();
                    }
                }))
                .child(animated_card);

            stack = stack.item(id.clone(), toast_el);
        }

        Some(stack.into_any_element())
    }
}
