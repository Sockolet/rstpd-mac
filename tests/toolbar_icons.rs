mod support;

use rstpd::{
    cocoa, editor,
    toolbar::{self, Button},
};
use std::{cell::Cell, rc::Rc};

fn toolbar_uses_native_sf_symbols_and_accessible_labels() {
    editor::init_app().unwrap();
    let window = cocoa::Window::new("toolbar", 640, 480, 320, 240, || {}, |_| false).unwrap();
    let buttons = [
        Button {
            command: 1,
            name: "New",
            tooltip: "New document (Cmd+N)",
            icon: "doc.badge.plus",
            group: 0,
        },
        Button {
            command: 2,
            name: "Open",
            tooltip: "Open file (Cmd+O)",
            icon: "folder",
            group: 0,
        },
        Button {
            command: 3,
            name: "Save",
            tooltip: "Save document (Cmd+S)",
            icon: "square.and.arrow.down",
            group: 1,
        },
    ];
    let called = Rc::new(Cell::new(0));
    let command = called.clone();
    let toolbar = toolbar::attach(&window, &buttons, move |id| command.set(id)).unwrap();
    assert_eq!(toolbar.item_count(), buttons.len());
    for (index, expected) in buttons.iter().enumerate() {
        let (name, tooltip, symbol, command) = toolbar.item_info(index).unwrap();
        assert_eq!(name, expected.name);
        assert_eq!(tooltip, expected.tooltip);
        assert_eq!(symbol, expected.icon);
        assert_eq!(command, expected.command as u32);
        assert!(toolbar.item_has_image(index));
        toolbar.trigger_item(index);
        assert_eq!(called.get(), expected.command);
    }
}

// AppKit needs the process main thread, so this target uses `harness = false`.
fn main() {
    support::run(&[(
        "toolbar_uses_native_sf_symbols_and_accessible_labels",
        toolbar_uses_native_sf_symbols_and_accessible_labels,
    )]);
}
