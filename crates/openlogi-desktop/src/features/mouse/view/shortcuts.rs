//! 在当前应用和按键层内录制快捷键，切换时清除旧草稿。
use super::{
    AppState, Context, EditorMode, MouseModelView, Recording, RecordsShortcut, ShortcutError,
    Window,
};

impl MouseModelView {
    pub(in crate::features::mouse) fn record_modifiers(
        &mut self,
        modifiers: gpui::Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let EditorMode::Recording { recorder, .. } = &self.mode
            && let Some(result) = recorder.modifiers_changed(modifiers)
        {
            self.shortcut_recorded(result, window, cx);
        }
    }

    pub(super) fn sync_picker_scope(&mut self, cx: &Context<Self>) {
        // 切换应用或 G-Shift 层时关闭旧草稿，避免把它保存到另一个配置。
        if let Some(state) = AppState::try_read(cx)
            && (self.editing_app.as_deref() != state.editing_app()
                || self.binding_layer != state.binding_layer())
        {
            self.editing_app = state.editing_app().map(str::to_owned);
            self.binding_layer = state.binding_layer();
            self.close_action_picker();
            self.close_thumbwheel_preset_picker();
        }
    }
}

pub(super) fn recorded_label(recording: Recording) -> Result<Option<String>, ShortcutError> {
    match recording {
        Recording::Chord(combo) => Ok(Some(combo.rendered_label())),
        Recording::Bare(mods) => Ok(Some(mods.rendered_label())),
        Recording::Cancelled => Ok(None),
        Recording::Unsupported => Err(ShortcutError::Unrecognized),
        Recording::ShiftedSymbol => Err(ShortcutError::ShiftedSymbol),
    }
}
