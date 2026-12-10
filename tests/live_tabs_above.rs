//! Tabs above the panes, against a real Rex server named by REXIA_TEST_SERVER: with the
//! sidebar down a side listing sessions only, as in herdr, the selected session's tabs run
//! across the top of the panes, a click on a session in the sidebar picks it, and the
//! session's name above the tabs opens Switch Session.
mod common;

use common::{Harness, Sessions, focused_text};
use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, point, px,
};
use rexia::{rex::host::HostModel, settings::SidebarTabs};
use serde_json::Value;

fn click(h: &mut Harness, key: &str) {
    let key = key.to_owned();
    let what = key.clone();
    let at = h.wait_ui(&what, move |ws| ws.element_bounds(&key)).center();
    for down in [true, false] {
        h.input(if down {
            PlatformInput::MouseDown(MouseDownEvent {
                position: at,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                position: at,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            })
        });
    }
    h.pump();
}

/// Press at `from`, move to `to` with the button held, and let go there.
fn drag(h: &mut Harness, from: Point<Pixels>, to: Point<Pixels>) {
    h.input(PlatformInput::MouseDown(MouseDownEvent {
        position: from,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    }));
    for step in 1..=6 {
        let t = step as f32 / 6.;
        h.input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }));
        h.pump();
    }
    h.input(PlatformInput::MouseUp(MouseUpEvent {
        position: to,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }));
    h.pump();
}

fn tabs_of(m: &HostModel, session: &str) -> Vec<String> {
    m.views
        .get(session)
        .map(|v| v.windows.iter().map(|w| w.id().to_owned()).collect())
        .unwrap_or_default()
}

#[test]
fn sessions_in_the_sidebar_and_their_tabs_above_the_panes() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let mut sessions = Sessions::create(&control, "rexia-above-one");
    let other = sessions.add("rexia-above-two");
    let first = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &first, 1280., 800.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    h.run("client.tab.new", Value::Null);
    let session = first.clone();
    h.wait("two tabs", move |m| {
        (tabs_of(m, &session).len() == 2).then_some(())
    });
    let window = h.window;
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(|s| s.interface.sidebar_tabs = SidebarTabs::Above, cx)
            })
            .unwrap()
    });
    h.pump();

    // The tabs run across a strip above the panes.
    let strip = h.wait_ui("the tab strip", |ws| ws.element_bounds("tab-strip"));
    let session = first.clone();
    let tabs = h.wait_ui("the tabs in the strip", move |ws| {
        let tabs = tabs_of(&ws.model(), &session);
        let bounds: Option<Vec<_>> = tabs
            .iter()
            .map(|t| ws.element_bounds(&format!("side-tab:{t}")))
            .collect();
        bounds.filter(|b| b.len() == 2)
    });
    let area = h.workspace(|ws| ws.pane_area());
    println!("strip {strip:?}, tabs {tabs:?}, panes {area:?}");
    assert!(tabs[1].left() > tabs[0].right() - px(1.), "tabs run across");
    assert!(
        tabs.iter().all(|t| strip.contains(&t.center())),
        "in the strip"
    );
    assert!(strip.bottom() <= area.top() + px(1.), "above the panes");
    assert!(strip.left() >= px(250.), "beside the sidebar");

    // The sidebar lists sessions alone: the other session's tabs aren't drawn anywhere.
    let theirs = h.wait("the other session's tabs", {
        let other = other.clone();
        move |m| {
            let tabs = tabs_of(m, &other);
            (!tabs.is_empty()).then_some(tabs)
        }
    });
    assert!(h.workspace(move |ws| {
        ws.element_bounds(&format!("side-tab:{}", theirs[0]))
            .is_none()
    }));
    h.screenshot("tabs-above");

    // A tab dragged across the strip moves before the one it's dropped on.
    let order = h.workspace({
        let first = first.clone();
        move |ws| tabs_of(&ws.model(), &first)
    });
    let to = point(tabs[0].left() + px(6.), tabs[0].center().y);
    drag(&mut h, tabs[1].center(), to);
    let session = first.clone();
    let moved = h.wait("the tabs reordered", move |m| {
        let tabs = tabs_of(m, &session);
        (tabs.first() == order.get(1)).then_some(tabs)
    });
    println!("tabs after dragging the second first: {moved:?}");
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.pump();

    // A click on the other session picks it, and its tabs take the strip.
    click(&mut h, &format!("session:0:{other}"));
    let picked = other.clone();
    h.wait("the other session selected", move |m| {
        (m.selected.as_deref() == Some(picked.as_str())).then_some(())
    });
    let mine = h.workspace({
        let first = first.clone();
        move |ws| tabs_of(&ws.model(), &first)
    });
    h.wait_ui("the first session's tabs gone from the strip", move |ws| {
        ws.element_bounds(&format!("side-tab:{}", mine[0]))
            .is_none()
            .then_some(())
    });

    // The session's name above the tabs opens Switch Session.
    click(&mut h, "tab-strip-session");
    let titles = h.wait_ui("Switch Session", |ws| {
        let titles = ws.list_titles();
        (titles.len() >= 2).then_some(titles)
    });
    println!("switch session lists {titles:?}");
    assert!(titles.iter().any(|t| t.contains("rexia-above-one")));
    assert!(titles.iter().any(|t| t.contains("rexia-above-two")));
    h.press("escape");
    drop(sessions);
}
