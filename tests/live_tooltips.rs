//! Tooltips on buttons, against a real Rex server named by REXIA_TEST_SERVER: resting the
//! pointer on a sidebar button shows its name and the keys bound to it, and a changed
//! shortcut shows in the tooltip.
mod common;

use common::{Harness, Sessions, focused_text};
use gpui::{Modifiers, MouseMoveEvent, PlatformInput, point, px};
use rexia::ui::components::ShownTooltip;
use serde_json::Value;
use std::time::Duration;

const WIDTH: f32 = 1200.;
const HEIGHT: f32 = 760.;

fn shown(h: &mut Harness) -> Option<String> {
    h.cx.update(|cx| cx.try_global::<ShownTooltip>().and_then(|t| t.0.clone()))
}

/// Rest the pointer at `x`, `y` and wait for a tooltip to appear there.
fn hover(h: &mut Harness, x: f32, y: f32) -> String {
    h.cx.update(|cx| cx.set_global(ShownTooltip(None)));
    // Away first, so the button sees the pointer arrive.
    for (x, y) in [(WIDTH / 2., HEIGHT / 2.), (x, y)] {
        h.input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
    }
    // GPUI's test clock only moves when told to: not yet at 300 ms, shown by 600 ms.
    h.cx.advance_clock(Duration::from_millis(300));
    h.pump();
    assert_eq!(shown(h), None, "tooltips wait before showing");
    h.cx.advance_clock(Duration::from_millis(300));
    h.pump();
    shown(h).unwrap_or_else(|| panic!("no tooltip at {x}, {y}"))
}

#[test]
fn buttons_show_their_names_and_shortcuts() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let sessions = Sessions::create(&control, "rexia-tooltips");
    let session = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &session, WIDTH, HEIGHT);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });

    // The sidebar's foot: New Session, then Add Host.
    let button = |h: &mut Harness, key: &'static str| {
        let at = h.wait_ui(key, |ws| ws.element_bounds(key)).center();
        (f32::from(at.x), f32::from(at.y))
    };
    let (session_x, session_y) = button(&mut h, "sidebar-new-session");
    let (host_x, host_y) = button(&mut h, "sidebar-add-host");
    let new_session = hover(&mut h, session_x, session_y);
    println!("new session: {new_session:?}");
    assert_eq!(new_session, "New Session  Ctrl+Alt+Shift+N");
    let add_host = hover(&mut h, host_x, host_y);
    println!("add host: {add_host:?}");
    assert_eq!(add_host, "Add Remote Host");
    h.screenshot("tooltip");

    // A new shortcut shows in the tooltip once the server takes it.
    h.run("client.shortcuts.edit", Value::Null);
    h.type_text("new session");
    h.press("enter");
    assert_eq!(
        h.workspace(|ws| ws.recording_shortcut()).as_deref(),
        Some("session.new")
    );
    h.press("left");
    h.wait_ui("back at the filtered shortcut list", |ws| {
        (ws.list_titles().first().map(String::as_str) == Some("New Session")).then_some(())
    });
    assert!(h.workspace(|ws| !ws.settings.shortcuts.contains_key("session.new")));
    h.press("enter");
    h.press("ctrl-alt-k");
    h.wait_ui("the new binding", |ws| {
        ws.keys_for_action("session.new")
            .filter(|k| k.contains("ctrl+alt+k"))
    });
    let new_session = hover(&mut h, session_x, session_y);
    println!("new session after Change Shortcut: {new_session:?}");
    assert_eq!(new_session, "New Session  Ctrl+Alt+K");

    // Without a shortcut, only the name shows.
    h.run("client.shortcuts.edit", Value::Null);
    h.type_text("new session");
    h.press("enter");
    h.press("backspace");
    h.wait_ui("the binding removed", |ws| {
        ws.keys_for_action("session.new").is_none().then_some(())
    });
    let new_session = hover(&mut h, session_x, session_y);
    println!("new session without a shortcut: {new_session:?}");
    assert_eq!(new_session, "New Session");
    drop(sessions);
}
