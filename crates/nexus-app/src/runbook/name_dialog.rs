//! The dialogs of the Files tab that ask for a name: a new notebook, a new
//! folder, a new name (`_promptCreateNewFile`, `_promptCreateNewFolder`,
//! `_promptRenameSelection`): an `AppDialog` with a note, one field, and
//! Cancel and a primary button.

use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    Styled, Subscription, Window, div, px,
};
use gpui_component::input::{InputEvent, InputState};

use crate::assets::IconName;
use crate::theme::Theme;
use crate::widgets::app_dialog::{AppDialogSpec, app_button, app_dialog, dialog_layer};
use crate::widgets::dialog::{close_modal_view, open_modal};
use crate::widgets::field::text_field;

const WIDTH: f32 = 420.0;
const MONO: &str = crate::theme::MONO;

/// What a name dialog says and starts with.
pub struct NameSpec {
    pub title: &'static str,
    pub icon: IconName,
    /// `Location: <folder>` or `Current: <name>`.
    pub note: String,
    pub value: String,
    pub placeholder: &'static str,
    /// Typed after the field (`.nxnb`).
    pub suffix: Option<&'static str>,
    pub ok_label: &'static str,
    /// The debug selector of the field (Dart's `Key`).
    pub input_key: &'static str,
}

type OnName = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub struct NameDialog {
    input: Entity<InputState>,
    spec: NameSpec,
    on_ok: OnName,
    _changes: Subscription,
}

impl NameDialog {
    /// Opens the dialog. `on_ok` gets the trimmed text, and not an empty one
    /// (an empty name does nothing, as in Dart).
    pub fn open(window: &mut Window, cx: &mut App, spec: NameSpec, on_ok: impl Fn(String, &mut Window, &mut App) + 'static) {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(spec.value.clone()).placeholder(spec.placeholder));
        let focus = input.read(cx).focus_handle(cx);
        let view = cx.new(|cx| {
            let changes = cx.subscribe_in(&input, window, |this: &mut NameDialog, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit(window, cx);
                }
            });
            NameDialog { input, spec, on_ok: Rc::new(on_ok), _changes: changes }
        });
        open_modal(window, cx, view, focus);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        let view: AnyView = cx.entity().into();
        close_modal_view(window, cx, &view);
        if !text.is_empty() {
            (self.on_ok)(text, window, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn type_value(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.input.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    #[cfg(test)]
    pub(crate) fn submit_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }
}

impl Render for NameDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Theme>().palette();
        let mut field = text_field(&self.input).dialog_style().padding(12.0, 10.0).text_size(13.0);
        if let Some(suffix) = self.spec.suffix {
            field = field.suffix(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(p.primary.hsla()).child(suffix));
        }
        let key = self.spec.input_key;
        let body = div()
            .flex()
            .flex_col()
            .child(div().font_family(MONO).text_size(px(11.0)).text_color(p.dim_text(0.7).hsla()).child(self.spec.note.clone()))
            .child(div().mt(px(8.0)).debug_selector(move || key.to_string()).child(field));
        let view: AnyView = cx.entity().into();
        let cancel = app_button("runbook-name-cancel", "Cancel", move |window, cx| close_modal_view(window, cx, &view));
        let this = cx.entity();
        let ok = app_button("runbook-name-ok", self.spec.ok_label, move |window, cx| this.update(cx, |d, cx| d.submit(window, cx))).primary();
        let header = AppDialogSpec { title: SharedString::from(self.spec.title), icon: self.spec.icon, danger: false, width: WIDTH };
        let actions: Vec<AnyElement> = vec![cancel.into_any_element(), ok.into_any_element()];
        dialog_layer(app_dialog(header, body, actions, None, cx))
    }
}
