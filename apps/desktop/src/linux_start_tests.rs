use super::*;

const BOTH: Displays = Displays {
    wayland: true,
    x11: true,
    inherited: false,
};

fn steps(displays: Displays) -> Vec<Step> {
    std::iter::successors(Some(Step::Normal), |step| next(*step, displays)).collect()
}

#[test]
fn a_failed_start_tries_x11_and_then_software_graphics_once() {
    let wayland = Displays { x11: false, ..BOTH };
    let x11 = Displays {
        wayland: false,
        ..BOTH
    };
    assert_eq!(steps(BOTH), [Step::Normal, Step::X11, Step::Software]);
    assert_eq!(steps(wayland), [Step::Normal, Step::Software]);
    assert_eq!(steps(x11), [Step::Normal, Step::Software]);
    // After the X11 step only DISPLAY is left.
    assert_eq!(next(Step::X11, x11), Some(Step::Software));
}

#[test]
fn an_inherited_wayland_connection_or_no_display_is_never_replaced() {
    let inherited = Displays {
        inherited: true,
        ..BOTH
    };
    let none = Displays {
        wayland: false,
        x11: false,
        inherited: false,
    };
    assert_eq!(steps(inherited), [Step::Normal]);
    assert_eq!(steps(none), [Step::Normal]);
}

#[test]
fn an_x11_start_keeps_the_wayland_session_for_captures() {
    let mut command = Command::new("unused");
    prepare(&mut command, Step::X11);
    let environment: Vec<_> = command.get_envs().collect();
    assert!(environment.contains(&("WAYLAND_DISPLAY".as_ref(), None)));
    assert!(environment.contains(&("XDG_SESSION_TYPE".as_ref(), Some("wayland".as_ref()))));
}

#[test]
fn reasons_hold_no_private_values() {
    let private = [("/home/max".to_owned(), "~"), ("max".to_owned(), "<user>")];
    assert_eq!(
        sanitize(
            "failed at /home/max/x:\n\nCaused by:\n  \"/run/user/1000/wayland-0\" of max, \
             /usr/lib/libEGL.so.1\nStack backtrace:\n 0: /home/runner",
            &private
        ),
        "failed at ~/x: Caused by: <path> of <user>, /usr/lib/libEGL.so.1"
    );
    assert!(sanitize(&"word ".repeat(1000), &[]).len() <= REASON_BYTES);
}

#[test]
fn advice_names_the_missing_part() {
    let none = Displays {
        wayland: false,
        x11: false,
        inherited: false,
    };
    assert!(advice("", none, &[]).contains("graphical desktop session"));
    let driver = advice("No GPU adapters found", BOTH, &[]);
    assert!(driver.contains("drivers: none") && driver.contains("vulkan-radeon"));
    assert!(advice("failed to connect to X", BOTH, &[]).contains("could not be reached"));
    assert!(advice("anything", BOTH, &[]).contains("unexpected"));
}

#[test]
fn the_log_describes_only_the_last_start() {
    let directory =
        std::env::temp_dir().join(format!("screenshots-start-{}", uuid::Uuid::new_v4()));
    let logs = directory.join("logs");
    for round in ["old", "new"] {
        write_log_in(&logs, Step::Normal, &format!("{round} normal\n")).unwrap();
        write_log_in(&logs, Step::X11, &format!("{round} x11\n")).unwrap();
    }
    let text = std::fs::read_to_string(logs.join(LOG)).unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    assert!(text.starts_with("version="));
    assert!(text.ends_with("\nnew normal\nnew x11\n") && !text.contains("old"));
}
