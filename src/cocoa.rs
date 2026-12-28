//! Safe Rust wrappers around the native AppKit bridge.
#![allow(dead_code)]

use crate::core::{EditorFont, Result};
use crate::editor::Editor;
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, CString, c_char, c_void},
    path::PathBuf,
    ptr::NonNull,
};

pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CONTROL: u32 = 1 << 1;
pub const MOD_OPTION: u32 = 1 << 2;
pub const MOD_COMMAND: u32 = 1 << 3;
pub const MOD_FUNCTION: u32 = 1 << 4;

pub const TAB_PIN: u32 = 0;
pub const TAB_MOVE_LEFT: u32 = 1;
pub const TAB_MOVE_RIGHT: u32 = 2;
pub const TAB_SPLIT: u32 = 3;
pub const TAB_COMPARE: u32 = 4;
pub const TAB_CLONE: u32 = 5;

pub const ALERT_INFO: i32 = 0;
pub const ALERT_WARNING: i32 = 1;
pub const ALERT_ERROR: i32 = 2;

pub const FILE_OPEN: i32 = 0;
pub const FILE_SAVE: i32 = 1;
pub const FILE_FOLDER: i32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub background: u32,
    pub panel: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub selection: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

impl Appearance {
    fn code(self) -> i32 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RstpdPaletteC {
    pub background: u32,
    pub panel: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
    pub accent: u32,
    pub selection: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RstpdFontC {
    pub family: [u8; 256],
    pub size_hundredths: i32,
}

impl Default for RstpdFontC {
    fn default() -> Self {
        Self {
            family: [0; 256],
            size_hundredths: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RstpdCompareOptionsC {
    pub ignore_whitespace: bool,
    pub ignore_case: bool,
    pub ignore_empty_lines: bool,
    pub detect_moves: bool,
    pub align: bool,
    pub ignore_regex: [u8; 32769],
}

impl Default for RstpdCompareOptionsC {
    fn default() -> Self {
        Self {
            ignore_whitespace: false,
            ignore_case: false,
            ignore_empty_lines: false,
            detect_moves: false,
            align: false,
            ignore_regex: [0; 32769],
        }
    }
}

#[repr(C)]
struct RstpdTabSpec {
    id: u64,
    title: *const c_char,
    pinned: bool,
    selected: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TabBounds {
    pub id: u64,
    pub left: i32,
    pub right: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RstpdTabBoundsC {
    id: u64,
    left: i32,
    right: i32,
}

#[repr(C)]
struct RstpdToolbarButtonC {
    command: u32,
    name: *const c_char,
    tooltip: *const c_char,
    sf_symbol: *const c_char,
    group: u32,
}

#[repr(C)]
struct RstpdJsonRowC {
    parent: i64,
    label: *const c_char,
}

unsafe extern "C" {
    fn rstpd_app_init(headless_test_mode: bool) -> bool;
    fn rstpd_app_is_test_mode() -> bool;
    fn rstpd_app_is_initialized() -> bool;
    fn rstpd_app_run(interval_ms: u32, tick: extern "C" fn(*mut c_void), user_data: *mut c_void);
    fn rstpd_app_stop();
    fn rstpd_app_pump_events(max_iterations: u32);
    fn rstpd_app_is_dark_system_appearance() -> bool;
    fn rstpd_app_set_main_menu(menu_bar: *mut c_void);
    fn rstpd_app_set_open_files_cb(
        callback: Option<extern "C" fn(*mut c_void, *const *const c_char, usize)>,
        user_data: *mut c_void,
    );
    fn rstpd_app_set_theme_cb(callback: Option<extern "C" fn(*mut c_void)>, user_data: *mut c_void);
    fn rstpd_app_hide();
    fn rstpd_app_hide_others();
    fn rstpd_app_show_all();

    fn rstpd_window_new(
        title: *const c_char,
        width: i32,
        height: i32,
        min_width: i32,
        min_height: i32,
        on_close: Option<extern "C" fn(*mut c_void)>,
        on_key: Option<extern "C" fn(*mut c_void, u32, u32, *const c_char, bool) -> bool>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_window_set_title(window: *mut c_void, title: *const c_char);
    fn rstpd_window_show(window: *mut c_void);
    fn rstpd_window_present(window: *mut c_void);
    fn rstpd_window_hide(window: *mut c_void);
    fn rstpd_window_destroy(window: *mut c_void);
    fn rstpd_window_set_appearance(window: *mut c_void, mode: i32);
    fn rstpd_window_resolve_palette(window: *mut c_void, dark: bool) -> RstpdPaletteC;
    fn rstpd_window_register_file_drop(
        window: *mut c_void,
        callback: Option<extern "C" fn(*mut c_void, *const c_char)>,
        user_data: *mut c_void,
    );
    fn rstpd_markdown_viewer_new(
        shell: *const c_char,
        on_open: Option<extern "C" fn(*mut c_void, *const c_char)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_markdown_viewer_load(viewer: *mut c_void, path: *const c_char);
    fn rstpd_markdown_viewer_set_body(viewer: *mut c_void, html: *const c_char, length: usize);
    fn rstpd_markdown_viewer_set_title(viewer: *mut c_void, title: *const c_char);
    fn rstpd_markdown_viewer_window(viewer: *mut c_void) -> *mut c_void;
    fn rstpd_markdown_viewer_is_closed(viewer: *mut c_void) -> bool;
    fn rstpd_markdown_viewer_is_key(viewer: *mut c_void) -> bool;
    fn rstpd_markdown_viewer_perform(viewer: *mut c_void, action: u32);
    fn rstpd_markdown_viewer_destroy(viewer: *mut c_void);
    fn rstpd_test_markdown_viewer_page_down(viewer: *mut c_void);
    fn rstpd_test_markdown_viewer_eval(viewer: *mut c_void, script: *const c_char) -> *mut c_char;
    fn rstpd_window_resize(window: *mut c_void, width: i32, height: i32);
    fn rstpd_window_width(window: *mut c_void) -> i32;
    fn rstpd_window_height(window: *mut c_void) -> i32;
    fn rstpd_window_preferred_height(window: *mut c_void) -> i32;
    fn rstpd_window_is_visible(window: *mut c_void) -> bool;
    fn rstpd_window_set_host_views(window: *mut c_void, views: *const *mut c_void, count: usize);
    fn rstpd_view_is_first_responder(view: *mut c_void) -> bool;

    fn rstpd_menubar_new() -> *mut c_void;
    fn rstpd_menu_add_submenu(parent: *mut c_void, title: *const c_char) -> *mut c_void;
    fn rstpd_menu_add_item(
        menu: *mut c_void,
        title: *const c_char,
        command: u32,
        key_equivalent: *const c_char,
        modifiers: u32,
        checkable: bool,
        callback: Option<extern "C" fn(*mut c_void, u32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_menu_add_separator(menu: *mut c_void);
    fn rstpd_menu_item_set_checked(item: *mut c_void, checked: bool);
    fn rstpd_menu_item_is_checked(item: *mut c_void) -> bool;
    fn rstpd_menu_item_activate(item: *mut c_void);
    fn rstpd_menu_item_release(item: *mut c_void);
    fn rstpd_menu_release(menu: *mut c_void);
    fn rstpd_menubar_release(menu_bar: *mut c_void);
    fn rstpd_menu_activate_command(command: u32) -> bool;

    fn rstpd_toolbar_attach(
        window: *mut c_void,
        buttons: *const RstpdToolbarButtonC,
        count: usize,
        callback: Option<extern "C" fn(*mut c_void, u32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_toolbar_item_count(toolbar: *mut c_void) -> usize;
    fn rstpd_toolbar_item_info(
        toolbar: *mut c_void,
        index: usize,
        name: *mut *const c_char,
        tooltip: *mut *const c_char,
        sf_symbol: *mut *const c_char,
        command: *mut u32,
    ) -> bool;
    fn rstpd_toolbar_trigger_item(toolbar: *mut c_void, index: usize);
    fn rstpd_toolbar_item_has_image(toolbar: *mut c_void, index: usize) -> bool;
    fn rstpd_toolbar_destroy(toolbar: *mut c_void);

    fn rstpd_tab_bar_new(
        pane: u32,
        on_select: Option<extern "C" fn(*mut c_void, u32, u64)>,
        on_close: Option<extern "C" fn(*mut c_void, u32, u64)>,
        on_move: Option<extern "C" fn(*mut c_void, u32, u64, u32)>,
        on_new: Option<extern "C" fn(*mut c_void, u32)>,
        on_action: Option<extern "C" fn(*mut c_void, u32, u64, u32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_tab_bar_set_tabs(bar: *mut c_void, tabs: *const RstpdTabSpec, count: usize);
    fn rstpd_tab_bar_set_current(bar: *mut c_void, current: u64);
    fn rstpd_tab_bar_set_visible(bar: *mut c_void, visible: bool);
    fn rstpd_tab_bar_is_visible(bar: *mut c_void) -> bool;
    fn rstpd_tab_bar_height(bar: *mut c_void) -> i32;
    fn rstpd_tab_bar_visible_bounds(
        bar: *mut c_void,
        out: *mut RstpdTabBoundsC,
        max: usize,
    ) -> usize;
    fn rstpd_tab_bar_simulate_double_click_empty(bar: *mut c_void);
    fn rstpd_tab_bar_select_index(bar: *mut c_void, index: usize);
    fn rstpd_tab_bar_context_menu_items(
        bar: *mut c_void,
        id: u64,
        actions: *mut u32,
        enabled: *mut bool,
        max: usize,
    ) -> usize;
    fn rstpd_tab_bar_invoke_context_action(bar: *mut c_void, id: u64, action: u32);
    fn rstpd_tab_bar_destroy(bar: *mut c_void);

    fn rstpd_search_bar_new(
        callback: Option<extern "C" fn(*mut c_void, u32)>,
        user_data: *mut c_void,
        enter_find: u32,
        enter_replace: u32,
    ) -> *mut c_void;
    fn rstpd_search_bar_set_visible(bar: *mut c_void, visible: bool);
    fn rstpd_search_bar_is_visible(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_set_folder_visible(bar: *mut c_void, visible: bool);
    fn rstpd_search_bar_folder_visible(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_height(bar: *mut c_void) -> i32;
    fn rstpd_search_bar_query(bar: *mut c_void) -> *const c_char;
    fn rstpd_search_bar_set_query(bar: *mut c_void, text: *const c_char);
    fn rstpd_search_bar_replace(bar: *mut c_void) -> *const c_char;
    fn rstpd_search_bar_set_replace(bar: *mut c_void, text: *const c_char);
    fn rstpd_search_bar_mode(bar: *mut c_void) -> u32;
    fn rstpd_search_bar_set_mode(bar: *mut c_void, mode: u32);
    fn rstpd_search_bar_case(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_set_case(bar: *mut c_void, active: bool);
    fn rstpd_search_bar_word(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_set_word(bar: *mut c_void, active: bool);
    fn rstpd_search_bar_directory(bar: *mut c_void) -> *const c_char;
    fn rstpd_search_bar_set_directory(bar: *mut c_void, text: *const c_char);
    fn rstpd_search_bar_filters(bar: *mut c_void) -> *const c_char;
    fn rstpd_search_bar_set_filters(bar: *mut c_void, text: *const c_char);
    fn rstpd_search_bar_recursive(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_set_recursive(bar: *mut c_void, active: bool);
    fn rstpd_search_bar_hidden(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_set_hidden(bar: *mut c_void, active: bool);
    fn rstpd_search_bar_set_button_enabled(bar: *mut c_void, command: u32, enabled: bool);
    fn rstpd_search_bar_focus_query(bar: *mut c_void);
    fn rstpd_search_bar_select_all_query(bar: *mut c_void);
    fn rstpd_search_bar_trigger_button(bar: *mut c_void, command: u32);
    fn rstpd_search_bar_query_width(bar: *mut c_void) -> i32;
    fn rstpd_search_bar_controls_do_not_overlap(bar: *mut c_void) -> bool;
    fn rstpd_search_bar_destroy(bar: *mut c_void);

    fn rstpd_compare_pane_new(
        tab_bar: *mut c_void,
        scintilla_view: *mut c_void,
        on_scroll: Option<extern "C" fn(*mut c_void, i32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_compare_pane_set_top_inset(pane: *mut c_void, inset: i32);
    fn rstpd_compare_pane_top_inset(pane: *mut c_void) -> i32;
    fn rstpd_compare_pane_height(pane: *mut c_void) -> i32;
    fn rstpd_compare_pane_set_visible(pane: *mut c_void, visible: bool);
    fn rstpd_compare_pane_is_visible(pane: *mut c_void) -> bool;
    fn rstpd_compare_pane_destroy(pane: *mut c_void);

    fn rstpd_map_overlay_new(
        scintilla_view: *mut c_void,
        on_click: Option<extern "C" fn(*mut c_void, i32)>,
        on_scroll: Option<extern "C" fn(*mut c_void, i32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_map_overlay_set_visible(map: *mut c_void, visible: bool);
    fn rstpd_map_overlay_is_visible(map: *mut c_void) -> bool;
    fn rstpd_map_overlay_height(map: *mut c_void) -> i32;
    fn rstpd_map_overlay_destroy(map: *mut c_void);

    fn rstpd_result_panel_new(
        scintilla_view: *mut c_void,
        callback: Option<extern "C" fn(*mut c_void, u32)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_result_panel_set_visible(panel: *mut c_void, visible: bool);
    fn rstpd_result_panel_is_visible(panel: *mut c_void) -> bool;
    fn rstpd_result_panel_set_title(panel: *mut c_void, title: *const c_char);
    fn rstpd_result_panel_set_button_enabled(panel: *mut c_void, command: u32, enabled: bool);
    fn rstpd_result_panel_has_focus(panel: *mut c_void) -> bool;
    fn rstpd_result_panel_height(panel: *mut c_void) -> i32;
    fn rstpd_result_panel_destroy(panel: *mut c_void);

    fn rstpd_json_tree_new(
        on_select: Option<extern "C" fn(*mut c_void, u64)>,
        user_data: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_json_tree_set_rows(
        tree: *mut c_void,
        rows: *const RstpdJsonRowC,
        count: usize,
        expanded: *const u32,
        expanded_count: usize,
        selected: i64,
    );
    fn rstpd_json_tree_set_visible(tree: *mut c_void, visible: bool);
    fn rstpd_json_tree_is_visible(tree: *mut c_void) -> bool;
    fn rstpd_json_tree_set_sensitive(tree: *mut c_void, sensitive: bool);
    fn rstpd_json_tree_is_sensitive(tree: *mut c_void) -> bool;
    fn rstpd_json_tree_selected(tree: *mut c_void) -> i64;
    fn rstpd_json_tree_expanded(tree: *mut c_void, out: *mut u32, max: usize) -> usize;
    fn rstpd_json_tree_expand_index(tree: *mut c_void, index: u64);
    fn rstpd_json_tree_destroy(tree: *mut c_void);

    fn rstpd_status_bar_new() -> *mut c_void;
    fn rstpd_status_bar_set_text(status: *mut c_void, text: *const c_char);
    fn rstpd_status_bar_text(status: *mut c_void) -> *const c_char;
    fn rstpd_status_bar_set_tooltip(status: *mut c_void, text: *const c_char);
    fn rstpd_status_bar_destroy(status: *mut c_void);

    fn rstpd_workspace_new(
        window: *mut c_void,
        search_bar: *mut c_void,
        json_tree: *mut c_void,
        pane0: *mut c_void,
        pane1: *mut c_void,
        map_overlay: *mut c_void,
        result_panel: *mut c_void,
        status_bar: *mut c_void,
    ) -> *mut c_void;
    fn rstpd_workspace_set_search_visible(workspace: *mut c_void, visible: bool);
    fn rstpd_workspace_set_tree_visible(workspace: *mut c_void, visible: bool);
    fn rstpd_workspace_set_map_visible(workspace: *mut c_void, visible: bool);
    fn rstpd_workspace_set_pane_visible(workspace: *mut c_void, pane: u32, visible: bool);
    fn rstpd_workspace_set_results_visible(workspace: *mut c_void, visible: bool);
    fn rstpd_workspace_results_position(workspace: *mut c_void) -> i32;
    fn rstpd_workspace_set_results_position(workspace: *mut c_void, position: i32);
    fn rstpd_workspace_height(workspace: *mut c_void) -> i32;
    fn rstpd_workspace_destroy(workspace: *mut c_void);

    fn rstpd_alert(
        parent: *mut c_void,
        text: *const c_char,
        kind: i32,
        buttons: *const *const c_char,
        count: usize,
    ) -> i32;
    fn rstpd_file_dialog(
        parent: *mut c_void,
        mode: i32,
        title: *const c_char,
        initial_dir: *const c_char,
        initial_name: *const c_char,
    ) -> *mut c_char;
    fn rstpd_font_dialog(
        parent: *mut c_void,
        initial: *const RstpdFontC,
        out: *mut RstpdFontC,
    ) -> bool;
    fn rstpd_compare_options_dialog(
        parent: *mut c_void,
        initial: *const RstpdCompareOptionsC,
        out: *mut RstpdCompareOptionsC,
    ) -> bool;
    fn rstpd_clipboard_get_text() -> *mut c_char;
    fn rstpd_clipboard_set_text(text: *const c_char) -> bool;
    fn rstpd_string_free(string: *mut c_char);

    fn rstpd_test_push_alert_response(response: i32);
    fn rstpd_test_clear_alert_responses();
    fn rstpd_test_set_font_dialog_response(accepted: bool, response: *const RstpdFontC);
    fn rstpd_test_font_dialog_initial(out: *mut RstpdFontC) -> bool;
    fn rstpd_test_take_font_dialog_opened() -> bool;
    fn rstpd_test_set_compare_dialog_response(
        accepted: bool,
        response: *const RstpdCompareOptionsC,
    );
    fn rstpd_test_compare_dialog_initial(out: *mut RstpdCompareOptionsC) -> bool;
    fn rstpd_test_take_compare_dialog_opened() -> bool;
}

fn c_text(text: &str) -> CString {
    match CString::new(text) {
        Ok(value) => value,
        Err(_) => CString::new(text.replace('\0', " ")).expect("NUL-free replacement"),
    }
}

fn static_text(text: &str) -> CString {
    CString::new(text).expect("static C string")
}

unsafe fn c_to_string(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

struct VoidCallback {
    handler: Box<dyn FnMut()>,
}
struct WindowCallbacks {
    close: Box<dyn FnMut()>,
    key: Box<dyn FnMut(KeyEvent) -> bool>,
    drop: Option<Box<dyn FnMut(String)>>,
}
struct TabCallbacks {
    select: Box<dyn FnMut(u32, u64)>,
    close: Box<dyn FnMut(u32, u64)>,
    move_: Box<dyn FnMut(u32, u64, u32)>,
    new_: Box<dyn FnMut(u32)>,
    action: Box<dyn FnMut(u32, u64, u32)>,
}
struct MapCallbacks {
    click: Box<dyn FnMut(i32)>,
    scroll: Box<dyn FnMut(i32)>,
}

struct CommandCallback {
    handler: Box<dyn FnMut(u32)>,
}
struct MapCallback {
    handler: Box<dyn FnMut(i32)>,
}
struct TreeCallback {
    handler: Box<dyn FnMut(u64)>,
}
struct OpenFilesCallback {
    handler: Box<dyn FnMut(Vec<PathBuf>)>,
}

extern "C" fn void_dispatch(data: *mut c_void) {
    if let Some(callback) = unsafe { (data as *mut VoidCallback).as_mut() } {
        (callback.handler)();
    }
}

extern "C" fn window_close_dispatch(data: *mut c_void) {
    if let Some(callbacks) = unsafe { (data as *mut WindowCallbacks).as_mut() } {
        (callbacks.close)();
    }
}

extern "C" fn window_key_dispatch(
    data: *mut c_void,
    key_code: u32,
    modifiers: u32,
    characters: *const c_char,
    text_input: bool,
) -> bool {
    if let Some(callbacks) = unsafe { (data as *mut WindowCallbacks).as_mut() } {
        let characters = unsafe { c_to_string(characters) };
        (callbacks.key)(KeyEvent {
            key_code,
            modifiers,
            characters,
            text_input,
        })
    } else {
        false
    }
}

extern "C" fn window_drop_dispatch(data: *mut c_void, text: *const c_char) {
    if let Some(callbacks) = unsafe { (data as *mut WindowCallbacks).as_mut() }
        && let Some(handler) = &mut callbacks.drop
    {
        handler(unsafe { c_to_string(text) });
    }
}

extern "C" fn command_dispatch(data: *mut c_void, command: u32) {
    if let Some(callback) = unsafe { (data as *mut CommandCallback).as_mut() } {
        (callback.handler)(command);
    }
}

extern "C" fn map_dispatch(data: *mut c_void, value: i32) {
    if let Some(callback) = unsafe { (data as *mut MapCallback).as_mut() } {
        (callback.handler)(value);
    }
}

extern "C" fn tab_select_dispatch(data: *mut c_void, pane: u32, id: u64) {
    if let Some(callbacks) = unsafe { (data as *mut TabCallbacks).as_mut() } {
        (callbacks.select)(pane, id);
    }
}

extern "C" fn tab_close_dispatch(data: *mut c_void, pane: u32, id: u64) {
    if let Some(callbacks) = unsafe { (data as *mut TabCallbacks).as_mut() } {
        (callbacks.close)(pane, id);
    }
}

extern "C" fn tab_move_dispatch(data: *mut c_void, pane: u32, id: u64, target: u32) {
    if let Some(callbacks) = unsafe { (data as *mut TabCallbacks).as_mut() } {
        (callbacks.move_)(pane, id, target);
    }
}

extern "C" fn tab_new_dispatch(data: *mut c_void, pane: u32) {
    if let Some(callbacks) = unsafe { (data as *mut TabCallbacks).as_mut() } {
        (callbacks.new_)(pane);
    }
}

extern "C" fn tab_action_dispatch(data: *mut c_void, pane: u32, id: u64, action: u32) {
    if let Some(callbacks) = unsafe { (data as *mut TabCallbacks).as_mut() } {
        (callbacks.action)(pane, id, action);
    }
}

extern "C" fn map_click_dispatch(data: *mut c_void, value: i32) {
    if let Some(callbacks) = unsafe { (data as *mut MapCallbacks).as_mut() } {
        (callbacks.click)(value);
    }
}

extern "C" fn map_scroll_dispatch(data: *mut c_void, value: i32) {
    if let Some(callbacks) = unsafe { (data as *mut MapCallbacks).as_mut() } {
        (callbacks.scroll)(value);
    }
}

extern "C" fn tree_dispatch(data: *mut c_void, index: u64) {
    if let Some(callback) = unsafe { (data as *mut TreeCallback).as_mut() } {
        (callback.handler)(index);
    }
}

extern "C" fn open_files_dispatch(data: *mut c_void, paths: *const *const c_char, count: usize) {
    if let Some(callback) = unsafe { (data as *mut OpenFilesCallback).as_mut() } {
        let mut values = Vec::with_capacity(count);
        for index in 0..count {
            let path = unsafe { *paths.add(index) };
            values.push(PathBuf::from(unsafe { c_to_string(path) }));
        }
        (callback.handler)(values);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub key_code: u32,
    pub modifiers: u32,
    pub characters: String,
    pub text_input: bool,
}

impl KeyEvent {
    pub fn shift(&self) -> bool {
        self.modifiers & MOD_SHIFT != 0
    }
    pub fn control(&self) -> bool {
        self.modifiers & MOD_CONTROL != 0
    }
    pub fn option(&self) -> bool {
        self.modifiers & MOD_OPTION != 0
    }
    pub fn command(&self) -> bool {
        self.modifiers & MOD_COMMAND != 0
    }
}

unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// An Objective-C autorelease pool for code that runs without an AppKit run loop.
///
/// The running application drains a pool for every event, but a `main` that drives
/// AppKit by hand (the GUI test targets) never does, so views and windows that AppKit
/// autoreleased stay alive. Drop the guard on the thread that created it.
pub struct AutoreleasePool {
    pool: *mut c_void,
}

impl AutoreleasePool {
    pub fn new() -> Self {
        Self {
            pool: unsafe { objc_autoreleasePoolPush() },
        }
    }
}

impl Default for AutoreleasePool {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.pool) };
    }
}

pub fn init(test_mode: bool) -> Result<()> {
    if unsafe { rstpd_app_init(test_mode) } {
        Ok(())
    } else {
        Err("Could not initialize AppKit on the main thread.".into())
    }
}

/// Whether AppKit was initialized by `init(true)`, as the GUI tests do.
pub fn is_test_mode() -> bool {
    unsafe { rstpd_app_is_test_mode() }
}

pub fn is_initialized() -> bool {
    unsafe { rstpd_app_is_initialized() }
}

pub fn run<F: FnMut() + 'static>(interval_ms: u32, tick: F) {
    let mut callback = Box::new(VoidCallback {
        handler: Box::new(tick),
    });
    let pointer = (&mut *callback) as *mut VoidCallback as *mut c_void;
    unsafe { rstpd_app_run(interval_ms, void_dispatch, pointer) };
    drop(callback);
}

pub fn stop() {
    unsafe { rstpd_app_stop() };
}

pub fn pump_events() {
    unsafe { rstpd_app_pump_events(4096) };
}

pub fn is_dark_system_appearance() -> bool {
    unsafe { rstpd_app_is_dark_system_appearance() }
}

pub fn hide_app() {
    unsafe { rstpd_app_hide() };
}

pub fn hide_other_apps() {
    unsafe { rstpd_app_hide_others() };
}

pub fn show_all_apps() {
    unsafe { rstpd_app_show_all() };
}

thread_local! {
    static OPEN_FILES: RefCell<Option<Box<OpenFilesCallback>>> = const { RefCell::new(None) };
    static THEME: RefCell<Option<Box<VoidCallback>>> = const { RefCell::new(None) };
}

pub fn set_open_files_handler<F: FnMut(Vec<PathBuf>) + 'static>(handler: F) {
    OPEN_FILES.with(|slot| {
        let mut slot = slot.borrow_mut();
        let callback = Box::new(OpenFilesCallback {
            handler: Box::new(handler),
        });
        *slot = Some(callback);
        let pointer = slot.as_mut().unwrap().as_mut() as *mut OpenFilesCallback as *mut c_void;
        unsafe { rstpd_app_set_open_files_cb(Some(open_files_dispatch), pointer) };
    });
}

pub fn set_theme_handler<F: FnMut() + 'static>(handler: F) {
    THEME.with(|slot| {
        let mut slot = slot.borrow_mut();
        unsafe { rstpd_app_set_theme_cb(None, std::ptr::null_mut()) };
        let callback = Box::new(VoidCallback {
            handler: Box::new(handler),
        });
        *slot = Some(callback);
        let pointer = slot.as_mut().unwrap().as_mut() as *mut VoidCallback as *mut c_void;
        unsafe { rstpd_app_set_theme_cb(Some(void_dispatch), pointer) };
    });
}

pub fn clipboard_text() -> Option<String> {
    let pointer = unsafe { rstpd_clipboard_get_text() };
    if pointer.is_null() {
        return None;
    }
    let text = unsafe { c_to_string(pointer) };
    unsafe { rstpd_string_free(pointer) };
    Some(text)
}

pub fn set_clipboard_text(text: &str) -> bool {
    let text = c_text(text);
    unsafe { rstpd_clipboard_set_text(text.as_ptr()) }
}

pub fn menu_activate_command(command: u32) -> bool {
    unsafe { rstpd_menu_activate_command(command) }
}

pub struct Window {
    raw: NonNull<c_void>,
    destroyed: Cell<bool>,
    callbacks: Box<WindowCallbacks>,
}

impl Window {
    pub fn new<C, K>(
        title: &str,
        width: i32,
        height: i32,
        min_width: i32,
        min_height: i32,
        on_close: C,
        on_key: K,
    ) -> Result<Self>
    where
        C: FnMut() + 'static,
        K: FnMut(KeyEvent) -> bool + 'static,
    {
        let mut callbacks = Box::new(WindowCallbacks {
            close: Box::new(on_close),
            key: Box::new(on_key),
            drop: None,
        });
        let pointer = (&mut *callbacks) as *mut WindowCallbacks as *mut c_void;
        let title = c_text(title);
        let raw = unsafe {
            rstpd_window_new(
                title.as_ptr(),
                width,
                height,
                min_width,
                min_height,
                Some(window_close_dispatch),
                Some(window_key_dispatch),
                pointer,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the native window.")?,
            destroyed: Cell::new(false),
            callbacks,
        })
    }

    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_title(&self, title: &str) {
        let title = c_text(title);
        unsafe { rstpd_window_set_title(self.raw.as_ptr(), title.as_ptr()) };
    }
    pub fn show(&self) {
        unsafe { rstpd_window_show(self.raw.as_ptr()) };
    }
    pub fn present(&self) {
        unsafe { rstpd_window_present(self.raw.as_ptr()) };
    }
    pub fn hide(&self) {
        unsafe { rstpd_window_hide(self.raw.as_ptr()) };
    }
    pub fn destroy(&self) {
        if !self.destroyed.replace(true) {
            unsafe { rstpd_window_destroy(self.raw.as_ptr()) };
        }
    }
    pub fn set_appearance(&self, appearance: Appearance) {
        unsafe { rstpd_window_set_appearance(self.raw.as_ptr(), appearance.code()) };
    }
    pub fn resolve_palette(&self, dark: bool) -> Palette {
        let value = unsafe { rstpd_window_resolve_palette(self.raw.as_ptr(), dark) };
        Palette {
            background: value.background,
            panel: value.panel,
            text: value.text,
            muted: value.muted,
            border: value.border,
            accent: value.accent,
            selection: value.selection,
        }
    }
    pub fn register_file_drop<F: FnMut(String) + 'static>(&mut self, handler: F) {
        self.callbacks.drop = Some(Box::new(handler));
        let pointer = (&mut *self.callbacks) as *mut WindowCallbacks as *mut c_void;
        unsafe {
            rstpd_window_register_file_drop(self.raw.as_ptr(), Some(window_drop_dispatch), pointer)
        };
    }
    pub fn resize(&self, width: i32, height: i32) {
        unsafe { rstpd_window_resize(self.raw.as_ptr(), width, height) };
    }
    pub fn width(&self) -> i32 {
        unsafe { rstpd_window_width(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_window_height(self.raw.as_ptr()) }
    }
    pub fn preferred_height(&self) -> i32 {
        unsafe { rstpd_window_preferred_height(self.raw.as_ptr()) }
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_window_is_visible(self.raw.as_ptr()) }
    }
    pub fn set_host_views(&self, views: &[*mut c_void]) {
        unsafe {
            rstpd_window_set_host_views(self.raw.as_ptr(), views.as_ptr(), views.len());
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerAction {
    Copy = 0,
    SelectAll = 1,
    ZoomReset = 2,
    Close = 3,
}

struct PathCallback {
    handler: Box<dyn FnMut(PathBuf)>,
}

extern "C" fn path_dispatch(data: *mut c_void, path: *const c_char) {
    use std::os::unix::ffi::OsStrExt;
    if path.is_null() {
        return;
    }
    if let Some(callback) = unsafe { (data as *mut PathCallback).as_mut() } {
        let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
        (callback.handler)(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)));
    }
}

/// The separate window that shows a rendered Markdown document.
pub struct MarkdownViewer {
    raw: NonNull<c_void>,
    callback: Box<PathCallback>,
}

impl MarkdownViewer {
    /// `on_open` receives the path of a local file whose link was clicked.
    pub fn new<F: FnMut(PathBuf) + 'static>(on_open: F) -> Result<Self> {
        let mut callback = Box::new(PathCallback {
            handler: Box::new(on_open),
        });
        let pointer = (&mut *callback) as *mut PathCallback as *mut c_void;
        let shell = static_text(include_str!("markdown_viewer.html"));
        let raw =
            unsafe { rstpd_markdown_viewer_new(shell.as_ptr(), Some(path_dispatch), pointer) };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the Markdown viewer window.")?,
            callback,
        })
    }
    /// Starts an empty page whose relative links and images resolve next to `path`.
    pub fn load(&self, path: Option<&std::path::Path>) {
        let path = path.map(|path| c_text(&path.to_string_lossy()));
        let pointer = path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr());
        unsafe { rstpd_markdown_viewer_load(self.raw.as_ptr(), pointer) };
    }
    /// Replaces the page content, keeping the scroll position.
    pub fn set_body(&self, html: &str) {
        unsafe {
            rstpd_markdown_viewer_set_body(self.raw.as_ptr(), html.as_ptr().cast(), html.len())
        };
    }
    pub fn set_title(&self, title: &str) {
        let title = c_text(title);
        unsafe { rstpd_markdown_viewer_set_title(self.raw.as_ptr(), title.as_ptr()) };
    }
    pub fn set_appearance(&self, appearance: Appearance) {
        unsafe {
            rstpd_window_set_appearance(
                rstpd_markdown_viewer_window(self.raw.as_ptr()),
                appearance.code(),
            )
        };
    }
    pub fn present(&self) {
        unsafe { rstpd_window_present(rstpd_markdown_viewer_window(self.raw.as_ptr())) };
    }
    /// Whether the user closed the window; hiding or minimizing it does not count.
    pub fn is_closed(&self) -> bool {
        unsafe { rstpd_markdown_viewer_is_closed(self.raw.as_ptr()) }
    }
    pub fn is_key(&self) -> bool {
        unsafe { rstpd_markdown_viewer_is_key(self.raw.as_ptr()) }
    }
    pub fn perform(&self, action: ViewerAction) {
        unsafe { rstpd_markdown_viewer_perform(self.raw.as_ptr(), action as u32) };
    }
    pub fn test_page_down(&self) {
        unsafe { rstpd_test_markdown_viewer_page_down(self.raw.as_ptr()) };
    }
    pub fn test_eval(&self, script: &str) -> String {
        let script = c_text(script);
        unsafe {
            let raw = rstpd_test_markdown_viewer_eval(self.raw.as_ptr(), script.as_ptr());
            let text = c_to_string(raw);
            rstpd_string_free(raw);
            text
        }
    }
}

impl Drop for MarkdownViewer {
    fn drop(&mut self) {
        unsafe { rstpd_markdown_viewer_destroy(self.raw.as_ptr()) };
        let _ = &self.callback;
    }
}

/// # Safety
/// `view` must be a live AppKit view pointer on the main thread.
pub unsafe fn is_first_responder(view: *mut c_void) -> bool {
    unsafe { rstpd_view_is_first_responder(view) }
}

pub struct MenuBar {
    raw: NonNull<c_void>,
}

impl MenuBar {
    pub fn new() -> Result<Self> {
        let raw = unsafe { rstpd_menubar_new() };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the macOS menu bar.")?,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn add_submenu(&self, title: &str) -> Result<Menu> {
        let title = c_text(title);
        let raw = unsafe { rstpd_menu_add_submenu(self.raw.as_ptr(), title.as_ptr()) };
        Menu::from_raw(raw)
    }
    pub fn install(&self) {
        unsafe { rstpd_app_set_main_menu(self.raw.as_ptr()) };
    }
}

impl Drop for MenuBar {
    fn drop(&mut self) {
        unsafe { rstpd_menubar_release(self.raw.as_ptr()) };
    }
}

pub struct Menu {
    raw: NonNull<c_void>,
}

impl Menu {
    fn from_raw(raw: *mut c_void) -> Result<Self> {
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create a native menu.")?,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn add_item<F>(
        &self,
        title: &str,
        command: u32,
        key_equivalent: &str,
        modifiers: u32,
        checkable: bool,
        activate: F,
    ) -> Result<MenuItem>
    where
        F: FnMut(u32) + 'static,
    {
        let mut callback = Box::new(CommandCallback {
            handler: Box::new(activate),
        });
        let pointer = (&mut *callback) as *mut CommandCallback as *mut c_void;
        let title = c_text(title);
        let key = c_text(key_equivalent);
        let raw = unsafe {
            rstpd_menu_add_item(
                self.raw.as_ptr(),
                title.as_ptr(),
                command,
                key.as_ptr(),
                modifiers,
                checkable,
                Some(command_dispatch),
                pointer,
            )
        };
        let raw = NonNull::new(raw).ok_or("Could not add a native menu item.")?;
        Ok(MenuItem { raw, callback })
    }
    pub fn add_separator(&self) {
        unsafe { rstpd_menu_add_separator(self.raw.as_ptr()) };
    }
    pub fn add_submenu(&self, title: &str) -> Result<Menu> {
        let title = c_text(title);
        let raw = unsafe { rstpd_menu_add_submenu(self.raw.as_ptr(), title.as_ptr()) };
        Menu::from_raw(raw)
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe { rstpd_menu_release(self.raw.as_ptr()) };
    }
}

pub struct MenuItem {
    raw: NonNull<c_void>,
    callback: Box<CommandCallback>,
}

impl MenuItem {
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_checked(&self, checked: bool) {
        unsafe { rstpd_menu_item_set_checked(self.raw.as_ptr(), checked) };
    }
    pub fn is_checked(&self) -> bool {
        unsafe { rstpd_menu_item_is_checked(self.raw.as_ptr()) }
    }
    pub fn activate(&self) {
        unsafe { rstpd_menu_item_activate(self.raw.as_ptr()) };
    }
}

impl Drop for MenuItem {
    fn drop(&mut self) {
        unsafe { rstpd_menu_item_release(self.raw.as_ptr()) };
        let _ = &self.callback;
    }
}

pub struct Toolbar {
    raw: NonNull<c_void>,
    callback: Box<CommandCallback>,
}

impl Toolbar {
    pub fn attach<F>(
        window: &Window,
        buttons: &[crate::toolbar::Button],
        activate: F,
    ) -> Result<Self>
    where
        F: FnMut(u32) + 'static,
    {
        let names: Vec<CString> = buttons.iter().map(|b| c_text(b.name)).collect();
        let tooltips: Vec<CString> = buttons.iter().map(|b| c_text(b.tooltip)).collect();
        let symbols: Vec<CString> = buttons.iter().map(|b| c_text(b.icon)).collect();
        let entries: Vec<RstpdToolbarButtonC> = buttons
            .iter()
            .enumerate()
            .map(|(index, button)| RstpdToolbarButtonC {
                command: button.command as u32,
                name: names[index].as_ptr(),
                tooltip: tooltips[index].as_ptr(),
                sf_symbol: symbols[index].as_ptr(),
                group: button.group,
            })
            .collect();
        let mut callback = Box::new(CommandCallback {
            handler: Box::new(activate),
        });
        let pointer = (&mut *callback) as *mut CommandCallback as *mut c_void;
        let raw = unsafe {
            rstpd_toolbar_attach(
                window.raw(),
                entries.as_ptr(),
                entries.len(),
                Some(command_dispatch),
                pointer,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not attach the native toolbar.")?,
            callback,
        })
    }
    pub fn item_count(&self) -> usize {
        unsafe { rstpd_toolbar_item_count(self.raw.as_ptr()) }
    }
    pub fn item_info(&self, index: usize) -> Option<(String, String, String, u32)> {
        let mut name: *const c_char = std::ptr::null();
        let mut tooltip: *const c_char = std::ptr::null();
        let mut symbol: *const c_char = std::ptr::null();
        let mut command = 0;
        let ok = unsafe {
            rstpd_toolbar_item_info(
                self.raw.as_ptr(),
                index,
                &mut name,
                &mut tooltip,
                &mut symbol,
                &mut command,
            )
        };
        if !ok {
            return None;
        }
        Some((
            unsafe { c_to_string(name) },
            unsafe { c_to_string(tooltip) },
            unsafe { c_to_string(symbol) },
            command,
        ))
    }
    pub fn trigger_item(&self, index: usize) {
        unsafe { rstpd_toolbar_trigger_item(self.raw.as_ptr(), index) };
    }
    pub fn item_has_image(&self, index: usize) -> bool {
        unsafe { rstpd_toolbar_item_has_image(self.raw.as_ptr(), index) }
    }
}

impl Drop for Toolbar {
    fn drop(&mut self) {
        unsafe { rstpd_toolbar_destroy(self.raw.as_ptr()) };
        let _ = &self.callback;
    }
}

#[derive(Clone, Debug, Default)]
pub struct TabSpec {
    pub id: u64,
    pub title: String,
    pub pinned: bool,
    pub selected: bool,
}

pub struct TabBar {
    raw: NonNull<c_void>,
    callbacks: Box<TabCallbacks>,
}

impl TabBar {
    pub fn new<S, C, M, N, A>(
        pane: u32,
        on_select: S,
        on_close: C,
        on_move: M,
        on_new: N,
        on_action: A,
    ) -> Result<Self>
    where
        S: FnMut(u32, u64) + 'static,
        C: FnMut(u32, u64) + 'static,
        M: FnMut(u32, u64, u32) + 'static,
        N: FnMut(u32) + 'static,
        A: FnMut(u32, u64, u32) + 'static,
    {
        let mut callbacks = Box::new(TabCallbacks {
            select: Box::new(on_select),
            close: Box::new(on_close),
            move_: Box::new(on_move),
            new_: Box::new(on_new),
            action: Box::new(on_action),
        });
        let pointer = (&mut *callbacks) as *mut TabCallbacks as *mut c_void;
        let raw = unsafe {
            rstpd_tab_bar_new(
                pane,
                Some(tab_select_dispatch),
                Some(tab_close_dispatch),
                Some(tab_move_dispatch),
                Some(tab_new_dispatch),
                Some(tab_action_dispatch),
                pointer,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the tab strip.")?,
            callbacks,
        })
    }

    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_tabs(&self, tabs: &[TabSpec]) {
        let titles: Vec<CString> = tabs.iter().map(|tab| c_text(&tab.title)).collect();
        let specs: Vec<RstpdTabSpec> = tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| RstpdTabSpec {
                id: tab.id,
                title: titles[index].as_ptr(),
                pinned: tab.pinned,
                selected: tab.selected,
            })
            .collect();
        unsafe { rstpd_tab_bar_set_tabs(self.raw.as_ptr(), specs.as_ptr(), specs.len()) };
    }
    pub fn set_current(&self, id: u64) {
        unsafe { rstpd_tab_bar_set_current(self.raw.as_ptr(), id) };
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_tab_bar_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_tab_bar_is_visible(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_tab_bar_height(self.raw.as_ptr()) }
    }
    pub fn visible_bounds(&self) -> Vec<TabBounds> {
        let mut values = vec![RstpdTabBoundsC::default(); 512];
        let count = unsafe {
            rstpd_tab_bar_visible_bounds(self.raw.as_ptr(), values.as_mut_ptr(), values.len())
        };
        values
            .into_iter()
            .take(count)
            .map(|value| TabBounds {
                id: value.id,
                left: value.left,
                right: value.right,
            })
            .collect()
    }
    pub fn simulate_double_click_empty(&self) {
        unsafe { rstpd_tab_bar_simulate_double_click_empty(self.raw.as_ptr()) };
    }
    pub fn select_index(&self, index: usize) {
        unsafe { rstpd_tab_bar_select_index(self.raw.as_ptr(), index) };
    }
    pub fn context_menu_items(&self, id: u64) -> Vec<(u32, bool)> {
        let mut actions = [0u32; 8];
        let mut enabled = [false; 8];
        let count = unsafe {
            rstpd_tab_bar_context_menu_items(
                self.raw.as_ptr(),
                id,
                actions.as_mut_ptr(),
                enabled.as_mut_ptr(),
                actions.len(),
            )
        };
        (0..count)
            .map(|index| (actions[index], enabled[index]))
            .collect()
    }
    pub fn invoke_context_action(&self, id: u64, action: u32) {
        unsafe { rstpd_tab_bar_invoke_context_action(self.raw.as_ptr(), id, action) };
    }
}

impl Drop for TabBar {
    fn drop(&mut self) {
        unsafe { rstpd_tab_bar_destroy(self.raw.as_ptr()) };
    }
}

pub struct SearchBar {
    raw: NonNull<c_void>,
    callback: Box<CommandCallback>,
}

impl SearchBar {
    pub fn new<F>(enter_find: u32, enter_replace: u32, activate: F) -> Result<Self>
    where
        F: FnMut(u32) + 'static,
    {
        let mut callback = Box::new(CommandCallback {
            handler: Box::new(activate),
        });
        let pointer = (&mut *callback) as *mut CommandCallback as *mut c_void;
        let raw = unsafe {
            rstpd_search_bar_new(Some(command_dispatch), pointer, enter_find, enter_replace)
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the search bar.")?,
            callback,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_search_bar_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_search_bar_is_visible(self.raw.as_ptr()) }
    }
    pub fn set_folder_visible(&self, visible: bool) {
        unsafe { rstpd_search_bar_set_folder_visible(self.raw.as_ptr(), visible) };
    }
    pub fn folder_visible(&self) -> bool {
        unsafe { rstpd_search_bar_folder_visible(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_search_bar_height(self.raw.as_ptr()) }
    }
    pub fn query(&self) -> String {
        unsafe { c_to_string(rstpd_search_bar_query(self.raw.as_ptr())) }
    }
    pub fn set_query(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_search_bar_set_query(self.raw.as_ptr(), text.as_ptr()) };
    }
    pub fn replace(&self) -> String {
        unsafe { c_to_string(rstpd_search_bar_replace(self.raw.as_ptr())) }
    }
    pub fn set_replace(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_search_bar_set_replace(self.raw.as_ptr(), text.as_ptr()) };
    }
    pub fn mode(&self) -> u32 {
        unsafe { rstpd_search_bar_mode(self.raw.as_ptr()) }
    }
    pub fn set_mode(&self, mode: u32) {
        unsafe { rstpd_search_bar_set_mode(self.raw.as_ptr(), mode) };
    }
    pub fn case(&self) -> bool {
        unsafe { rstpd_search_bar_case(self.raw.as_ptr()) }
    }
    pub fn set_case(&self, active: bool) {
        unsafe { rstpd_search_bar_set_case(self.raw.as_ptr(), active) };
    }
    pub fn word(&self) -> bool {
        unsafe { rstpd_search_bar_word(self.raw.as_ptr()) }
    }
    pub fn set_word(&self, active: bool) {
        unsafe { rstpd_search_bar_set_word(self.raw.as_ptr(), active) };
    }
    pub fn directory(&self) -> String {
        unsafe { c_to_string(rstpd_search_bar_directory(self.raw.as_ptr())) }
    }
    pub fn set_directory(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_search_bar_set_directory(self.raw.as_ptr(), text.as_ptr()) };
    }
    pub fn filters(&self) -> String {
        unsafe { c_to_string(rstpd_search_bar_filters(self.raw.as_ptr())) }
    }
    pub fn set_filters(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_search_bar_set_filters(self.raw.as_ptr(), text.as_ptr()) };
    }
    pub fn recursive(&self) -> bool {
        unsafe { rstpd_search_bar_recursive(self.raw.as_ptr()) }
    }
    pub fn set_recursive(&self, active: bool) {
        unsafe { rstpd_search_bar_set_recursive(self.raw.as_ptr(), active) };
    }
    pub fn hidden(&self) -> bool {
        unsafe { rstpd_search_bar_hidden(self.raw.as_ptr()) }
    }
    pub fn set_hidden(&self, active: bool) {
        unsafe { rstpd_search_bar_set_hidden(self.raw.as_ptr(), active) };
    }
    pub fn set_button_enabled(&self, command: usize, enabled: bool) {
        unsafe { rstpd_search_bar_set_button_enabled(self.raw.as_ptr(), command as u32, enabled) };
    }
    pub fn focus_query(&self) {
        unsafe { rstpd_search_bar_focus_query(self.raw.as_ptr()) };
    }
    pub fn select_all_query(&self) {
        unsafe { rstpd_search_bar_select_all_query(self.raw.as_ptr()) };
    }
    pub fn trigger_button(&self, command: usize) {
        unsafe { rstpd_search_bar_trigger_button(self.raw.as_ptr(), command as u32) };
    }
    pub fn query_width(&self) -> i32 {
        unsafe { rstpd_search_bar_query_width(self.raw.as_ptr()) }
    }
    pub fn controls_do_not_overlap(&self) -> bool {
        unsafe { rstpd_search_bar_controls_do_not_overlap(self.raw.as_ptr()) }
    }
}

impl Drop for SearchBar {
    fn drop(&mut self) {
        unsafe { rstpd_search_bar_destroy(self.raw.as_ptr()) };
    }
}

pub struct ComparePane {
    raw: NonNull<c_void>,
    callback: Box<MapCallback>,
}

impl ComparePane {
    pub fn new<F>(tab_bar: &TabBar, editor: &Editor, on_scroll: F) -> Result<Self>
    where
        F: FnMut(i32) + 'static,
    {
        let mut callback = Box::new(MapCallback {
            handler: Box::new(on_scroll),
        });
        let pointer = (&mut *callback) as *mut MapCallback as *mut c_void;
        let raw = unsafe {
            rstpd_compare_pane_new(
                tab_bar.raw(),
                editor.raw_view(),
                Some(map_dispatch),
                pointer,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the editor pane.")?,
            callback,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_top_inset(&self, inset: i32) {
        unsafe { rstpd_compare_pane_set_top_inset(self.raw.as_ptr(), inset) };
    }
    pub fn top_inset(&self) -> i32 {
        unsafe { rstpd_compare_pane_top_inset(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_compare_pane_height(self.raw.as_ptr()) }
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_compare_pane_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_compare_pane_is_visible(self.raw.as_ptr()) }
    }
}

impl Drop for ComparePane {
    fn drop(&mut self) {
        unsafe { rstpd_compare_pane_destroy(self.raw.as_ptr()) };
    }
}

pub struct MapOverlay {
    raw: NonNull<c_void>,
    callbacks: Box<MapCallbacks>,
}

impl MapOverlay {
    pub fn new<C, S>(editor: &Editor, on_click: C, on_scroll: S) -> Result<Self>
    where
        C: FnMut(i32) + 'static,
        S: FnMut(i32) + 'static,
    {
        let mut callbacks = Box::new(MapCallbacks {
            click: Box::new(on_click),
            scroll: Box::new(on_scroll),
        });
        let pointer = (&mut *callbacks) as *mut MapCallbacks as *mut c_void;
        let raw = unsafe {
            rstpd_map_overlay_new(
                editor.raw_view(),
                Some(map_click_dispatch),
                Some(map_scroll_dispatch),
                pointer,
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the document map.")?,
            callbacks,
        })
    }

    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_map_overlay_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_map_overlay_is_visible(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_map_overlay_height(self.raw.as_ptr()) }
    }
}

impl Drop for MapOverlay {
    fn drop(&mut self) {
        unsafe { rstpd_map_overlay_destroy(self.raw.as_ptr()) };
    }
}

pub struct ResultPanel {
    raw: NonNull<c_void>,
    callback: Box<CommandCallback>,
}

impl ResultPanel {
    pub fn new<F>(editor: &Editor, activate: F) -> Result<Self>
    where
        F: FnMut(u32) + 'static,
    {
        let mut callback = Box::new(CommandCallback {
            handler: Box::new(activate),
        });
        let pointer = (&mut *callback) as *mut CommandCallback as *mut c_void;
        let raw =
            unsafe { rstpd_result_panel_new(editor.raw_view(), Some(command_dispatch), pointer) };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the search results panel.")?,
            callback,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_result_panel_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_result_panel_is_visible(self.raw.as_ptr()) }
    }
    pub fn set_title(&self, title: &str) {
        let title = c_text(title);
        unsafe { rstpd_result_panel_set_title(self.raw.as_ptr(), title.as_ptr()) };
    }
    pub fn set_button_enabled(&self, command: usize, enabled: bool) {
        unsafe {
            rstpd_result_panel_set_button_enabled(self.raw.as_ptr(), command as u32, enabled)
        };
    }
    pub fn has_focus(&self) -> bool {
        unsafe { rstpd_result_panel_has_focus(self.raw.as_ptr()) }
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_result_panel_height(self.raw.as_ptr()) }
    }
}

impl Drop for ResultPanel {
    fn drop(&mut self) {
        unsafe { rstpd_result_panel_destroy(self.raw.as_ptr()) };
    }
}

#[derive(Clone, Debug, Default)]
pub struct JsonRow {
    pub parent: Option<usize>,
    pub label: String,
}

pub struct JsonTree {
    raw: NonNull<c_void>,
    callback: Box<TreeCallback>,
}

impl JsonTree {
    pub fn new<F>(on_select: F) -> Result<Self>
    where
        F: FnMut(u64) + 'static,
    {
        let mut callback = Box::new(TreeCallback {
            handler: Box::new(on_select),
        });
        let pointer = (&mut *callback) as *mut TreeCallback as *mut c_void;
        let raw = unsafe { rstpd_json_tree_new(Some(tree_dispatch), pointer) };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the JSON tree.")?,
            callback,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_rows(&self, rows: &[JsonRow], expanded: &[usize], selected: Option<usize>) {
        let labels: Vec<CString> = rows.iter().map(|row| c_text(&row.label)).collect();
        let entries: Vec<RstpdJsonRowC> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| RstpdJsonRowC {
                parent: row.parent.map_or(-1, |parent| parent as i64),
                label: labels[index].as_ptr(),
            })
            .collect();
        let expanded: Vec<u32> = expanded.iter().map(|index| *index as u32).collect();
        unsafe {
            rstpd_json_tree_set_rows(
                self.raw.as_ptr(),
                entries.as_ptr(),
                entries.len(),
                expanded.as_ptr(),
                expanded.len(),
                selected.map_or(-1, |index| index as i64),
            )
        };
    }
    pub fn set_visible(&self, visible: bool) {
        unsafe { rstpd_json_tree_set_visible(self.raw.as_ptr(), visible) };
    }
    pub fn is_visible(&self) -> bool {
        unsafe { rstpd_json_tree_is_visible(self.raw.as_ptr()) }
    }
    pub fn set_sensitive(&self, sensitive: bool) {
        unsafe { rstpd_json_tree_set_sensitive(self.raw.as_ptr(), sensitive) };
    }
    pub fn is_sensitive(&self) -> bool {
        unsafe { rstpd_json_tree_is_sensitive(self.raw.as_ptr()) }
    }
    pub fn selected(&self) -> Option<usize> {
        let index = unsafe { rstpd_json_tree_selected(self.raw.as_ptr()) };
        (index >= 0).then_some(index as usize)
    }
    pub fn expanded(&self) -> Vec<usize> {
        let mut values = vec![0u32; 4096];
        let count = unsafe {
            rstpd_json_tree_expanded(self.raw.as_ptr(), values.as_mut_ptr(), values.len())
        };
        values
            .into_iter()
            .take(count)
            .map(|value| value as usize)
            .collect()
    }
    pub fn expand_index(&self, index: usize) {
        unsafe { rstpd_json_tree_expand_index(self.raw.as_ptr(), index as u64) };
    }
}

impl Drop for JsonTree {
    fn drop(&mut self) {
        unsafe { rstpd_json_tree_destroy(self.raw.as_ptr()) };
    }
}

pub struct StatusBar {
    raw: NonNull<c_void>,
}

impl StatusBar {
    pub fn new() -> Result<Self> {
        let raw = unsafe { rstpd_status_bar_new() };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the status bar.")?,
        })
    }
    pub fn raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
    pub fn set_text(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_status_bar_set_text(self.raw.as_ptr(), text.as_ptr()) };
    }
    pub fn text(&self) -> String {
        unsafe { c_to_string(rstpd_status_bar_text(self.raw.as_ptr())) }
    }
    pub fn set_tooltip(&self, text: &str) {
        let text = c_text(text);
        unsafe { rstpd_status_bar_set_tooltip(self.raw.as_ptr(), text.as_ptr()) };
    }
}

impl Drop for StatusBar {
    fn drop(&mut self) {
        unsafe { rstpd_status_bar_destroy(self.raw.as_ptr()) };
    }
}

pub struct Workspace {
    raw: NonNull<c_void>,
}

impl Workspace {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &Window,
        search: &SearchBar,
        tree: &JsonTree,
        pane0: &ComparePane,
        pane1: &ComparePane,
        map: &MapOverlay,
        results: &ResultPanel,
        status: &StatusBar,
    ) -> Result<Self> {
        let raw = unsafe {
            rstpd_workspace_new(
                window.raw(),
                search.raw(),
                tree.raw(),
                pane0.raw(),
                pane1.raw(),
                map.raw(),
                results.raw(),
                status.raw(),
            )
        };
        Ok(Self {
            raw: NonNull::new(raw).ok_or("Could not create the editor workspace.")?,
        })
    }
    pub fn set_search_visible(&self, visible: bool) {
        unsafe { rstpd_workspace_set_search_visible(self.raw.as_ptr(), visible) };
    }
    pub fn set_tree_visible(&self, visible: bool) {
        unsafe { rstpd_workspace_set_tree_visible(self.raw.as_ptr(), visible) };
    }
    pub fn set_map_visible(&self, visible: bool) {
        unsafe { rstpd_workspace_set_map_visible(self.raw.as_ptr(), visible) };
    }
    pub fn set_pane_visible(&self, pane: usize, visible: bool) {
        unsafe { rstpd_workspace_set_pane_visible(self.raw.as_ptr(), pane as u32, visible) };
    }
    pub fn set_results_visible(&self, visible: bool) {
        unsafe { rstpd_workspace_set_results_visible(self.raw.as_ptr(), visible) };
    }
    pub fn results_position(&self) -> i32 {
        unsafe { rstpd_workspace_results_position(self.raw.as_ptr()) }
    }
    pub fn set_results_position(&self, position: i32) {
        unsafe { rstpd_workspace_set_results_position(self.raw.as_ptr(), position) };
    }
    pub fn height(&self) -> i32 {
        unsafe { rstpd_workspace_height(self.raw.as_ptr()) }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        unsafe { rstpd_workspace_destroy(self.raw.as_ptr()) };
    }
}

pub fn alert(parent: Option<&Window>, text: &str, kind: i32, buttons: &[&str]) -> i32 {
    let text = c_text(text);
    let values: Vec<CString> = buttons.iter().map(|button| c_text(button)).collect();
    let pointers: Vec<*const c_char> = values.iter().map(|value| value.as_ptr()).collect();
    unsafe {
        rstpd_alert(
            parent.map_or(std::ptr::null_mut(), Window::raw),
            text.as_ptr(),
            kind,
            pointers.as_ptr(),
            pointers.len(),
        )
    }
}

pub fn file_dialog(
    parent: Option<&Window>,
    mode: i32,
    title: &str,
    initial_dir: Option<&str>,
    initial_name: Option<&str>,
) -> Option<PathBuf> {
    let title = c_text(title);
    let directory = initial_dir.map(c_text);
    let name = initial_name.map(c_text);
    let pointer = unsafe {
        rstpd_file_dialog(
            parent.map_or(std::ptr::null_mut(), Window::raw),
            mode,
            title.as_ptr(),
            directory
                .as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
            name.as_ref()
                .map_or(std::ptr::null(), |value| value.as_ptr()),
        )
    };
    if pointer.is_null() {
        return None;
    }
    let path = unsafe { c_to_string(pointer) };
    unsafe { rstpd_string_free(pointer) };
    Some(PathBuf::from(path))
}

pub fn font_dialog(parent: Option<&Window>, initial: &EditorFont) -> Option<EditorFont> {
    let initial = font_to_c(initial);
    let mut output = RstpdFontC::default();
    let accepted = unsafe {
        rstpd_font_dialog(
            parent.map_or(std::ptr::null_mut(), Window::raw),
            &initial,
            &mut output,
        )
    };
    if accepted { font_from_c(&output) } else { None }
}

pub fn compare_options_dialog(
    parent: Option<&Window>,
    initial: &crate::comparison::CompareOptions,
) -> Option<crate::comparison::CompareOptions> {
    let initial = compare_options_to_c(initial);
    let mut output = RstpdCompareOptionsC::default();
    let accepted = unsafe {
        rstpd_compare_options_dialog(
            parent.map_or(std::ptr::null_mut(), Window::raw),
            &initial,
            &mut output,
        )
    };
    if accepted {
        Some(compare_options_from_c(&output))
    } else {
        None
    }
}

pub fn font_to_c(font: &EditorFont) -> RstpdFontC {
    let mut value = RstpdFontC::default();
    let bytes = font.family().as_bytes();
    let length = bytes.len().min(value.family.len() - 1);
    value.family[..length].copy_from_slice(&bytes[..length]);
    value.size_hundredths = font.size_hundredths() as i32;
    value
}

pub fn font_from_c(value: &RstpdFontC) -> Option<EditorFont> {
    let end = value
        .family
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(value.family.len());
    let family = std::str::from_utf8(&value.family[..end]).ok()?;
    EditorFont::new(family, u32::try_from(value.size_hundredths).ok()?).ok()
}

pub fn compare_options_to_c(options: &crate::comparison::CompareOptions) -> RstpdCompareOptionsC {
    let mut value = RstpdCompareOptionsC {
        ignore_whitespace: options.ignore_whitespace,
        ignore_case: options.ignore_case,
        ignore_empty_lines: options.ignore_empty_lines,
        detect_moves: options.detect_moves,
        align: options.align,
        ignore_regex: [0; 32769],
    };
    let bytes = options.ignore_regex.as_bytes();
    let length = bytes.len().min(value.ignore_regex.len() - 1);
    value.ignore_regex[..length].copy_from_slice(&bytes[..length]);
    value
}

pub fn compare_options_from_c(value: &RstpdCompareOptionsC) -> crate::comparison::CompareOptions {
    let end = value
        .ignore_regex
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(value.ignore_regex.len());
    crate::comparison::CompareOptions {
        ignore_whitespace: value.ignore_whitespace,
        ignore_case: value.ignore_case,
        ignore_empty_lines: value.ignore_empty_lines,
        detect_moves: value.detect_moves,
        align: value.align,
        ignore_regex: String::from_utf8_lossy(&value.ignore_regex[..end]).into_owned(),
    }
}

pub fn test_push_alert_response(response: i32) {
    unsafe { rstpd_test_push_alert_response(response) };
}

pub fn test_clear_alert_responses() {
    unsafe { rstpd_test_clear_alert_responses() };
}

pub fn test_set_font_dialog_response_parts(family: &str, size_hundredths: i32) {
    let mut value = RstpdFontC::default();
    let bytes = family.as_bytes();
    let length = bytes.len().min(value.family.len() - 1);
    value.family[..length].copy_from_slice(&bytes[..length]);
    value.size_hundredths = size_hundredths;
    unsafe { rstpd_test_set_font_dialog_response(true, &value) };
}

pub fn test_set_font_dialog_response(response: Option<&EditorFont>) {
    match response {
        Some(font) => {
            let value = font_to_c(font);
            unsafe { rstpd_test_set_font_dialog_response(true, &value) };
        }
        None => unsafe { rstpd_test_set_font_dialog_response(false, std::ptr::null()) },
    }
}

pub fn test_font_dialog_initial() -> Option<EditorFont> {
    let mut value = RstpdFontC::default();
    if unsafe { rstpd_test_font_dialog_initial(&mut value) } {
        font_from_c(&value)
    } else {
        None
    }
}

pub fn test_take_font_dialog_opened() -> bool {
    unsafe { rstpd_test_take_font_dialog_opened() }
}

pub fn test_set_compare_dialog_response(response: Option<&crate::comparison::CompareOptions>) {
    match response {
        Some(options) => {
            let value = compare_options_to_c(options);
            unsafe { rstpd_test_set_compare_dialog_response(true, &value) };
        }
        None => unsafe { rstpd_test_set_compare_dialog_response(false, std::ptr::null()) },
    }
}

pub fn test_compare_dialog_initial() -> Option<crate::comparison::CompareOptions> {
    let mut value = RstpdCompareOptionsC::default();
    if unsafe { rstpd_test_compare_dialog_initial(&mut value) } {
        Some(compare_options_from_c(&value))
    } else {
        None
    }
}

pub fn test_take_compare_dialog_opened() -> bool {
    unsafe { rstpd_test_take_compare_dialog_opened() }
}
