use super::*;

#[gpui::test]
fn deactivating_window_cancels_recording(cx: &mut TestAppContext) {
    let (probe, cx) = probe_window(cx);
    cx.simulate_modifiers_change(CMD_SHIFT);
    cx.deactivate_window();
    probe.read_with(cx, |probe, _| {
        assert_eq!(probe.recordings, [Recording::Cancelled]);
        assert!(probe.recorder.is_none());
    });
}
