use crate::cocoa::{self, Toolbar};

pub struct Button {
    pub command: usize,
    pub name: &'static str,
    pub tooltip: &'static str,
    pub icon: &'static str,
}

pub fn attach(
    window: &cocoa::Window,
    buttons: &[Button],
    activate: impl Fn(usize) + 'static,
) -> Option<Toolbar> {
    Toolbar::attach(window, buttons, move |command| activate(command as usize)).ok()
}
