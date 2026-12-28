use crate::cocoa::{self, Toolbar};

pub struct Button {
    pub command: usize,
    pub name: &'static str,
    pub tooltip: &'static str,
    pub icon: &'static str,
    /// Consecutive buttons with the same group share one toolbar capsule. The first
    /// group sits beside the window title; the rest are pushed to the trailing edge.
    pub group: u32,
}

pub fn attach(
    window: &cocoa::Window,
    buttons: &[Button],
    activate: impl Fn(usize) + 'static,
) -> Option<Toolbar> {
    Toolbar::attach(window, buttons, move |command| activate(command as usize)).ok()
}
