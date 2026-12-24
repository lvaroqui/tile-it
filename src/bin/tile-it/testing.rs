//! Helpers to drive the interface in tests, through simulated input.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// Run `ui` on `state` on each frame, in a window of a fixed size.
pub fn harness<State>(
    state: State,
    ui: impl FnMut(&mut egui::Ui, &mut State) + 'static,
) -> Harness<'static, State> {
    let mut tested = Harness::builder()
        // The field of the pin editor has no name.
        .with_accessibility_check(false)
        // Short enough for two clicks in a row to make a double click.
        .with_step_dt(1.0 / 60.0)
        // A tooltip takes a few frames to settle.
        .with_max_steps(20)
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui_state(ui, state);
    tested.run();
    tested
}

fn button_event(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

pub fn click<State>(tested: &mut Harness<'_, State>, pos: egui::Pos2, button: egui::PointerButton) {
    tested.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        tested.event(button_event(pos, button, pressed));
        tested.step();
    }
}

pub fn double_click<State>(tested: &mut Harness<'_, State>, pos: egui::Pos2) {
    // Long enough after an earlier click not to count with it.
    tested.run_steps(40);
    click(tested, pos, egui::PointerButton::Primary);
    click(tested, pos, egui::PointerButton::Primary);
    tested.run();
}

/// Click with the primary button while `modifiers` are held.
pub fn click_with<State>(
    tested: &mut Harness<'_, State>,
    pos: egui::Pos2,
    modifiers: egui::Modifiers,
) {
    tested.event(egui::Event::ModifiersChanged(modifiers));
    click(tested, pos, egui::PointerButton::Primary);
    tested.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    tested.run();
}

pub fn right_click<State>(tested: &mut Harness<'_, State>, pos: egui::Pos2) {
    click(tested, pos, egui::PointerButton::Secondary);
    tested.run();
}

/// Press the primary button at `from`, move to `to` and release it.
pub fn drag<State>(tested: &mut Harness<'_, State>, from: egui::Pos2, to: egui::Pos2) {
    let primary = egui::PointerButton::Primary;
    tested.event(egui::Event::PointerMoved(from));
    tested.event(button_event(from, primary, true));
    tested.step();
    for step in 1..=4 {
        let pos = from + (to - from) * (step as f32 / 4.0);
        tested.event(egui::Event::PointerMoved(pos));
        tested.step();
    }
    tested.event(button_event(to, primary, false));
    tested.run();
}

/// Click the button or the menu entry whose name contains `entry`.
pub fn choose<State>(tested: &mut Harness<'_, State>, entry: &str) {
    tested.get_by_label_contains(entry).click();
    tested.run();
}

pub fn type_text<State>(tested: &mut Harness<'_, State>, text: &str) {
    tested.event(egui::Event::Text(text.to_owned()));
    tested.run();
}

pub fn press_key<State>(tested: &mut Harness<'_, State>, key: egui::Key) {
    tested.key_press(key);
    tested.run();
}

pub fn press_shortcut<State>(tested: &mut Harness<'_, State>, shortcut: egui::KeyboardShortcut) {
    tested.key_press_modifiers(shortcut.modifiers, shortcut.logical_key);
    tested.run();
}
