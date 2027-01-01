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
    MOTION_TOAST_ENTER, MOTION_TOAST_EXIT, TOAST_AUTOHIDE_DELAY, TOAST_UNDO_AUTOHIDE_DELAY,
    focus_ring_visible, popover_card, rem_px, rem_scale,
};

use super::{MainWindow, ui_tooltip};

const TOAST_MAX_VISIBLE: usize = 4;
const TOAST_ADVANCE_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToastKind {
    Success,
    Info,
    Progress,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ToastAction {
    UndoBlacklist { key: String },
}

#[derive(Debug, Clone)]
pub(super) struct ToastItem {
    kind: ToastKind,
    text: SharedString,
    seq: u64,
    autohide: bool,
    action: Option<ToastAction>,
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
        text: impl Into<String>,
        key: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.push_toast_with_action(kind, text, key, None, cx);
    }

    pub(super) fn push_toast_with_action(
        &mut self,
        kind: ToastKind,
        text: impl Into<String>,
        key: Option<&str>,
        action: Option<ToastAction>,
        cx: &mut Context<Self>,
    ) {
        let seq = self.toast_seq.wrapping_add(1);
        self.toast_seq = seq;
        let id = match key {
            Some(k) => SharedString::from(k.to_string()),
            None => SharedString::from(format!("auto-{seq}")),
        };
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
        self.toasts.push(
            id,
            ToastItem {
                kind,
                text: text.into().into(),
                seq,
                autohide,
                action,
            },
            options,
            now,
        );
        self.ensure_toast_clock(cx);
    }

    pub(super) fn dismiss_toast(&mut self, key: &str, cx: &mut Context<Self>) {
        let id = SharedString::from(key.to_string());
        if self.toasts.dismiss(&id, cx.background_executor().now()) {
            self.ensure_toast_clock(cx);
        }
    }

    fn needs_toast_clock(&self) -> bool {
        self.toasts.iter().any(|(_, item, status)| match status {
            ToastTransitionStatus::Present => item.autohide,
            ToastTransitionStatus::Starting | ToastTransitionStatus::Ending => true,
        })
    }

    fn advance_toasts(&mut self, cx: &mut Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let paused = self.toast_stack_state.is_expanded();
        let changes = self.toasts.advance(now, paused);
        if self.toasts.is_empty() {
            // Reset transient hover/focus state once ToastStack unmounts so the next
            // toast never spawns expanded with its auto-hide countdown stuck paused.
            self.toast_stack_state = ToastStackState::default();
        }
        if changes.changed {
            cx.notify();
        }
        let running = self.needs_toast_clock();
        self.toast_clock_running = running;
        running
    }

    fn ensure_toast_clock(&mut self, cx: &mut Context<Self>) {
        if self.toast_clock_running || !self.needs_toast_clock() {
            return;
        }
        self.toast_clock_running = true;
        // Detached loop ends itself as soon as no toast is transitioning or counting down.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TOAST_ADVANCE_INTERVAL).await;
                let running = this.update(cx, |view, cx| view.advance_toasts(cx));
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn render_toasts(
        &self,
        window: &Window,
        tokens: FluentTokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.toasts.is_empty() {
            return None;
        }
        let scale = rem_scale(window);
        let success_color = cx.theme().success;
        let info_color = cx.theme().info;

        let mut stack = ToastStack::new("toast-stack", self.toast_stack_state.clone())
            .placement(Anchor::BottomRight)
            .motion(toast_motion(scale))
            .focus_handle(self.toast_focus.clone())
            .absolute()
            .bottom(rem_px(16.0))
            .right(rem_px(16.0))
            .w(rem_px(320.0));

        for (id, item, status) in self.toasts.visible(TOAST_MAX_VISIBLE) {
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
                BaseButton::new(SharedString::from(format!("toast-close-{id}")))
                    .accessibility_label("关闭通知")
                    .tooltip(ui_tooltip("关闭通知"))
                    .flex_none()
                    .size(rem_px(26.0))
                    .rounded(rem_px(6.0))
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
                        .text_size(rem_px(12.5))
                        .text_color(tokens.text)
                        .child(item.text.clone()),
                );

            if let Some(ToastAction::UndoBlacklist { key }) = item.action.clone() {
                card = card.child(focus_ring_visible(
                    BaseButton::new(SharedString::from(format!("toast-action-{id}")))
                        .accessibility_label("撤销拉黑")
                        .flex_none()
                        .h(rem_px(24.0))
                        .px(rem_px(8.0))
                        .rounded(rem_px(6.0))
                        .bg(tokens.segment_track)
                        .border_1()
                        .border_color(tokens.border)
                        .hover(|style| style.bg(tokens.hover))
                        .text_size(rem_px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tokens.text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            // Replaces the keyed "blacklist" toast with the restored confirmation.
                            this.remove_blacklist_key(&key, cx);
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
                    .apply(
                        card,
                        SharedString::from(format!("toast-exit-{id}-{}", item.seq)),
                    )
            } else {
                EffectTransition::new(MOTION_TOAST_ENTER)
                    .fade(0.15, 1.0)
                    .slide_y(px(8.0 * scale), px(0.0))
                    .apply(
                        card,
                        SharedString::from(format!("toast-enter-{id}-{}", item.seq)),
                    )
            };

            let toast_el = Toast::new(SharedString::from(format!("toast-{id}")))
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
