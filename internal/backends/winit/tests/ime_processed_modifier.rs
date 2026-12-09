// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! LISTARY PATCH (ime-modifier-key): a Shift release that an input method hands over as
//! `VK_PROCESSKEY` still releases Shift.
//!
//! Huaer Wubi switches between Chinese and English on Shift, and the window receives the press as
//! `VK_SHIFT` but the release as `VK_PROCESSKEY` with Shift's scan code. winit reports that release
//! as `NamedKey::Process`, which has no Slint text, so the backend dropped it, Slint's own modifier
//! state kept Shift down, and every later key carried Shift: Down arrived as Shift+Down.
//!
//! The key messages are sent straight to a window that does not take the foreground. Each case
//! presses Down afterwards and reads the modifiers Slint gave it.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::time::Duration;

    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    const WM_KEYDOWN: u32 = 0x0100;
    const WM_KEYUP: u32 = 0x0101;
    const VK_SHIFT: usize = 0x10;
    const VK_CONTROL: usize = 0x11;
    const VK_DOWN: usize = 0x28;
    const VK_PROCESSKEY: usize = 0xE5;
    const SCAN_LEFT_SHIFT: isize = 0x2A;
    const SCAN_RIGHT_SHIFT: isize = 0x36;
    const SCAN_LEFT_CONTROL: isize = 0x1D;
    const SCAN_DOWN: isize = 0x50;
    const EXTENDED: isize = 1 << 24;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    /// `lParam` of a key message: repeat count 1, the scan code, and for a release the previous
    /// state and transition bits.
    fn key_lparam(scan: isize, release: bool) -> isize {
        let mut lparam = 1 | (scan << 16);
        if release {
            lparam |= (1 << 30) | (1 << 31);
        }
        lparam
    }

    slint::slint! {
        export component App inherits Window {
            in-out property <int> down-presses;
            in-out property <bool> down-shift;
            in-out property <bool> down-control;
            fs := FocusScope {
                key-pressed(event) => {
                    if (event.text == Key.DownArrow) {
                        root.down-presses += 1;
                        root.down-shift = event.modifiers.shift;
                        root.down-control = event.modifiers.control;
                    }
                    accept
                }
            }
            init => { fs.focus(); }
        }
    }

    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select()
        .unwrap();

    let app = App::new().unwrap();
    app.window().set_size(slint::LogicalSize::new(100., 80.));
    app.show().unwrap();

    // Each case: the key messages, then what Down should have carried, and why it failed if not.
    // winit hands a message sent from inside an event handler to Slint only after that handler
    // returns, so each case is sent from one timer and checked from the next.
    struct Case {
        name: &'static str,
        messages: Vec<(u32, usize, isize)>,
        shift: bool,
        control: bool,
    }
    let down = [
        (WM_KEYDOWN, VK_DOWN, key_lparam(SCAN_DOWN, false) | EXTENDED),
        (WM_KEYUP, VK_DOWN, key_lparam(SCAN_DOWN, true) | EXTENDED),
    ];
    let tap = |press_vk: usize, release_vk: usize, scan: isize| {
        let mut messages = vec![
            (WM_KEYDOWN, press_vk, key_lparam(scan, false)),
            (WM_KEYUP, release_vk, key_lparam(scan, true)),
        ];
        messages.extend(down);
        messages
    };
    let mut held_shift = vec![(WM_KEYDOWN, VK_PROCESSKEY, key_lparam(SCAN_LEFT_SHIFT, false))];
    held_shift.extend(down);
    let cases = vec![
        Case {
            name: "a Shift released as VK_SHIFT",
            messages: tap(VK_SHIFT, VK_SHIFT, SCAN_LEFT_SHIFT),
            shift: false,
            control: false,
        },
        // The case that was reported.
        Case {
            name: "a left Shift released as VK_PROCESSKEY",
            messages: tap(VK_SHIFT, VK_PROCESSKEY, SCAN_LEFT_SHIFT),
            shift: false,
            control: false,
        },
        Case {
            name: "a right Shift released as VK_PROCESSKEY",
            messages: tap(VK_SHIFT, VK_PROCESSKEY, SCAN_RIGHT_SHIFT),
            shift: false,
            control: false,
        },
        Case {
            name: "a Control released as VK_PROCESSKEY",
            messages: tap(VK_CONTROL, VK_PROCESSKEY, SCAN_LEFT_CONTROL),
            shift: false,
            control: false,
        },
        Case {
            name: "a Shift pressed as VK_PROCESSKEY and still held",
            messages: held_shift,
            shift: true,
            control: false,
        },
        Case {
            name: "the held Shift released as VK_SHIFT",
            messages: tap(VK_SHIFT, VK_SHIFT, SCAN_LEFT_SHIFT),
            shift: false,
            control: false,
        },
        // A VK_PROCESSKEY on a letter belongs to the composition and changes no modifier.
        Case {
            name: "the A key pressed and released as VK_PROCESSKEY",
            messages: tap(VK_PROCESSKEY, VK_PROCESSKEY, 0x1E),
            shift: false,
            control: false,
        },
    ];

    fn run(app: slint::Weak<App>, hwnd: isize, mut cases: std::collections::VecDeque<Case>) {
        let Some(case) = cases.pop_front() else {
            slint::quit_event_loop().unwrap();
            return;
        };
        let before = app.upgrade().unwrap().get_down_presses();
        for (msg, vk, lparam) in &case.messages {
            unsafe { SendMessageW(hwnd, *msg, *vk, *lparam) };
        }
        slint::Timer::single_shot(Duration::from_millis(50), move || {
            let window = app.upgrade().unwrap();
            assert_eq!(window.get_down_presses(), before + 1, "{}: Down did not arrive", case.name);
            let got = (window.get_down_shift(), window.get_down_control());
            println!("{}: Down carried shift {}, control {}", case.name, got.0, got.1);
            assert_eq!(got, (case.shift, case.control), "{}: wrong modifiers on Down", case.name);
            run(app, hwnd, cases);
        });
    }

    let app_weak = app.as_weak();
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        let app = app_weak.upgrade().unwrap();
        let raw = app
            .window()
            .with_winit_window(|window| window.window_handle().unwrap().as_raw())
            .unwrap();
        let RawWindowHandle::Win32(handle) = raw else { unreachable!() };
        run(app_weak.clone(), handle.hwnd.get(), cases.into());
    });
    slint::run_event_loop_until_quit().unwrap();
    println!("ime_processed_modifier: ok");
}
