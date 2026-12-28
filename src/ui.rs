use crate::{
    cocoa::{self, Appearance, MOD_COMMAND, MOD_OPTION, MOD_SHIFT},
    comparison::{self, CompareOptions, Comparison},
    completion::{self, Api},
    core::{
        self, CaseOp, Difference, EditorFont, Encoding, Eol, JsonNode, LineOp, Result, Search,
        SearchMode,
    },
    editor::{self, DocumentHandle, Editor, Palette, sci::*},
    folder_search::{self, FolderOptions},
    instance,
    languages::{self, Language},
    launch::Request as LaunchRequest,
    monitor::{self, Monitor},
    search_results::{self, Input as SearchInput, Link as ResultLink, Results as SearchResults},
    session::{self, DocumentSnapshot, RecoveryWorker, Session},
    symbols::ShowSymbols,
    toolbar,
    udl::{self, Highlight},
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const NEW: usize = 1001;
const OPEN: usize = 1002;
const SAVE: usize = 1003;
const SAVE_AS: usize = 1004;
const CLOSE: usize = 1005;
const EXIT: usize = 1006;
const UNDO: usize = 1010;
const REDO: usize = 1011;
const CUT: usize = 1012;
const COPY: usize = 1013;
const PASTE: usize = 1014;
const SELECT_ALL: usize = 1015;
const UPPER: usize = 1020;
const LOWER: usize = 1021;
const SORT: usize = 1022;
const SORT_DESC: usize = 1023;
const UNIQUE: usize = 1024;
const TRIM: usize = 1025;
const REMOVE_EMPTY: usize = 1026;
const DUPLICATE: usize = 1027;
const DELETE_LINE: usize = 1028;
const ADD_NEXT: usize = 1029;
const SELECT_MATCHES: usize = 1030;
const FIND: usize = 1040;
const FIND_NEXT: usize = 1041;
const FIND_PREVIOUS: usize = 1042;
const REPLACE: usize = 1043;
const REPLACE_ALL: usize = 1044;
const SPLIT: usize = 1050;
const MAP: usize = 1051;
const WRAP: usize = 1052;
const ZOOM_RESET: usize = 1053;
const EDITOR_FONT: usize = 1054;
const MONITOR_FILES: usize = 1055;
const MARKDOWN_VIEW: usize = 1056;
const THEME_SYSTEM: usize = 1060;
const THEME_LIGHT: usize = 1061;
const THEME_DARK: usize = 1062;
const COMPARE: usize = 1070;
const DIFF_NEXT: usize = 1071;
const DIFF_PREVIOUS: usize = 1072;
const COMPARE_CLEAR: usize = 1073;
const COMPARE_SETTINGS: usize = 1074;
const COMPARE_SELECTION: usize = 1075;
const COMPARE_CLIPBOARD: usize = 1076;
const COMPARE_SAVED: usize = 1077;
const JSON_FORMAT: usize = 1080;
const JSON_COMPACT: usize = 1081;
const JSON_TREE: usize = 1082;
const JSON_REFRESH: usize = 1083;
const EOL_CRLF: usize = 1090;
const EOL_LF: usize = 1091;
const EOL_CR: usize = 1092;
const ABOUT: usize = 1150;
const HIDE: usize = 1100;
const HIDE_OTHERS: usize = 1101;
const SHOW_ALL: usize = 1102;
const SEARCH_CLOSE: usize = 1160;
const COMPLETE: usize = 1161;
const FIND_ALL_CURRENT: usize = 1170;
const FIND_ALL_OPEN: usize = 1171;
const RESULTS_TOGGLE: usize = 1172;
const RESULTS_NEXT: usize = 1173;
const RESULTS_PREVIOUS: usize = 1174;
const RESULTS_CLEAR: usize = 1175;
const RESULTS_CLOSE: usize = 1176;
const RESULTS_CANCEL: usize = 1177;
const RESULTS_ACTIVATE: usize = 1178;
const FIND_FILES: usize = 1179;
const FIND_FILES_RUN: usize = 1180;
const FIND_FOLDER: usize = 1181;
const TAB_PIN: usize = 1182;
const TAB_LEFT: usize = 1183;
const TAB_RIGHT: usize = 1184;
const TAB_SPLIT: usize = 1185;
const TAB_CLONE: usize = 1186;
const SYMBOL_SPACE: usize = 1300;
const SYMBOL_EOL: usize = 1301;
const SYMBOL_NONPRINTING: usize = 1302;
const SYMBOL_CONTROLS: usize = 1303;
const SYMBOL_ALL: usize = 1304;
const SYMBOL_INDENT: usize = 1305;
const SYMBOL_WRAP: usize = 1306;
const TITLE_CASE: usize = 1200;
const SENTENCE_CASE: usize = 1201;
const INVERT_CASE: usize = 1202;
const SORT_IGNORE_CASE: usize = 1210;
const SORT_DESC_IGNORE_CASE: usize = 1211;
const SORT_NATURAL: usize = 1212;
const SORT_NUMERIC: usize = 1213;
const SORT_NUMERIC_DESC: usize = 1214;
const SORT_NUMERIC_COMMA: usize = 1215;
const REVERSE_LINES: usize = 1216;
const UNIQUE_ADJACENT: usize = 1217;
const TRIM_START: usize = 1218;
const TRIM_BOTH: usize = 1219;
const REMOVE_EMPTY_ONLY: usize = 1220;
const JOIN_LINES: usize = 1221;
const IMPORT_LANGUAGE: usize = 1400;
const IMPORT_API: usize = 1401;
const REMOVE_LANGUAGE: usize = 1402;
const PARAMETER_HINT: usize = 1403;
const LANGUAGE_BASE: usize = 2000;
const ENCODING_BASE: usize = 5000;
const REOPEN_BASE: usize = 5200;

const TOOLS: &[toolbar::Button] = &[
    toolbar::Button {
        command: NEW,
        name: "New",
        tooltip: "New document (Cmd+N)",
        icon: "doc.badge.plus",
        group: 0,
    },
    toolbar::Button {
        command: OPEN,
        name: "Open",
        tooltip: "Open file (Cmd+O)",
        icon: "folder",
        group: 0,
    },
    toolbar::Button {
        command: SAVE,
        name: "Save",
        tooltip: "Save document (Cmd+S)",
        icon: "square.and.arrow.down",
        group: 0,
    },
    toolbar::Button {
        command: FIND,
        name: "Find",
        tooltip: "Find and replace (Cmd+F)",
        icon: "magnifyingglass",
        group: 1,
    },
    toolbar::Button {
        command: SPLIT,
        name: "Split",
        tooltip: "Toggle split view (Opt+Cmd+Right)",
        icon: "rectangle.split.2x1",
        group: 2,
    },
    toolbar::Button {
        command: COMPARE,
        name: "Compare",
        tooltip: "Compare active tab with next tab",
        icon: "arrow.left.arrow.right",
        group: 2,
    },
    toolbar::Button {
        command: JSON_TREE,
        name: "JSON tree",
        tooltip: "Toggle JSON tree (Opt+Cmd+T)",
        icon: "list.bullet.indent",
        group: 3,
    },
    toolbar::Button {
        command: MAP,
        name: "Document map",
        tooltip: "Toggle document map",
        icon: "doc.plaintext",
        group: 3,
    },
    toolbar::Button {
        command: MARKDOWN_VIEW,
        name: "MD viewer",
        tooltip: "Open Markdown viewer",
        icon: "doc.richtext",
        group: 4,
    },
];

thread_local! {
    static EVENTS: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}

#[allow(dead_code)]
enum Event {
    Launch(LaunchRequest),
    Command(usize),
    Close,
    Theme,
    NewInPane(usize),
    Tab(usize, u64),
    CloseTab(usize, u64),
    MoveTab(usize, u64, usize),
    PinTab(u64),
    SplitTab(usize, u64),
    CloneTab(usize, u64),
    CompareTabs(u64, u64),
    TabMenu(usize, u64, u32),
    StepTab(usize, u64, bool),
    NextTab(bool),
    OtherPane,
    Escape,
    Tree(usize),
    Focus(usize, u64),
    Changed(usize, u64),
    Style(usize, u64),
    Updated(usize, u64),
    Character(usize, u64, i32),
    Uris(String),
    Map(i32),
    MapScroll(isize),
    CompareScroll(usize, u64, isize),
    ResultActivate(usize),
    Error(String),
}

fn queue(event: Event) {
    EVENTS.with(|events| {
        let mut events = events.borrow_mut();
        if let Event::Updated(pane, id) = &event
            && events
                .iter()
                .any(|old| matches!(old, Event::Updated(p, d) if p == pane && d == id))
        {
            return;
        }
        events.push_back(event);
    });
}

fn message(parent: Option<&cocoa::Window>, text: &str, kind: i32, buttons: &[&str]) -> i32 {
    // `cargo test` also builds the real binary with `gui-tests` (through the self
    // dev-dependency), so outside unit tests only enforce this in AppKit test mode.
    #[cfg(any(test, feature = "gui-tests"))]
    if cfg!(test) || cocoa::is_test_mode() {
        assert!(
            tests::consume_expected_message(),
            "Unexpected native dialog: {text}"
        );
    }
    cocoa::alert(parent, text, kind, buttons)
}

pub fn show_error(error: &str) {
    eprintln!("rstpd: {error}");
    if cocoa::is_initialized() {
        message(None, error, cocoa::ALERT_ERROR, &["Close"]);
    }
}

fn confirm(window: &cocoa::Window, text: &str) -> bool {
    message(
        Some(window),
        text,
        cocoa::ALERT_WARNING,
        &["Cancel", "Continue"],
    ) == 1
}

fn percent_decode(text: &str) -> Result<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let Some(high) = bytes
                .get(index + 1)
                .copied()
                .and_then(|byte| (byte as char).to_digit(16))
            else {
                return Err(format!("Invalid percent escape in dropped file: {text}"));
            };
            let Some(low) = bytes
                .get(index + 2)
                .copied()
                .and_then(|byte| (byte as char).to_digit(16))
            else {
                return Err(format!("Invalid percent escape in dropped file: {text}"));
            };
            output.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    Ok(output)
}

fn parse_dropped_paths(text: &str) -> Vec<Result<PathBuf>> {
    let mut paths = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("file://") {
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            if !rest.starts_with('/') {
                paths.push(Err(format!("Only local file drops are supported: {line}")));
                continue;
            }
            match percent_decode(rest) {
                Ok(bytes) if bytes.contains(&0) => {
                    paths.push(Err(format!("Only local file drops are supported: {line}")))
                }
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(path) => paths.push(Ok(PathBuf::from(path))),
                    Err(error) => paths.push(Err(format!(
                        "Only local file drops are supported: {line}: {error}"
                    ))),
                },
                Err(error) => paths.push(Err(error)),
            }
        } else if line.starts_with('/') {
            paths.push(Ok(PathBuf::from(line)));
        } else {
            paths.push(Err(format!("Only local file drops are supported: {line}")));
        }
    }
    paths
}

fn canonical_destination(path: &Path) -> Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let name = path
                .file_name()
                .ok_or("A destination filename is required.")?;
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            fs::canonicalize(parent)
                .map(|directory| directory.join(name))
                .map_err(|error| format!("{}: {error}", parent.display()))
        }
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn add_menu_item(
    items: &mut Vec<cocoa::MenuItem>,
    menu: &cocoa::Menu,
    command: usize,
    label: &str,
    key: &str,
    modifiers: u32,
    checkable: bool,
) -> Option<usize> {
    let item = menu
        .add_item(
            label,
            command as u32,
            key,
            modifiers,
            checkable,
            |command| {
                queue(Event::Command(command as usize));
            },
        )
        .ok()?;
    items.push(item);
    Some(items.len() - 1)
}

fn menu_item(items: &mut Vec<cocoa::MenuItem>, menu: &cocoa::Menu, command: usize, label: &str) {
    let _ = add_menu_item(items, menu, command, label, "", 0, false);
}

fn submenu(parent: &cocoa::Menu, label: &str) -> Option<cocoa::Menu> {
    parent.add_submenu(label).ok()
}

struct SearchBar {
    view: cocoa::SearchBar,
    folder_visible: bool,
    visible: bool,
}

impl SearchBar {
    fn new() -> Result<Self> {
        Ok(Self {
            view: cocoa::SearchBar::new(FIND_NEXT as u32, REPLACE as u32, |command| {
                queue(Event::Command(command as usize));
            })?,
            folder_visible: false,
            visible: false,
        })
    }
}

struct SearchTask {
    rx: mpsc::Receiver<Result<SearchResults>>,
    cancelled: Arc<AtomicBool>,
    discard: bool,
}
impl Drop for SearchTask {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct ResultPanel {
    view: cocoa::ResultPanel,
    editor: Editor,
    visible: bool,
    data: Option<SearchResults>,
    links: Vec<ResultLink>,
    current: Option<usize>,
    job: Option<SearchTask>,
}
impl ResultPanel {
    fn new() -> Result<Self> {
        let editor = Editor::new()?;
        editor.set_drag_enabled(false);
        editor.set_read_only_text("Use Find All to search the current document or all open tabs.\nDouble-click a result or press Enter to navigate. F4 / Shift+F4: next / previous match.\n")?;
        editor.connect_notify(|notification| {
            if notification.code == SCN_DOUBLECLICK && notification.position >= 0 {
                queue(Event::ResultActivate(notification.position as usize));
            }
        });
        let view = cocoa::ResultPanel::new(&editor, |command| {
            queue(Event::Command(command as usize));
        })?;
        Ok(Self {
            view,
            editor,
            visible: false,
            data: None,
            links: Vec::new(),
            current: None,
            job: None,
        })
    }
    fn has_focus(&self) -> bool {
        self.view.has_focus()
    }
}

struct Document {
    handle: DocumentHandle,
    snapshot: DocumentSnapshot,
    language: usize,
    base_dirty: bool,
    metadata_dirty: bool,
    revision: u64,
    styled_revision: Option<u64>,
    last_edit: Instant,
}

fn document_position(documents: &[Document], id: u64) -> Option<usize> {
    documents.iter().position(|doc| doc.snapshot.id == id)
}

fn pinned_first(documents: &[Document], group: &mut [u64]) {
    group.sort_by_key(|id| {
        !document_position(documents, *id).is_some_and(|index| documents[index].snapshot.pinned)
    });
}

struct CompareResult {
    left: u64,
    right: u64,
    left_rev: u64,
    right_rev: u64,
    generation: u64,
    options: String,
    result: Result<Comparison>,
}
struct JsonResult {
    document: u64,
    revision: u64,
    result: Result<Vec<JsonNode>>,
}
struct HighlightResult {
    document: u64,
    revision: u64,
    language: String,
    result: Result<Highlight>,
}

struct MarkdownResult {
    document: u64,
    revision: u64,
    result: Result<String>,
}
struct MarkdownView {
    window: cocoa::MarkdownViewer,
    document: u64,
    path: Option<PathBuf>,
    title: String,
    /// The revision on screen, or that failed to render.
    shown: Option<u64>,
    rx: Option<mpsc::Receiver<MarkdownResult>>,
}

struct App {
    window: cocoa::Window,
    markdown_view: Option<MarkdownView>,
    menu: cocoa::MenuBar,
    #[allow(dead_code)]
    toolbar: Option<cocoa::Toolbar>,
    tabs: [cocoa::TabBar; 2],
    tab_current: Rc<Cell<u64>>,
    groups: [Vec<u64>; 2],
    status: cocoa::StatusBar,
    search: SearchBar,
    content: cocoa::Workspace,
    results: ResultPanel,
    tree: cocoa::JsonTree,
    map_box: cocoa::MapOverlay,
    editors: [Editor; 2],
    pane_frames: [cocoa::ComparePane; 2],
    pane_ids: [Rc<Cell<u64>>; 2],
    scratch: Editor,
    map: Editor,
    documents: Vec<Document>,
    languages: Vec<Language>,
    completion_api: Vec<Api>,
    primary: usize,
    secondary: Option<usize>,
    focused: usize,
    next_id: u64,
    palette: Palette,
    theme: String,
    editor_font: EditorFont,
    show_symbols: ShowSymbols,
    menu_items: Vec<cocoa::MenuItem>,
    symbol_items: Vec<(usize, usize)>,
    monitor_item: Option<usize>,
    monitor_files: bool,
    monitor: Monitor,
    monitor_busy: bool,
    last_monitor: Instant,
    map_visible: bool,
    tree_visible: bool,
    wrap: bool,
    json_nodes: Vec<JsonNode>,
    json_document: Option<u64>,
    json_due: Option<Instant>,
    json_rx: Option<mpsc::Receiver<JsonResult>>,
    highlight_rx: Option<mpsc::Receiver<HighlightResult>>,
    differences: Vec<Difference>,
    difference: usize,
    comparing: bool,
    compare_options: CompareOptions,
    compare_generation: u64,
    compare_pair: Option<[u64; 2]>,
    compare_selection: Option<[std::ops::Range<usize>; 2]>,
    compare_leading: [usize; 2],
    compare_top: [usize; 2],
    compare_native_row: [usize; 2],
    compare_row: usize,
    compare_aligned: bool,
    compare_rx: Option<mpsc::Receiver<CompareResult>>,
    compare_due: Option<Instant>,
    compare_jump: bool,
    revision: u64,
    recovered_revision: u64,
    recovery_busy: bool,
    recovery: RecoveryWorker,
    last_autosave: Instant,
    recovery_error: Option<String>,
    note: String,
    startup_warning: Option<String>,
    last_zero_match: Option<(u64, usize, String)>,
    exiting: bool,
    _lock: session::SessionLock,
}

fn make_tab_bar(pane: usize) -> Result<cocoa::TabBar> {
    cocoa::TabBar::new(
        pane as u32,
        move |pane, id| queue(Event::Tab(pane as usize, id)),
        move |pane, id| queue(Event::CloseTab(pane as usize, id)),
        move |pane, id, target| queue(Event::MoveTab(pane as usize, id, target as usize)),
        move |pane| queue(Event::NewInPane(pane as usize)),
        move |pane, id, action| queue(Event::TabMenu(pane as usize, id, action)),
    )
}

fn make_compare_pane(
    pane: usize,
    tab_bar: &cocoa::TabBar,
    editor: &Editor,
    id: Rc<Cell<u64>>,
) -> Result<cocoa::ComparePane> {
    cocoa::ComparePane::new(tab_bar, editor, move |delta| {
        queue(Event::CompareScroll(pane, id.get(), delta as isize))
    })
}

impl App {
    #[cfg(any(test, feature = "gui-tests"))]
    fn new(directory: &Path) -> Result<Self> {
        let lock = session::lock_directory(directory)?;
        Self::new_with_lock(directory, lock)
    }

    fn new_with_lock(directory: &Path, lock: session::SessionLock) -> Result<Self> {
        let recovery_path = directory.join("session.json");
        let (session, startup_warning) = session::load_or_quarantine(&recovery_path)?;
        cocoa::set_theme_handler(|| queue(Event::Theme));
        let mut window = cocoa::Window::new(
            "rstpd",
            1280,
            840,
            780,
            480,
            || queue(Event::Close),
            keyboard,
        )?;
        window.register_file_drop(|path| queue(Event::Uris(path)));
        let menu = cocoa::MenuBar::new()?;
        menu.install();
        let toolbar = toolbar::attach(&window, TOOLS, |id| queue(Event::Command(id)));
        let search = SearchBar::new()?;
        let status = cocoa::StatusBar::new()?;
        let tree = cocoa::JsonTree::new(|index| queue(Event::Tree(index as usize)))?;
        let editors = [Editor::new()?, Editor::new()?];
        let pane_ids = [Rc::new(Cell::new(0)), Rc::new(Cell::new(0))];
        for (pane, editor) in editors.iter().enumerate() {
            let id = pane_ids[pane].clone();
            editor.connect_notify(move |n| {
                let document = id.get();
                if document == 0 {
                    return;
                }
                match n.code {
                    SCN_FOCUSIN => queue(Event::Focus(pane, document)),
                    SCN_MODIFIED if n.modification & 3 != 0 => {
                        queue(Event::Changed(pane, document))
                    }
                    SCN_STYLENEEDED => queue(Event::Style(pane, document)),
                    SCN_UPDATEUI | SCN_ZOOM => queue(Event::Updated(pane, document)),
                    SCN_CHARADDED => queue(Event::Character(pane, document, n.ch)),
                    SCN_URIDROPPED => {
                        if let Some(text) = n.text {
                            queue(Event::Uris(text));
                        }
                    }
                    _ => {}
                }
            });
        }
        let tabs = [make_tab_bar(0)?, make_tab_bar(1)?];
        let pane_frames = [
            make_compare_pane(0, &tabs[0], &editors[0], pane_ids[0].clone())?,
            make_compare_pane(1, &tabs[1], &editors[1], pane_ids[1].clone())?,
        ];
        let scratch = Editor::new()?;
        let map = Editor::new()?;
        map.set_can_focus(false);
        map.set_drag_enabled(false);
        let map_box = cocoa::MapOverlay::new(
            &map,
            |y| queue(Event::Map(y)),
            |delta| queue(Event::MapScroll(delta as isize)),
        )?;
        let results = ResultPanel::new()?;
        let content = cocoa::Workspace::new(
            &window,
            &search.view,
            &tree,
            &pane_frames[0],
            &pane_frames[1],
            &map_box,
            &results.view,
            &status,
        )?;
        let mut languages = languages::catalog(&editor::available_lexers());
        for definition in session.custom_languages {
            languages::add_custom(&mut languages, definition)?;
        }
        let mut app = Self {
            window,
            markdown_view: None,
            menu,
            toolbar,
            tabs,
            tab_current: Rc::new(Cell::new(0)),
            groups: Default::default(),
            status,
            search,
            content,
            results,
            tree,
            map_box,
            editors,
            pane_frames,
            pane_ids,
            scratch,
            map,
            documents: Vec::new(),
            languages,
            completion_api: session.completion_api,
            primary: 0,
            secondary: None,
            focused: 0,
            next_id: 1,
            palette: Palette::new(false),
            theme: session.theme,
            editor_font: session.editor_font,
            show_symbols: session.show_symbols,
            menu_items: Vec::new(),
            symbol_items: Vec::new(),
            monitor_item: None,
            monitor_files: session.monitor_files,
            monitor: Monitor::new(),
            monitor_busy: false,
            last_monitor: Instant::now(),
            map_visible: false,
            tree_visible: false,
            wrap: false,
            json_nodes: Vec::new(),
            json_document: None,
            json_due: None,
            json_rx: None,
            highlight_rx: None,
            differences: Vec::new(),
            difference: 0,
            comparing: false,
            compare_options: session.compare_options,
            compare_generation: 0,
            compare_pair: None,
            compare_selection: None,
            compare_leading: [0; 2],
            compare_top: [0; 2],
            compare_native_row: [0; 2],
            compare_row: 0,
            compare_aligned: false,
            compare_rx: None,
            compare_due: None,
            compare_jump: false,
            revision: 0,
            recovered_revision: 0,
            recovery_busy: false,
            recovery: RecoveryWorker::new(recovery_path),
            last_autosave: Instant::now(),
            recovery_error: None,
            note: String::new(),
            startup_warning,
            last_zero_match: None,
            exiting: false,
            _lock: lock,
        };
        app.make_menu();
        app.apply_theme();
        for snapshot in session.documents {
            app.add_document(snapshot)?;
        }
        if !app.documents.is_empty() {
            let original_ids: Vec<_> = app.documents.iter().map(|doc| doc.snapshot.id).collect();
            let active = app.documents[session.active.min(app.documents.len() - 1)]
                .snapshot
                .id;
            if session.pane_documents.iter().any(|group| !group.is_empty()) {
                app.groups = session.pane_documents.map(|group| {
                    group
                        .into_iter()
                        .filter_map(|index| original_ids.get(index).copied())
                        .collect()
                });
                for id in original_ids.iter().copied() {
                    if !app.groups.iter().any(|group| group.contains(&id)) {
                        app.groups[0].push(id);
                    }
                }
                app.primary = original_ids
                    .get(session.pane_selected[0])
                    .and_then(|id| document_position(&app.documents, *id))
                    .unwrap_or(0);
                app.secondary = original_ids
                    .get(session.pane_selected[1])
                    .and_then(|id| document_position(&app.documents, *id));
                app.focused = session.focused_pane.min(1);
            } else {
                app.primary = document_position(&app.documents, active).unwrap_or(0);
                app.secondary = None;
                app.focused = 0;
            }
            app.normalize_groups();
            app.refresh_views()?;
            app.update_tabs();
            app.editor()
                .send(SCI_GOTOPOS, app.documents[app.index()].snapshot.caret, 0);
        }
        if let Some(warning) = app.startup_warning.clone() {
            app.note(warning);
        }
        Ok(app)
    }

    fn index(&self) -> usize {
        if self.focused == 1 {
            self.secondary.unwrap_or(self.primary)
        } else {
            self.primary
        }
    }
    fn editor(&self) -> Editor {
        self.editors[self.focused].clone()
    }
    fn effective_wrap(&self) -> bool {
        self.wrap && !(self.comparing && self.compare_options.align)
    }
    #[cfg(any(test, feature = "gui-tests"))]
    fn pane_documents(&self) -> (u64, Option<u64>) {
        (
            self.documents[self.primary].snapshot.id,
            self.secondary
                .map(|index| self.documents[index].snapshot.id),
        )
    }
    fn partition_tabs(&mut self) {
        for group in &mut self.groups {
            pinned_first(&self.documents, group);
        }
        self.update_tabs();
        self.touch();
    }
    fn move_tab(&mut self, pane: usize, id: u64, requested: usize) -> Result<()> {
        let Some(from) = self.groups[pane].iter().position(|entry| *entry == id) else {
            return Ok(());
        };
        let pinned: Vec<_> = self.groups[pane]
            .iter()
            .map(|id| {
                document_position(&self.documents, *id)
                    .is_some_and(|index| self.documents[index].snapshot.pinned)
            })
            .collect();
        let target = crate::tabs::move_target(&pinned, from, requested.min(pinned.len() - 1))?;
        let id = self.groups[pane].remove(from);
        self.groups[pane].insert(target, id);
        self.update_tabs();
        self.touch();
        Ok(())
    }
    fn pin_tab(&mut self, id: u64) {
        if let Some(doc) = self.documents.iter_mut().find(|doc| doc.snapshot.id == id) {
            doc.snapshot.pinned = !doc.snapshot.pinned;
            self.partition_tabs();
        }
    }
    fn document_dirty(&self, index: usize) -> bool {
        let doc = &self.documents[index];
        self.scratch.attach(&doc.handle);
        doc.base_dirty || doc.metadata_dirty || self.scratch.send(SCI_GETMODIFY, 0, 0) != 0
    }
    fn touch(&mut self) {
        self.revision += 1;
    }
    fn note(&mut self, text: impl Into<String>) {
        self.note = text.into();
        self.update_status();
    }
    fn layout(&self) {
        self.search.view.set_visible(self.search.visible);
        self.search
            .view
            .set_folder_visible(self.search.folder_visible);
        self.content.set_search_visible(self.search.visible);
        self.content.set_tree_visible(self.tree_visible);
        self.content.set_map_visible(self.map_visible);
        self.content.set_pane_visible(1, self.secondary.is_some());
        self.content.set_results_visible(self.results.visible);
        self.tree.set_visible(self.tree_visible);
        self.map_box.set_visible(self.map_visible);
        self.results.view.set_visible(self.results.visible);
    }

    fn make_menu(&mut self) {
        let Ok(menu) = cocoa::MenuBar::new() else {
            self.note("Could not create the macOS menu bar.");
            return;
        };
        self.symbol_items.clear();
        self.menu_items.clear();
        self.monitor_item = None;
        let mut items = Vec::new();
        self.menu = menu;
        let app_menu = self.menu.add_submenu("rstpd").ok();
        if let Some(menu) = &app_menu {
            menu_item(&mut items, menu, ABOUT, "About rstpd");
            add_menu_item(
                &mut items,
                menu,
                EDITOR_FONT,
                "Editor font...",
                ",",
                MOD_COMMAND,
                false,
            );
            menu.add_separator();
            add_menu_item(
                &mut items,
                menu,
                HIDE,
                "Hide rstpd",
                "h",
                MOD_COMMAND,
                false,
            );
            add_menu_item(
                &mut items,
                menu,
                HIDE_OTHERS,
                "Hide Others",
                "h",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            menu_item(&mut items, menu, SHOW_ALL, "Show All");
            menu.add_separator();
            add_menu_item(
                &mut items,
                menu,
                EXIT,
                "Quit rstpd (keep session)",
                "q",
                MOD_COMMAND,
                false,
            );
        }

        let file = self.menu.add_submenu("File").ok();
        if let Some(menu) = &file {
            add_menu_item(&mut items, menu, NEW, "New", "n", MOD_COMMAND, false);
            add_menu_item(&mut items, menu, OPEN, "Open...", "o", MOD_COMMAND, false);
            add_menu_item(&mut items, menu, SAVE, "Save", "s", MOD_COMMAND, false);
            add_menu_item(
                &mut items,
                menu,
                SAVE_AS,
                "Save as...",
                "s",
                MOD_COMMAND | MOD_SHIFT,
                false,
            );
            add_menu_item(
                &mut items,
                menu,
                CLOSE,
                "Close tab",
                "w",
                MOD_COMMAND,
                false,
            );
            menu.add_separator();
            menu_item(&mut items, menu, TAB_PIN, "Pin / unpin tab");
            menu_item(&mut items, menu, TAB_LEFT, "Move tab left");
            menu_item(&mut items, menu, TAB_RIGHT, "Move tab right");
            menu_item(&mut items, menu, TAB_SPLIT, "Open in split view");
            menu_item(&mut items, menu, TAB_CLONE, "Clone to other pane");
        }

        let edit = self.menu.add_submenu("Edit").ok();
        if let Some(menu) = &edit {
            add_menu_item(&mut items, menu, UNDO, "Undo", "z", MOD_COMMAND, false);
            add_menu_item(
                &mut items,
                menu,
                REDO,
                "Redo",
                "z",
                MOD_COMMAND | MOD_SHIFT,
                false,
            );
            menu.add_separator();
            add_menu_item(&mut items, menu, CUT, "Cut", "x", MOD_COMMAND, false);
            add_menu_item(&mut items, menu, COPY, "Copy", "c", MOD_COMMAND, false);
            add_menu_item(&mut items, menu, PASTE, "Paste", "v", MOD_COMMAND, false);
            add_menu_item(
                &mut items,
                menu,
                SELECT_ALL,
                "Select all",
                "a",
                MOD_COMMAND,
                false,
            );
            menu.add_separator();
            add_menu_item(
                &mut items,
                menu,
                ADD_NEXT,
                "Add next occurrence",
                "d",
                MOD_COMMAND,
                false,
            );
            add_menu_item(
                &mut items,
                menu,
                SELECT_MATCHES,
                "Select all occurrences",
                "l",
                MOD_COMMAND | MOD_SHIFT,
                false,
            );
            menu_item(&mut items, menu, COMPLETE, "Completion");
            menu_item(&mut items, menu, PARAMETER_HINT, "Function parameters");
            if let Some(cases) = submenu(menu, "Case conversion") {
                add_menu_item(
                    &mut items,
                    &cases,
                    UPPER,
                    "UPPERCASE",
                    "u",
                    MOD_COMMAND | MOD_SHIFT,
                    false,
                );
                add_menu_item(
                    &mut items,
                    &cases,
                    LOWER,
                    "lowercase",
                    "u",
                    MOD_COMMAND,
                    false,
                );
                for (id, label) in [
                    (TITLE_CASE, "Title Case"),
                    (SENTENCE_CASE, "Sentence case"),
                    (INVERT_CASE, "Invert case"),
                ] {
                    menu_item(&mut items, &cases, id, label);
                }
            }
            if let Some(lines) = submenu(menu, "Line operations") {
                for (id, label) in [
                    (DUPLICATE, "Duplicate selection / line"),
                    (DELETE_LINE, "Delete line"),
                    (SORT, "Sort ascending"),
                    (SORT_DESC, "Sort descending"),
                    (SORT_IGNORE_CASE, "Sort ascending, ignore case"),
                    (SORT_DESC_IGNORE_CASE, "Sort descending, ignore case"),
                    (SORT_NATURAL, "Natural sort (file2 before file10)"),
                    (SORT_NUMERIC, "Numeric sort, decimal point"),
                    (SORT_NUMERIC_DESC, "Numeric sort descending"),
                    (SORT_NUMERIC_COMMA, "Numeric sort, decimal comma"),
                    (REVERSE_LINES, "Reverse line order"),
                    (UNIQUE, "Remove duplicate lines"),
                    (UNIQUE_ADJACENT, "Remove consecutive duplicate lines"),
                    (TRIM, "Trim trailing whitespace"),
                    (TRIM_START, "Trim leading whitespace"),
                    (TRIM_BOTH, "Trim leading and trailing whitespace"),
                    (REMOVE_EMPTY, "Remove empty / whitespace-only lines"),
                    (REMOVE_EMPTY_ONLY, "Remove empty lines only"),
                    (JOIN_LINES, "Join lines"),
                ] {
                    menu_item(&mut items, &lines, id, label);
                }
            }
        }

        let search = self.menu.add_submenu("Search").ok();
        if let Some(menu) = &search {
            add_menu_item(
                &mut items,
                menu,
                FIND,
                "Find / replace",
                "f",
                MOD_COMMAND,
                false,
            );
            add_menu_item(
                &mut items,
                menu,
                FIND_FILES,
                "Find in files...",
                "f",
                MOD_COMMAND | MOD_SHIFT,
                false,
            );
            menu_item(&mut items, menu, FIND_NEXT, "Find next");
            menu_item(&mut items, menu, FIND_PREVIOUS, "Find previous");
            menu_item(&mut items, menu, REPLACE_ALL, "Replace all");
            add_menu_item(
                &mut items,
                menu,
                FIND_ALL_CURRENT,
                "Find all in current document",
                "\r",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            add_menu_item(
                &mut items,
                menu,
                FIND_ALL_OPEN,
                "Find all in all open documents",
                "\r",
                MOD_COMMAND | MOD_SHIFT,
                false,
            );
            menu.add_separator();
            add_menu_item(
                &mut items,
                menu,
                RESULTS_TOGGLE,
                "Search results panel",
                "r",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            menu_item(&mut items, menu, RESULTS_NEXT, "Next search result");
            menu_item(&mut items, menu, RESULTS_PREVIOUS, "Previous search result");
            add_menu_item(
                &mut items,
                menu,
                FIND,
                "Find and replace...",
                "f",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
        }

        let view = self.menu.add_submenu("View").ok();
        if let Some(menu) = &view {
            add_menu_item(
                &mut items,
                menu,
                SPLIT,
                "Toggle split view",
                "\u{f703}",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            menu_item(&mut items, menu, MAP, "Document map");
            menu_item(&mut items, menu, MARKDOWN_VIEW, "Open MD viewer");
            menu_item(&mut items, menu, WRAP, "Word wrap");
            add_menu_item(
                &mut items,
                menu,
                ZOOM_RESET,
                "Reset zoom",
                "0",
                MOD_COMMAND,
                false,
            );
            menu_item(&mut items, menu, EDITOR_FONT, "Editor font...");
            menu.add_separator();
            menu_item(&mut items, menu, THEME_SYSTEM, "Theme: system preference");
            menu_item(&mut items, menu, THEME_LIGHT, "Theme: macOS light");
            menu_item(&mut items, menu, THEME_DARK, "Theme: macOS dark");
            if let Some(index) = add_menu_item(
                &mut items,
                menu,
                MONITOR_FILES,
                "Automatically reload external changes",
                "",
                0,
                true,
            ) {
                items[index].set_checked(self.monitor_files);
                self.monitor_item = Some(index);
            }
            if let Some(symbols) = submenu(menu, "Show symbols") {
                for (id, label) in [
                    (SYMBOL_SPACE, "Show space and tab"),
                    (SYMBOL_EOL, "Show end of line"),
                    (SYMBOL_NONPRINTING, "Show non-printing characters"),
                    (SYMBOL_CONTROLS, "Show control characters & Unicode EOL"),
                    (SYMBOL_ALL, "Show all characters"),
                    (SYMBOL_INDENT, "Show indent guide"),
                    (SYMBOL_WRAP, "Show wrap symbol"),
                ] {
                    if let Some(index) = add_menu_item(&mut items, &symbols, id, label, "", 0, true)
                    {
                        self.symbol_items.push((id, index));
                    }
                }
            }
        }

        let tools = self.menu.add_submenu("Tools").ok();
        if let Some(menu) = &tools {
            menu_item(
                &mut items,
                menu,
                COMPARE,
                "Compare active tab with next tab",
            );
            menu_item(
                &mut items,
                menu,
                COMPARE_SELECTION,
                "Compare selected lines in both panes",
            );
            menu_item(
                &mut items,
                menu,
                COMPARE_CLIPBOARD,
                "Compare with clipboard",
            );
            menu_item(
                &mut items,
                menu,
                COMPARE_SAVED,
                "Compare with last-saved file",
            );
            menu_item(&mut items, menu, COMPARE_SETTINGS, "Compare options...");
            menu_item(&mut items, menu, DIFF_NEXT, "Next difference");
            menu_item(&mut items, menu, DIFF_PREVIOUS, "Previous difference");
            menu_item(&mut items, menu, COMPARE_CLEAR, "Clear compare");
            menu.add_separator();
            add_menu_item(
                &mut items,
                menu,
                JSON_FORMAT,
                "Format JSON / JSON5",
                "j",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            menu_item(&mut items, menu, JSON_COMPACT, "Minify JSON / JSON5");
            add_menu_item(
                &mut items,
                menu,
                JSON_TREE,
                "Toggle live JSON tree",
                "t",
                MOD_COMMAND | MOD_OPTION,
                false,
            );
            menu_item(&mut items, menu, JSON_REFRESH, "Refresh JSON tree");
        }

        let language_menu = self.menu.add_submenu("Language").ok();
        if let Some(menu) = &language_menu {
            if let Some(index) = self
                .languages
                .iter()
                .position(|l| l.name == "Plain text" && l.custom.is_none())
            {
                menu_item(&mut items, menu, LANGUAGE_BASE + index, "Plain text");
            }
            for group in languages::menu_groups(&self.languages) {
                if let Some(group_menu) = submenu(menu, &group.label.replace('&', "")) {
                    for index in group.indices {
                        menu_item(
                            &mut items,
                            &group_menu,
                            LANGUAGE_BASE + index,
                            &self.languages[index].name,
                        );
                    }
                }
            }
            menu.add_separator();
            menu_item(
                &mut items,
                menu,
                IMPORT_LANGUAGE,
                "Import user-defined language XML...",
            );
            menu_item(
                &mut items,
                menu,
                IMPORT_API,
                "Import completion API for current language...",
            );
            menu_item(
                &mut items,
                menu,
                REMOVE_LANGUAGE,
                "Remove current user-defined language",
            );
        }

        let encoding_menu = self.menu.add_submenu("Encoding").ok();
        if let Some(menu) = &encoding_menu {
            let reopen = submenu(menu, "Reopen using encoding (discard edits)...");
            for (group, encodings) in core::encoding_options().chunks(12).enumerate() {
                let label = format!(
                    "{} - {}",
                    encodings.first().unwrap().label(),
                    encodings.last().unwrap().label()
                );
                if let Some(convert) = submenu(menu, &format!("Convert: {label}")) {
                    for (offset, encoding) in encodings.iter().enumerate() {
                        menu_item(
                            &mut items,
                            &convert,
                            ENCODING_BASE + group * 12 + offset,
                            encoding.label(),
                        );
                    }
                }
                if let Some(reopen) = &reopen
                    && let Some(reload) = submenu(reopen, &label)
                {
                    for (offset, encoding) in encodings.iter().enumerate() {
                        menu_item(
                            &mut items,
                            &reload,
                            REOPEN_BASE + group * 12 + offset,
                            encoding.label(),
                        );
                    }
                }
            }
            menu.add_separator();
            for (id, label) in [
                (EOL_CRLF, "Line endings: Windows (CRLF)"),
                (EOL_LF, "Line endings: Unix (LF)"),
                (EOL_CR, "Line endings: Macintosh (CR)"),
            ] {
                menu_item(&mut items, menu, id, label);
            }
        }

        let help = self.menu.add_submenu("Help").ok();
        if let Some(menu) = &help {
            menu_item(&mut items, menu, ABOUT, "About / keyboard help");
        }
        self.menu.install();
        self.menu_items = items;
        self.update_symbol_checks();
    }

    fn update_symbol_checks(&self) {
        for (id, index) in &self.symbol_items {
            let checked = match *id {
                SYMBOL_SPACE => self.show_symbols.whitespace,
                SYMBOL_EOL => self.show_symbols.eol,
                SYMBOL_NONPRINTING => self.show_symbols.non_printing,
                SYMBOL_CONTROLS => self.show_symbols.controls,
                SYMBOL_ALL => self.show_symbols.all_characters(),
                SYMBOL_INDENT => self.show_symbols.indent_guides,
                SYMBOL_WRAP => self.show_symbols.wrap_markers,
                _ => unreachable!(),
            };
            self.menu_items[*index].set_checked(checked);
        }
    }
    fn apply_symbols(&self) {
        for editor in &self.editors {
            editor.show_symbols(self.show_symbols, self.palette);
        }
        self.update_symbol_checks();
    }

    fn appearance(&self) -> Appearance {
        match self.theme.as_str() {
            "dark" => Appearance::Dark,
            "light" => Appearance::Light,
            _ => Appearance::System,
        }
    }

    fn apply_theme(&mut self) {
        let dark = match self.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => cocoa::is_dark_system_appearance(),
        };
        self.window.set_appearance(self.appearance());
        if let Some(view) = &self.markdown_view {
            view.window.set_appearance(self.appearance());
        }
        self.palette = Palette::new(dark);
        let native = self.window.resolve_palette(dark);
        self.palette.background = native.background;
        self.palette.panel = native.panel;
        self.palette.text = native.text;
        self.palette.muted = native.muted;
        self.palette.border = native.border;
        self.palette.accent = native.accent;
        self.palette.selection = native.selection;
        if !self.documents.is_empty() {
            for (pane, index) in [(0, Some(self.primary)), (1, self.secondary)] {
                if let Some(index) = index {
                    self.editors[pane].theme_with_font(
                        &self.languages[self.documents[index].language],
                        self.palette,
                        &self.editor_font,
                    );
                }
            }
            self.configure_map();
        }
        self.apply_symbols();
        self.theme_results();
    }

    fn choose_editor_font(&self) -> Result<Option<EditorFont>> {
        Ok(cocoa::font_dialog(Some(&self.window), &self.editor_font))
    }

    fn set_editor_font(&mut self, font: EditorFont) {
        self.editor_font = font;
        for editor in &self.editors {
            editor.send(SCI_SETZOOM, 0, 0);
        }
        self.apply_theme();
        if self.compare_aligned {
            self.align_compare_row(self.compare_row);
        }
        self.touch();
        self.note(format!(
            "Default editor font: {}, {} pt.",
            self.editor_font.family(),
            f64::from(self.editor_font.size_hundredths()) / 100.0
        ));
    }

    fn add_document(&mut self, mut snapshot: DocumentSnapshot) -> Result<()> {
        if self.documents.len() >= 256 {
            return Err("At most 256 tabs can be open.".into());
        }
        let handle = self.scratch.create_document()?;
        let language = self
            .languages
            .iter()
            .position(|l| l.name == snapshot.language)
            .unwrap_or(0);
        self.scratch.attach(&handle);
        self.scratch.set_text(&snapshot.text)?;
        self.scratch
            .send(SCI_SETEOLMODE, snapshot.eol.scintilla(), 0);
        self.scratch.language_with_font(
            &self.languages[language],
            self.palette,
            &self.editor_font,
        )?;
        snapshot.id = self.next_id;
        self.next_id += 1;
        snapshot.text.clear();
        let dirty = snapshot.dirty;
        self.groups[self.focused].push(snapshot.id);
        self.documents.push(Document {
            handle,
            snapshot,
            language,
            base_dirty: dirty,
            metadata_dirty: false,
            revision: 0,
            styled_revision: None,
            last_edit: Instant::now(),
        });
        if self.documents.len() == 1 {
            self.refresh_views()?;
        }
        self.partition_tabs();
        self.switch(self.documents.len() - 1)?;
        self.touch();
        Ok(())
    }

    fn new_document(&mut self) -> Result<()> {
        if self.comparing {
            self.clear_compare();
        }
        self.add_document(DocumentSnapshot {
            id: 0,
            title: format!("Untitled {}", self.next_id),
            path: None,
            text: String::new(),
            encoding: Encoding::Utf8,
            eol: Eol::Lf,
            language: "Plain text".into(),
            dirty: false,
            pinned: false,
            disk_hash: None,
            caret: 0,
        })
    }

    fn switch(&mut self, index: usize) -> Result<()> {
        if index >= self.documents.len() {
            return Err("This tab is no longer open.".into());
        }
        let id = self.documents[index].snapshot.id;
        if !self.groups[self.focused].contains(&id) {
            let other = 1 - self.focused;
            if !self.groups[other].contains(&id) {
                return Err("This document has no open view.".into());
            }
            self.focus_pane(other);
        }
        if self.index() == index && self.pane_ids[self.focused].get() == id {
            self.editor().focus();
            return Ok(());
        }
        if self.comparing && index != self.index() {
            self.clear_compare();
        }
        if self.focused == 1 && self.secondary.is_some() {
            self.secondary = Some(index);
        } else {
            self.primary = index;
            self.focused = 0;
        }
        self.refresh_views()?;
        self.editor()
            .send(SCI_GOTOPOS, self.documents[index].snapshot.caret, 0);
        self.update_tabs();
        self.update_status();
        self.editor().focus();
        self.touch();
        if self.tree_visible {
            self.schedule_json();
        }
        Ok(())
    }

    fn focus_pane(&mut self, pane: usize) {
        if pane > 1 || (pane == 1 && self.secondary.is_none()) {
            return;
        }
        if self.focused != pane {
            self.focused = pane;
            self.configure_map();
            self.update_tabs();
            self.update_status();
            self.touch();
            if self.tree_visible {
                self.schedule_json();
            }
        }
        self.editor().focus();
    }

    fn normalize_groups(&mut self) {
        for group in &mut self.groups {
            let mut seen = HashSet::new();
            group
                .retain(|id| seen.insert(*id) && document_position(&self.documents, *id).is_some());
            pinned_first(&self.documents, group);
        }
        if self.groups[0].is_empty() {
            self.groups.swap(0, 1);
            self.primary = self.secondary.unwrap_or(0);
            self.focused = 0;
        }
        let first = |pane: usize| {
            self.groups[pane]
                .first()
                .and_then(|id| document_position(&self.documents, *id))
        };
        if !self
            .documents
            .get(self.primary)
            .is_some_and(|doc| self.groups[0].contains(&doc.snapshot.id))
        {
            self.primary = first(0).unwrap_or(0);
        }
        if self.groups[1].is_empty() {
            self.secondary = None;
            self.focused = 0;
        } else if !self
            .secondary
            .and_then(|index| self.documents.get(index))
            .is_some_and(|doc| self.groups[1].contains(&doc.snapshot.id))
        {
            self.secondary = first(1);
        }
    }

    fn refresh_views(&mut self) -> Result<()> {
        for (pane, index) in [(0, Some(self.primary)), (1, self.secondary)] {
            if let Some(index) = index {
                let doc = &self.documents[index];
                self.pane_ids[pane].set(doc.snapshot.id);
                self.editors[pane].attach(&doc.handle);
                self.editors[pane].language_with_font(
                    &self.languages[doc.language],
                    self.palette,
                    &self.editor_font,
                )?;
                self.editors[pane].send(SCI_SETEOLMODE, doc.snapshot.eol.scintilla(), 0);
                self.editors[pane].send(SCI_SETWRAPMODE, self.effective_wrap() as usize, 0);
            } else {
                self.pane_ids[pane].set(0);
            }
        }
        self.apply_symbols();
        self.configure_map();
        self.layout();
        Ok(())
    }

    fn split_tab(&mut self, id: u64) -> Result<()> {
        self.transfer_tab(id, false)
    }

    fn transfer_tab(&mut self, id: u64, clone: bool) -> Result<()> {
        let index = self
            .documents
            .iter()
            .position(|doc| doc.snapshot.id == id)
            .ok_or("This tab is no longer open.")?;
        self.clear_compare();
        let source = self.focused;
        if !self.groups[source].contains(&id) {
            return Err("This tab is outside the source pane.".into());
        }
        let other = 1 - source;
        if !clone && self.groups[source].len() == 1 {
            self.new_document()?;
        }
        if !self.groups[other].contains(&id) {
            self.groups[other].push(id);
            pinned_first(&self.documents, &mut self.groups[other]);
        }
        if !clone {
            self.groups[source].retain(|entry| *entry != id);
            if self.index() == index {
                let replacement = self.groups[source]
                    .first()
                    .and_then(|id| document_position(&self.documents, *id))
                    .ok_or("The source pane has no remaining tab.")?;
                if source == 0 {
                    self.primary = replacement;
                } else {
                    self.secondary = Some(replacement);
                }
            }
        }
        if other == 1 {
            self.secondary = Some(index);
        } else {
            self.primary = index;
        }
        self.focused = other;
        self.refresh_views()?;
        self.editors[other].send(SCI_GOTOPOS, self.documents[index].snapshot.caret, 0);
        self.update_tabs();
        self.update_status();
        self.editor().focus();
        self.touch();
        Ok(())
    }

    fn compare_tabs(&mut self, current: u64, target: u64) -> Result<()> {
        let left = self
            .documents
            .iter()
            .position(|doc| doc.snapshot.id == current)
            .ok_or("The current document is no longer open.")?;
        let right = self
            .documents
            .iter()
            .position(|doc| doc.snapshot.id == target)
            .ok_or("This tab is no longer open.")?;
        self.begin_compare(left, right, None)
    }

    fn configure_map(&self) {
        if self.documents.is_empty() {
            return;
        }
        let doc = &self.documents[self.index()];
        self.map.attach(&doc.handle);
        self.map.theme_with_font(
            &self.languages[doc.language],
            self.palette,
            &self.editor_font,
        );
        for style in 0..256 {
            self.map.send(SCI_STYLESETSIZEFRACTIONAL, style, 200);
        }
        for margin in 0..5 {
            self.map.send(SCI_SETMARGINWIDTHN, margin, 0);
        }
        for (message, value) in [
            (SCI_SETCARETWIDTH, 0),
            (SCI_SETCARETLINEVISIBLE, 0),
            (SCI_SETHSCROLLBAR, 0),
            (SCI_SETVSCROLLBAR, 0),
            (SCI_SETWRAPMODE, 0),
        ] {
            self.map.send(message, value, 0);
        }
        self.update_map_view();
    }

    fn update_map_view(&self) {
        if !self.map_visible {
            return;
        }
        let editor = self.editor();
        let first = editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0) as usize;
        let count = editor.send(SCI_LINESONSCREEN, 0, 0).max(1) as usize;
        let first_line = editor.send(SCI_DOCLINEFROMVISIBLE, first, 0).max(0) as usize;
        let last_line = editor.send(SCI_DOCLINEFROMVISIBLE, first + count, 0);
        let start = editor.send(SCI_POSITIONFROMLINE, first_line, 0).max(0) as usize;
        let end = if last_line < 0 {
            editor.length()
        } else {
            let position = editor.send(SCI_POSITIONFROMLINE, last_line as usize, 0);
            if position < 0 {
                editor.length()
            } else {
                position as usize
            }
        };
        self.map.send(SCI_SETSEL, start, end as isize);
        self.map.send(SCI_SCROLLCARET, 0, 0);
    }

    fn update_tabs(&self) {
        let current = self
            .documents
            .get(self.index())
            .map(|doc| doc.snapshot.id)
            .unwrap_or(0);
        self.tab_current.set(current);
        for pane in 0..2 {
            let selected = if pane == 0 {
                Some(self.primary)
            } else {
                self.secondary
            }
            .and_then(|index| self.documents.get(index))
            .map(|doc| doc.snapshot.id);
            let mut specs = Vec::new();
            for id in &self.groups[pane] {
                let Some(index) = document_position(&self.documents, *id) else {
                    continue;
                };
                let doc = &self.documents[index];
                specs.push(cocoa::TabSpec {
                    id: *id,
                    title: format!(
                        "{}{}{}",
                        if doc.snapshot.pinned { "[Pinned] " } else { "" },
                        doc.snapshot.title,
                        if doc.snapshot.dirty { " *" } else { "" }
                    ),
                    pinned: doc.snapshot.pinned,
                    selected: selected == Some(*id),
                });
            }
            self.tabs[pane].set_tabs(&specs);
            self.tabs[pane].set_current(current);
        }
        if let Some(doc) = self.documents.get(self.index()) {
            self.window.set_title(&format!(
                "{}{} - rstpd",
                doc.snapshot.title,
                if doc.snapshot.dirty { " *" } else { "" }
            ));
        }
    }

    fn update_status(&self) {
        if self.documents.is_empty() {
            return;
        }
        let doc = &self.documents[self.index()];
        let editor = self.editor();
        let line = editor.send(SCI_LINEFROMPOSITION, editor.position(), 0) + 1;
        let column = editor.send(SCI_GETCOLUMN, editor.position(), 0) + 1;
        let characters = match editor.character_counts() {
            Ok(counts) => counts.to_string(),
            Err(error) => format!("Character count unavailable: {error}"),
        };
        let state = if self.recovery_error.is_some() {
            "RECOVERY FAILED"
        } else if self.recovery_busy {
            "Backing up..."
        } else if self.recovered_revision == self.revision {
            "Session backed up"
        } else {
            "Recovery pending"
        };
        let text = format!(
            "Ln {line}, Col {column}   |   {characters}   |   {} selections   |   {}   |   {}   {}   |   {state}   {}",
            editor.send(SCI_GETSELECTIONS, 0, 0),
            self.languages[doc.language].name,
            doc.snapshot.encoding.label(),
            doc.snapshot.eol.label(),
            self.recovery_error.as_deref().unwrap_or(&self.note)
        );
        self.status.set_text(&text);
        self.status.set_tooltip(&text);
    }

    fn open_path(&mut self, path: &Path, encoding: Option<&Encoding>) -> Result<()> {
        let path = fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Some(index) = self
            .documents
            .iter()
            .position(|doc| doc.snapshot.path.as_ref() == Some(&path))
        {
            return self.switch(index);
        }
        let bytes = session::read_bounded(&path, core::MAX_DOCUMENT_BYTES)?;
        let oem = Encoding::Legacy("IBM437".into());
        let fallback = if encoding.is_none()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("nfo"))
            && std::str::from_utf8(&bytes).is_err()
            && !bytes.starts_with(b"\xff\xfe")
            && !bytes.starts_with(b"\xfe\xff")
            && !bytes.starts_with(b"\0\0\xfe\xff")
        {
            Some(&oem)
        } else {
            encoding
        };
        let (text, encoding) = core::decode(&bytes, fallback)?;
        let utf16_note = if fallback.is_none()
            && matches!(encoding, Encoding::Utf8 | Encoding::Legacy(_))
        {
            core::bomless_utf16_hint(&bytes).map(|hint| {
                format!(
                    "No Unicode BOM: opened as {}, but the bytes look like {}; Encoding > Reopen can change this.",
                    encoding.label(),
                    hint.label()
                )
            })
        } else {
            None
        };
        let assumed = matches!(&encoding, Encoding::Legacy(name) if name == "windows-1252");
        let eol = Eol::detect(&text);
        let language = languages::detect(&path, &self.languages);
        self.add_document(DocumentSnapshot {
            id: 0,
            title: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            path: Some(path),
            text,
            encoding,
            eol,
            language: self.languages[language].name.clone(),
            dirty: false,
            pinned: false,
            disk_hash: Some(session::fingerprint(&bytes)),
            caret: 0,
        })?;
        if let Some(note) = utf16_note {
            self.note(note);
        } else if assumed {
            self.note("No Unicode BOM / valid UTF-8: opened as Windows-1252; Encoding > Reopen can change this.");
        }
        Ok(())
    }

    fn dialog(&self, save: bool) -> Result<Option<PathBuf>> {
        let (title, mode) = if save {
            ("Save document", cocoa::FILE_SAVE)
        } else {
            ("Open file", cocoa::FILE_OPEN)
        };
        let mut initial_dir = None;
        let mut initial_name = None;
        if save {
            let doc = &self.documents[self.index()].snapshot;
            if let Some(path) = &doc.path {
                initial_dir = path
                    .parent()
                    .map(|path| path.to_string_lossy().into_owned());
                initial_name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned());
            } else {
                initial_name = Some(doc.title.clone());
            }
        }
        Ok(cocoa::file_dialog(
            Some(&self.window),
            mode,
            title,
            initial_dir.as_deref(),
            initial_name.as_deref(),
        ))
    }

    fn save_to(&mut self, path: &Path, save_as: bool) -> Result<()> {
        let index = self.index();
        let canonical = canonical_destination(path)?;
        if self
            .documents
            .iter()
            .enumerate()
            .any(|(i, doc)| i != index && doc.snapshot.path.as_ref() == Some(&canonical))
        {
            return Err(
                "This path is already open in another tab. Save to a different path.".into(),
            );
        }
        let text = self.editor().text()?;
        let bytes = self.documents[index].snapshot.encoding.encode(&text)?;
        session::atomic_write(path, &bytes)?;
        let doc = &mut self.documents[index];
        let was_unnamed = doc.snapshot.path.is_none();
        doc.snapshot.path = Some(
            fs::canonicalize(path)
                .map_err(|e| format!("Saved, but could not resolve its path: {e}"))?,
        );
        doc.snapshot.title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        doc.snapshot.disk_hash = Some(session::fingerprint(&bytes));
        doc.snapshot.dirty = false;
        doc.base_dirty = false;
        doc.metadata_dirty = false;
        if was_unnamed || save_as {
            doc.language = languages::detect(path, &self.languages);
            doc.snapshot.language = self.languages[doc.language].name.clone();
            doc.styled_revision = None;
        }
        self.editor().send(SCI_SETSAVEPOINT, 0, 0);
        self.touch();
        self.refresh_views()?;
        self.update_tabs();
        self.note("Saved.");
        Ok(())
    }

    fn save_document(&mut self, save_as: bool) -> Result<bool> {
        let index = self.index();
        let path = if save_as || self.documents[index].snapshot.path.is_none() {
            let Some(path) = self.dialog(true)? else {
                return Ok(false);
            };
            path
        } else {
            self.documents[index].snapshot.path.clone().unwrap()
        };
        if self.documents[index].snapshot.path.as_ref() == Some(&canonical_destination(&path)?) {
            let current = if path.try_exists().map_err(|e| e.to_string())? {
                Some(session::fingerprint(&session::read_bounded(
                    &path,
                    core::MAX_DOCUMENT_BYTES,
                )?))
            } else {
                None
            };
            if current != self.documents[index].snapshot.disk_hash
                && !confirm(
                    &self.window,
                    "The file changed or was deleted outside rstpd. Overwrite the external version?",
                )
            {
                return Ok(false);
            }
        }
        self.save_to(&path, save_as)?;
        Ok(true)
    }

    fn close_document(&mut self) -> Result<()> {
        let index = self.index();
        let id = self.documents[index].snapshot.id;
        if self.groups[1 - self.focused].contains(&id) {
            self.clear_compare();
            self.groups[self.focused].retain(|entry| *entry != id);
            self.normalize_groups();
            self.refresh_views()?;
            self.update_tabs();
            self.update_status();
            self.editor().focus();
            self.touch();
            if self.tree_visible {
                self.schedule_json();
            }
            return Ok(());
        }
        if self.document_dirty(index) {
            match message(
                Some(&self.window),
                "Save this document before closing its tab?\n\nDiscard removes its edits and recovery copy. Close the app instead to keep every tab without choosing filenames.",
                cocoa::ALERT_WARNING,
                &["Cancel", "Discard", "Save"],
            ) {
                2 => {
                    if !self.save_document(false)? {
                        return Ok(());
                    }
                }
                1 => {}
                _ => return Ok(()),
            }
        }
        self.remove_document(index)
    }

    fn remove_document(&mut self, index: usize) -> Result<()> {
        self.clear_compare();
        if self.documents.len() == 1 {
            self.new_document()?;
        }
        let closed = self.documents.remove(index);
        for group in &mut self.groups {
            group.retain(|id| *id != closed.snapshot.id);
        }
        if self
            .results
            .data
            .as_ref()
            .is_some_and(|data| data.files.iter().any(|file| file.id == closed.snapshot.id))
        {
            self.results
                .view
                .set_title("A result document was closed - rerun Find All to refresh.");
        }
        self.primary = if self.primary > index {
            self.primary - 1
        } else {
            self.primary.min(self.documents.len() - 1)
        };
        self.secondary = self.secondary.and_then(|i| {
            if i == index {
                None
            } else {
                Some(if i > index { i - 1 } else { i })
            }
        });
        self.normalize_groups();
        if self.secondary.is_none() {
            self.focused = 0;
            self.editors[1].attach(&self.documents[self.primary].handle);
        }
        self.refresh_views()?;
        self.json_document = None;
        self.json_nodes.clear();
        self.tree.set_rows(&[], &[], None);
        self.touch();
        self.update_tabs();
        self.update_status();
        if self.tree_visible {
            self.schedule_json();
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<Session> {
        let documents = self
            .documents
            .iter()
            .map(|doc| {
                self.scratch.attach(&doc.handle);
                let mut snapshot = doc.snapshot.clone();
                snapshot.text = self.scratch.text()?;
                if self.pane_ids[self.focused].get() == snapshot.id {
                    snapshot.caret = self.editor().position();
                }
                snapshot.dirty = doc.base_dirty
                    || doc.metadata_dirty
                    || self.scratch.send(SCI_GETMODIFY, 0, 0) != 0;
                Ok(snapshot)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Session {
            version: session::SESSION_VERSION,
            documents,
            active: self.index(),
            theme: self.theme.clone(),
            editor_font: self.editor_font.clone(),
            show_symbols: self.show_symbols,
            monitor_files: self.monitor_files,
            compare_options: self.compare_options.clone(),
            custom_languages: self
                .languages
                .iter()
                .filter_map(|l| l.custom.as_deref().cloned())
                .collect(),
            completion_api: self.completion_api.clone(),
            pane_documents: self.groups.clone().map(|group| {
                group
                    .into_iter()
                    .filter_map(|id| document_position(&self.documents, id))
                    .collect()
            }),
            pane_selected: [self.primary, self.secondary.unwrap_or(0)],
            focused_pane: self.focused,
        })
    }

    fn poll_monitor(&mut self) {
        while let Ok(changes) = self.monitor.rx.try_recv() {
            self.monitor_busy = false;
            if self.monitor_files {
                for change in changes {
                    if let Err(error) = self.apply_external_change(change) {
                        self.note(format!("External file monitoring: {error}"));
                    }
                }
            }
        }
        if !self.monitor_files
            || self.monitor_busy
            || self.last_monitor.elapsed() < Duration::from_secs(1)
        {
            return;
        }
        self.last_monitor = Instant::now();
        let requests = self
            .documents
            .iter()
            .filter_map(|doc| {
                Some(monitor::Request {
                    id: doc.snapshot.id,
                    path: doc.snapshot.path.clone()?,
                    known_hash: doc.snapshot.disk_hash,
                    encoding: doc.snapshot.encoding.clone(),
                })
            })
            .collect();
        match self.monitor.submit(requests) {
            Ok(()) => self.monitor_busy = true,
            Err(error) => self.note(format!("External file monitoring: {error}")),
        }
    }

    fn apply_external_change(&mut self, change: monitor::Change) -> Result<()> {
        let Some(index) = self.documents.iter().position(|doc| {
            doc.snapshot.id == change.id
                && doc.snapshot.path.as_ref() == Some(&change.path)
                && doc.snapshot.disk_hash == change.baseline_hash
        }) else {
            return Ok(());
        };
        let snapshot = change.result?;
        if self.document_dirty(index)
            && !confirm(
                &self.window,
                &format!(
                    "{} changed outside rstpd.\n\nReload it and discard this tab's unsaved edits? Cancel keeps your edits and the original save-conflict check.",
                    change.path.display()
                ),
            )
        {
            self.note("External change not reloaded; unsaved edits are preserved.");
            return Ok(());
        }
        let views: Vec<_> = self
            .editors
            .iter()
            .enumerate()
            .filter(|(pane, _)| self.pane_ids[*pane].get() == change.id)
            .map(|(pane, editor)| {
                (
                    pane,
                    (0..editor.send(SCI_GETSELECTIONS, 0, 0).max(1) as usize)
                        .map(|selection| {
                            (
                                editor.send(SCI_GETSELECTIONNANCHOR, selection, 0).max(0) as usize,
                                editor.send(SCI_GETSELECTIONNCARET, selection, 0).max(0) as usize,
                            )
                        })
                        .collect::<Vec<_>>(),
                    editor.send(SCI_GETMAINSELECTION, 0, 0).max(0) as usize,
                    editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize,
                    editor.send(SCI_GETXOFFSET, 0, 0),
                )
            })
            .collect();
        let boundary = |position: usize| {
            let mut position = position.min(snapshot.text.len());
            while !snapshot.text.is_char_boundary(position) {
                position -= 1;
            }
            position
        };
        self.scratch.attach(&self.documents[index].handle);
        self.scratch.set_text(&snapshot.text)?;
        let doc = &mut self.documents[index];
        doc.snapshot.encoding = snapshot.encoding;
        doc.snapshot.eol = snapshot.eol;
        doc.snapshot.disk_hash = Some(snapshot.hash);
        doc.snapshot.dirty = false;
        doc.snapshot.caret = boundary(doc.snapshot.caret);
        doc.base_dirty = false;
        doc.metadata_dirty = false;
        doc.revision += 1;
        doc.styled_revision = None;
        doc.last_edit = Instant::now();
        let selection_comparison = self.compare_selection.is_some()
            && self
                .compare_pair
                .is_some_and(|pair| pair.contains(&change.id));
        self.invalidate_tools(change.id);
        self.refresh_views()?;
        for (pane, selections, main, first, horizontal) in views {
            let editor = &self.editors[pane];
            for (index, (anchor, caret)) in selections.into_iter().enumerate() {
                editor.send(
                    if index == 0 {
                        SCI_SETSELECTION
                    } else {
                        SCI_ADDSELECTION
                    },
                    boundary(caret),
                    boundary(anchor) as isize,
                );
            }
            editor.send(
                SCI_SETMAINSELECTION,
                main.min(editor.send(SCI_GETSELECTIONS, 0, 0).max(1) as usize - 1),
                0,
            );
            editor.send(SCI_SETFIRSTVISIBLELINE, first, 0);
            editor.send(SCI_SETXOFFSET, horizontal.max(0) as usize, 0);
        }
        self.touch();
        self.update_tabs();
        self.note(format!(
            "Reloaded external changes: {}{}",
            change.path.display(),
            if selection_comparison {
                ". Selection comparison ended; reselect lines to compare."
            } else {
                ""
            }
        ));
        Ok(())
    }

    fn invalidate_tools(&mut self, id: u64) {
        self.last_zero_match = None;
        if self.results.data.as_ref().is_some_and(|data| {
            data.files.iter().any(|file| {
                file.id == id
                    || file.source.as_ref().is_some_and(|source| {
                        self.documents.iter().any(|doc| {
                            doc.snapshot.id == id
                                && doc.snapshot.path.as_ref() == Some(&source.path)
                        })
                    })
            })
        }) {
            self.results
                .view
                .set_title("Document changed - rerun search to refresh its results.");
        }
        if self.json_document == Some(id) {
            self.json_document = None;
        }
        if self.tree_visible && self.documents[self.index()].snapshot.id == id {
            self.schedule_json();
        }
        if self.compare_pair.is_some_and(|pair| pair.contains(&id)) {
            if self.compare_selection.is_some() {
                self.clear_compare();
                self.note("Selection comparison ended after a text change; reselect lines in both panes to compare again.");
                return;
            }
            self.clear_compare_marks();
            self.differences.clear();
            self.compare_due = Some(Instant::now() + Duration::from_millis(350));
        }
    }

    fn search_settings(&self) -> Result<Search> {
        Search::new(
            &self.search.view.query(),
            match self.search.view.mode() {
                1 => SearchMode::Extended,
                2 => SearchMode::Regex,
                _ => SearchMode::Literal,
            },
            self.search.view.case(),
            self.search.view.word(),
        )
    }

    fn show_search(&mut self) -> Result<()> {
        self.search.visible = true;
        self.last_zero_match = None;
        let selection = self.editor().selection();
        if !selection.is_empty() && selection.len() < 32768 {
            let value = self.editor().range(selection)?;
            if !value.contains(['\r', '\n', '\0']) {
                self.search.view.set_query(&value);
            }
        }
        self.layout();
        self.search.view.focus_query();
        self.search.view.select_all_query();
        Ok(())
    }

    fn choose_search_folder(&self) {
        let directory = self.search.view.directory();
        let initial = (!directory.is_empty()).then_some(directory.as_str());
        if let Some(path) = cocoa::file_dialog(
            Some(&self.window),
            cocoa::FILE_FOLDER,
            "Choose search folder",
            initial,
            None,
        ) {
            self.search.view.set_directory(&path.to_string_lossy());
        }
    }

    fn start_find_files(&mut self) -> Result<()> {
        if self.results.job.is_some() {
            self.set_results_visible(true);
            self.note("A search is still running. Cancel it before starting another search.");
            return Ok(());
        }
        let query = self.search.view.query();
        let search = self.search_settings()?;
        let options = FolderOptions {
            directory: PathBuf::from(self.search.view.directory()),
            filters: self.search.view.filters(),
            recursive: self.search.view.recursive(),
            hidden: self.search.view.hidden(),
        };
        options.validate()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let token = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        self.prepare_find_results("Searching files on disk...\n")?;
        std::thread::spawn(move || {
            let _ = tx.send(folder_search::find_in_files(
                &search, query, options, &token,
            ));
        });
        self.results.job = Some(SearchTask {
            rx,
            cancelled,
            discard: false,
        });
        self.result_message("Searching files on disk...");
        self.update_result_buttons();
        Ok(())
    }

    fn tool_text(&self, editor: &Editor) -> Result<String> {
        if editor.length() > core::MAX_TOOL_BYTES {
            return Err("This tool is limited to 16 MiB documents.".into());
        }
        editor.text()
    }
    fn search_text(&self, editor: &Editor) -> Result<String> {
        Search::validate_size(editor.length())?;
        editor.text()
    }

    fn find(&mut self, previous: bool) -> Result<()> {
        let search = self.search_settings()?;
        let editor = self.editor();
        let text = self.search_text(&editor)?;
        let selection = editor.selection();
        let key = format!(
            "{}:{:?}:{}:{}",
            self.search.view.query(),
            self.search.view.mode(),
            self.search.view.case(),
            self.search.view.word()
        );
        let document = self.documents[self.index()].snapshot.id;
        let range = if previous {
            let matches = search.matches(&text)?;
            matches
                .iter()
                .rev()
                .find(|r| r.start < selection.start)
                .or(matches.last())
                .cloned()
        } else {
            let mut start = selection.end;
            if selection.is_empty()
                && self.last_zero_match.as_ref() == Some(&(document, start, key.clone()))
            {
                start = editor.send(SCI_POSITIONAFTER, start, 0).max(0) as usize;
                if start == selection.end && start == text.len() {
                    start = 0;
                }
            }
            search.find(&text, start)?
        };
        if let Some(range) = range {
            self.last_zero_match = if range.is_empty() {
                Some((document, range.start, key))
            } else {
                None
            };
            editor.select(range);
            self.note("Match found.");
        } else {
            self.note("No matches.");
        }
        Ok(())
    }

    fn replace(&mut self, all: bool) -> Result<()> {
        let search = self.search_settings()?;
        let editor = self.editor();
        let text = self.search_text(&editor)?;
        let replacement = self.search.view.replace();
        if all {
            let (out, count) = search.replace_all(&text, &replacement)?;
            if count > 0 {
                editor.replace_all(&out)?;
            }
            self.note(format!("Replaced {count} matches."));
        } else {
            let range = editor.selection();
            if search.find(&text, range.start)? == Some(range.clone()) {
                let output = search.replacement(&text, range.clone(), &replacement)?;
                let end = range.start + output.len();
                editor.replace(range, &output)?;
                editor.select(end..end);
            }
            self.find(false)?;
        }
        Ok(())
    }

    fn theme_results(&self) {
        let editor = &self.results.editor;
        editor.theme(&self.languages[0], self.palette);
        editor.send(SCI_SETMARGINWIDTHN, 0, 0);
        editor.send(SCI_SETMARGINWIDTHN, 1, 0);
        editor.send(SCI_SETWRAPMODE, 0, 0);
        editor.send(SCI_SETCARETLINEVISIBLE, 1, 0);
        editor.send(SCI_STYLESETFORE, 1, self.palette.accent as isize);
        editor.send(SCI_STYLESETBOLD, 1, 1);
        editor.send(SCI_STYLESETBOLD, 2, 1);
        editor.send(SCI_INDICSETSTYLE, search_results::MATCH_INDICATOR, 7);
        editor.send(
            SCI_INDICSETFORE,
            search_results::MATCH_INDICATOR,
            self.palette.accent as isize,
        );
        editor.send(SCI_INDICSETALPHA, search_results::MATCH_INDICATOR, 75);
        editor.send(
            SCI_INDICSETOUTLINEALPHA,
            search_results::MATCH_INDICATOR,
            140,
        );
        editor.send(SCI_INDICSETUNDER, search_results::MATCH_INDICATOR, 1);
    }
    fn result_message(&mut self, message: &str) {
        self.results.view.set_title(message);
        self.note(message);
    }
    fn set_results_visible(&mut self, visible: bool) {
        let opening = visible && !self.results.visible;
        self.results.visible = visible;
        self.layout();
        if opening {
            self.content
                .set_results_position((self.content.height() - 240).max(120));
        }
    }
    fn update_result_buttons(&self) {
        for (command, enabled) in [
            (RESULTS_NEXT, !self.results.links.is_empty()),
            (RESULTS_PREVIOUS, !self.results.links.is_empty()),
            (RESULTS_CANCEL, self.results.job.is_some()),
        ] {
            self.results.view.set_button_enabled(command, enabled);
        }
        let enabled = self.results.job.is_none();
        for command in [FIND_ALL_CURRENT, FIND_ALL_OPEN, FIND_FILES_RUN] {
            self.search.view.set_button_enabled(command, enabled);
        }
    }
    fn start_find_all(&mut self, all_open: bool) -> Result<()> {
        if self.results.job.is_some() {
            self.set_results_visible(true);
            self.note("Find All is still running. Cancel it before starting another search.");
            return Ok(());
        }
        if self.search.view.query().is_empty() {
            self.show_search()?;
            if self.search.view.query().is_empty() {
                self.note("Enter a search expression, then choose Find All.");
                return Ok(());
            }
        }
        let query = self.search.view.query();
        let search = self.search_settings()?;
        let mut bytes = 0usize;
        let mut inputs = Vec::new();
        for (index, doc) in self.documents.iter().enumerate() {
            if !all_open && index != self.index() {
                continue;
            }
            self.scratch.attach(&doc.handle);
            let length = self.scratch.length();
            Search::validate_size(length).map_err(|error| {
                format!(
                    "{}: {error} No documents were searched.",
                    doc.snapshot.title
                )
            })?;
            bytes += length;
            if bytes > search_results::MAX_BATCH_BYTES {
                return Err("Find All is limited to 256 MiB across open documents. Close some tabs or search the current document.".into());
            }
            let title = doc
                .snapshot
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| doc.snapshot.title.clone());
            inputs.push(SearchInput {
                id: doc.snapshot.id,
                revision: doc.revision,
                title,
                text: self.scratch.text()?,
                tab_width: self.scratch.send(SCI_GETTABWIDTH, 0, 0).max(1) as usize,
            });
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let token = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        self.prepare_find_results("Searching open document snapshots...\n")?;
        std::thread::spawn(move || {
            let result = search_results::find_all(&search, query, inputs, &token);
            let _ = tx.send(result);
        });
        self.results.job = Some(SearchTask {
            rx,
            cancelled,
            discard: false,
        });
        self.result_message(if all_open {
            "Searching all open documents..."
        } else {
            "Searching current document..."
        });
        self.update_result_buttons();
        Ok(())
    }
    fn prepare_find_results(&mut self, message: &str) -> Result<()> {
        self.results.editor.set_read_only_text(message)?;
        self.results
            .editor
            .clear_indicator(search_results::MATCH_INDICATOR);
        self.results.data = None;
        self.results.links.clear();
        self.results.current = None;
        self.set_results_visible(true);
        Ok(())
    }
    fn apply_find_results(&mut self, results: SearchResults) -> Result<()> {
        let rendered = results.render();
        self.results.editor.set_read_only_text(&rendered.text)?;
        self.theme_results();
        self.results.editor.highlight(&rendered.highlight)?;
        self.results
            .editor
            .clear_indicator(search_results::MATCH_INDICATOR);
        for range in rendered.emphasis {
            self.results
                .editor
                .indicator(search_results::MATCH_INDICATOR, range)?;
        }
        self.results.links = rendered.links;
        self.results.current = None;
        let stale = results.files.iter().any(|file| {
            file.source.is_none()
                && !self
                    .documents
                    .iter()
                    .any(|doc| doc.snapshot.id == file.id && doc.revision == file.revision)
        });
        let summary = results.summary()
            + if stale {
                " - some documents changed; rerun to navigate those matches."
            } else {
                " - double-click or Enter to navigate."
            };
        self.results.data = Some(results);
        self.result_message(&summary);
        self.update_result_buttons();
        Ok(())
    }
    fn clear_find_results(&mut self) -> Result<()> {
        if let Some(job) = &mut self.results.job {
            job.cancelled.store(true, Ordering::Relaxed);
            job.discard = true;
        }
        self.results
            .editor
            .set_read_only_text("Search results cleared. Run Find All to search again.\n")?;
        self.results
            .editor
            .clear_indicator(search_results::MATCH_INDICATOR);
        self.results.data = None;
        self.results.links.clear();
        self.results.current = None;
        self.result_message("Search results cleared.");
        self.update_result_buttons();
        Ok(())
    }
    fn activate_result(&mut self, index: usize) -> Result<()> {
        let Some(link) = self.results.links.get(index) else {
            return Ok(());
        };
        let Some(results) = &self.results.data else {
            return Ok(());
        };
        let file = &results.files[link.file];
        let range = file.hits[link.hit].range.clone();
        let row = link.row;
        let id = file.id;
        let revision = file.revision;
        let source = file
            .source
            .as_ref()
            .map(|source| (source.path.clone(), source.hash, source.text_hash));
        let document = if let Some((path, hash, text_hash)) = source {
            let bytes = match session::read_bounded(&path, core::MAX_DOCUMENT_BYTES) {
                Ok(bytes) if session::fingerprint(&bytes) == hash => bytes,
                _ => {
                    self.result_message("This file changed or is unavailable since the search. Run Find in files again.");
                    return Ok(());
                }
            };
            let document = if let Some(index) = self
                .documents
                .iter()
                .position(|doc| doc.snapshot.path.as_ref() == Some(&path))
            {
                index
            } else {
                let (_, encoding) = core::decode(&bytes, None)?;
                self.clear_compare();
                self.open_path(&path, Some(&encoding))?;
                self.index()
            };
            self.scratch.attach(&self.documents[document].handle);
            if session::fingerprint(self.scratch.text()?.as_bytes()) != text_hash {
                self.result_message("This document changed since the search (including unsaved edits). Run Find in files again.");
                return Ok(());
            }
            document
        } else {
            let Some(document) = self.documents.iter().position(|doc| doc.snapshot.id == id) else {
                self.result_message("This result's document was closed. Run Find All again.");
                return Ok(());
            };
            if self.documents[document].revision != revision {
                self.result_message("This document changed since the search. Run Find All again before navigating its results.");
                return Ok(());
            }
            document
        };
        if self.comparing && document != self.index() {
            self.clear_compare();
        }
        if document != self.index() {
            self.switch(document)?;
        }
        self.editor().select(range);
        self.editor().focus();
        self.results.current = Some(index);
        let editor = &self.results.editor;
        editor.send(SCI_ENSUREVISIBLEENFORCEPOLICY, row, 0);
        let start = editor.send(SCI_POSITIONFROMLINE, row, 0).max(0) as usize;
        let end = editor
            .send(SCI_GETLINEENDPOSITION, row, 0)
            .max(start as isize) as usize;
        editor.select(start..end);
        self.set_results_visible(true);
        self.result_message(&format!(
            "Search result {} of {} (F4 / Shift+F4)",
            index + 1,
            self.results.links.len()
        ));
        Ok(())
    }
    fn activate_result_position(&mut self, position: usize) -> Result<()> {
        let editor = &self.results.editor;
        let row = editor.send(SCI_LINEFROMPOSITION, position.min(editor.length()), 0) as usize;
        if let Some(index) = self.results.links.iter().position(|link| link.row == row) {
            self.activate_result(index)?;
        } else {
            editor.send(SCI_TOGGLEFOLD, row, 0);
        }
        Ok(())
    }
    fn next_result(&mut self, previous: bool) -> Result<()> {
        let count = self.results.links.len();
        if count == 0 {
            self.set_results_visible(true);
            self.note("No search matches are listed. Run Find All first.");
            return Ok(());
        }
        let index = match (self.results.current, previous) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(index), false) => (index + 1) % count,
            (Some(index), true) => (index + count - 1) % count,
        };
        let valid = (0..count)
            .map(|step| {
                if previous {
                    (index + count - step) % count
                } else {
                    (index + step) % count
                }
            })
            .find(|candidate| {
                let Some(results) = &self.results.data else {
                    return false;
                };
                let file = &results.files[self.results.links[*candidate].file];
                file.source.is_some()
                    || self
                        .documents
                        .iter()
                        .any(|doc| doc.snapshot.id == file.id && doc.revision == file.revision)
            });
        self.activate_result(valid.unwrap_or(index))
    }
    fn poll_find_results(&mut self) -> Result<()> {
        let Some(job) = &self.results.job else {
            return Ok(());
        };
        let result = match job.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("Find All worker stopped unexpectedly.".into()))
            }
        };
        let Some(result) = result else {
            return Ok(());
        };
        let job = self.results.job.take().expect("active search task");
        let cancelled = job.cancelled.load(Ordering::Relaxed);
        let applied = (|| -> Result<()> {
            if !job.discard {
                match result {
                    Ok(results) if !cancelled => self.apply_find_results(results)?,
                    Ok(_) => {
                        self.results
                            .editor
                            .set_read_only_text("Search cancelled.\n")?;
                        self.result_message("Search cancelled.");
                    }
                    Err(error) => {
                        self.results
                            .editor
                            .set_read_only_text(&format!("Find All: {error}\n"))?;
                        self.result_message(&error);
                    }
                }
            }
            Ok(())
        })();
        self.update_result_buttons();
        applied
    }

    fn clear_compare_alignment(&mut self) {
        self.compare_aligned = false;
        self.compare_leading = [0; 2];
        self.compare_top = [0; 2];
        for (pane, editor) in self.editors.iter().enumerate() {
            self.pane_frames[pane].set_top_inset(0);
            self.compare_native_row[pane] =
                editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
        }
    }

    fn current_compare_row(&self) -> usize {
        let visible = self.editor().send(SCI_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
        if self.compare_aligned {
            visible
                .saturating_add(self.compare_leading[self.focused])
                .saturating_sub(self.compare_top[self.focused])
        } else {
            self.compare_row.saturating_add_signed(
                visible as isize - self.compare_native_row[self.focused] as isize,
            )
        }
    }

    fn clear_compare_marks(&mut self) {
        let row = if self.compare_jump {
            0
        } else {
            self.current_compare_row()
        };
        for editor in &self.editors {
            editor.clear_diff();
        }
        self.clear_compare_alignment();
        self.compare_row = row;
    }

    fn align_compare_row(&mut self, row: usize) {
        self.compare_row = row;
        for (pane, editor) in self.editors.iter().enumerate() {
            let gap = self.compare_leading[pane].saturating_sub(row);
            self.compare_top[pane] = gap;
            let margin = gap
                .saturating_mul(editor.send(SCI_TEXTHEIGHT, 0, 0).max(1) as usize)
                .min(self.pane_frames[pane].height().saturating_sub(1).max(0) as usize)
                as i32;
            if self.pane_frames[pane].top_inset() != margin {
                self.pane_frames[pane].set_top_inset(margin);
            }
            let first = row.saturating_sub(self.compare_leading[pane]);
            if editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0) != first as isize {
                editor.send(SCI_SETFIRSTVISIBLELINE, first, 0);
            }
            self.compare_native_row[pane] =
                editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0).max(0) as usize;
        }
    }

    fn clear_compare(&mut self) {
        for doc in &self.documents {
            self.scratch.attach(&doc.handle);
            self.scratch.clear_diff();
        }
        for editor in &self.editors {
            editor.clear_diff();
            editor.send(SCI_SETWRAPMODE, self.wrap as usize, 0);
        }
        self.differences.clear();
        self.clear_compare_alignment();
        self.compare_row = 0;
        self.comparing = false;
        self.compare_generation += 1;
        self.compare_pair = None;
        self.compare_selection = None;
        self.compare_rx = None;
        self.compare_due = None;
        self.compare_jump = false;
    }

    fn start_compare(&mut self) -> Result<()> {
        if self.documents.len() < 2 {
            return Err("Open two documents in separate tabs to compare.".into());
        }
        let left = self.index();
        if let Some(right) = self.secondary.filter(|right| *right != self.primary) {
            self.begin_compare(self.primary, right, None)
        } else {
            let group = &self.groups[self.focused];
            let position = group
                .iter()
                .position(|id| *id == self.documents[left].snapshot.id)
                .ok_or("The current document is outside the focused pane.")?;
            let right = document_position(&self.documents, group[(position + 1) % group.len()])
                .ok_or("The next tab is no longer open.")?;
            self.begin_compare(left, right, None)
        }
    }

    fn begin_compare(
        &mut self,
        left: usize,
        right: usize,
        selection: Option<[std::ops::Range<usize>; 2]>,
    ) -> Result<()> {
        if left == right || left >= self.documents.len() || right >= self.documents.len() {
            return Err("Choose two different documents to compare.".into());
        }
        self.compare_options.validate()?;
        self.clear_compare();
        let left_id = self.documents[left].snapshot.id;
        let right_id = self.documents[right].snapshot.id;
        self.groups[1].retain(|id| *id != left_id);
        self.groups[0].retain(|id| *id != right_id);
        if !self.groups[0].contains(&left_id) {
            self.groups[0].push(left_id);
        }
        if !self.groups[1].contains(&right_id) {
            self.groups[1].push(right_id);
        }
        self.primary = left;
        self.focused = 0;
        self.secondary = Some(right);
        self.normalize_groups();
        self.compare_pair = Some([
            self.documents[left].snapshot.id,
            self.documents[right].snapshot.id,
        ]);
        self.compare_selection = selection;
        self.comparing = true;
        self.refresh_views()?;
        self.update_tabs();
        self.editor().focus();
        self.compare_jump = true;
        self.launch_compare()
    }

    fn selected_lines(editor: &Editor) -> Result<std::ops::Range<usize>> {
        let range = editor.selection();
        if range.is_empty() {
            return Err("Select text in each of the two editing panes first. Selections expand to complete lines.".into());
        }
        let first = editor.send(SCI_LINEFROMPOSITION, range.start, 0).max(0) as usize;
        let last_position = editor.send(SCI_POSITIONBEFORE, range.end, 0).max(0) as usize;
        let last = editor.send(SCI_LINEFROMPOSITION, last_position, 0).max(0) as usize;
        Ok(first..last + 1)
    }

    fn compare_selected_lines(&mut self) -> Result<()> {
        let right = self
            .secondary
            .ok_or("Open the split view and select lines in two different documents first.")?;
        let selection = [
            Self::selected_lines(&self.editors[0])?,
            Self::selected_lines(&self.editors[1])?,
        ];
        self.begin_compare(self.primary, right, Some(selection))
    }

    fn compare_snapshot(&mut self, clipboard: bool) -> Result<()> {
        let left = self.index();
        let doc = &self.documents[left].snapshot;
        let (text, title) = if clipboard {
            let text = cocoa::clipboard_text().ok_or("The clipboard does not contain text.")?;
            (text, "Clipboard snapshot".to_owned())
        } else {
            let path = doc.path.as_ref().ok_or(
                "Save this document to a file before comparing with its last-saved content.",
            )?;
            let bytes = session::read_bounded(path, core::MAX_DOCUMENT_BYTES)?;
            let encoding = (!self.documents[left].metadata_dirty
                && doc.disk_hash == Some(session::fingerprint(&bytes)))
            .then_some(&doc.encoding);
            let (text, _) = core::decode(&bytes, encoding)?;
            (text, format!("{} (last saved)", doc.title))
        };
        if text.len() > core::MAX_TOOL_BYTES {
            return Err("Comparison snapshots are limited to 16 MiB.".into());
        }
        let language = doc.language.clone();
        let left_id = doc.id;
        self.clear_compare();
        self.focused = 0;
        self.add_document(DocumentSnapshot {
            id: 0,
            title,
            path: None,
            eol: Eol::detect(&text),
            text,
            encoding: Encoding::Utf8,
            language,
            dirty: true,
            pinned: false,
            disk_hash: None,
            caret: 0,
        })?;
        let right = self.index();
        let left = self
            .documents
            .iter()
            .position(|doc| doc.snapshot.id == left_id)
            .unwrap();
        self.begin_compare(left, right, None)
    }

    fn choose_compare_options(&mut self) -> Result<()> {
        if let Some(options) =
            cocoa::compare_options_dialog(Some(&self.window), &self.compare_options)
        {
            self.set_compare_options(options)?;
        }
        Ok(())
    }

    fn set_compare_options(&mut self, options: CompareOptions) -> Result<()> {
        options.validate()?;
        self.compare_options = options;
        self.compare_generation += 1;
        self.compare_rx = None;
        if self.comparing {
            self.clear_compare_marks();
            self.differences.clear();
            self.compare_due = Some(Instant::now());
        }
        for editor in &self.editors {
            editor.send(SCI_SETWRAPMODE, self.effective_wrap() as usize, 0);
        }
        self.touch();
        self.note("Comparison options updated.");
        Ok(())
    }

    fn launch_compare(&mut self) -> Result<()> {
        if self.compare_rx.is_some() || !self.comparing {
            return Ok(());
        }
        let Some(right_index) = self.secondary else {
            return Ok(());
        };
        let left = &self.documents[self.primary];
        let right = &self.documents[right_index];
        let (left_id, right_id, left_rev, right_rev) = (
            left.snapshot.id,
            right.snapshot.id,
            left.revision,
            right.revision,
        );
        let mut offsets = [(0, 0); 2];
        let mut texts = Vec::new();
        for (pane, editor) in self.editors.iter().enumerate() {
            let text = if let Some(selection) = &self.compare_selection {
                let lines = &selection[pane];
                let line_count = editor.send(SCI_GETLINECOUNT, 0, 0).max(1) as usize;
                let first = lines.start.min(line_count - 1);
                let start = editor.send(SCI_POSITIONFROMLINE, first, 0).max(0) as usize;
                let end = editor.send(SCI_POSITIONFROMLINE, lines.end.min(line_count), 0);
                let end = if end < 0 {
                    editor.length()
                } else {
                    end as usize
                };
                if end.saturating_sub(start) > core::MAX_TOOL_BYTES {
                    return Err("Selected comparison lines exceed 16 MiB.".into());
                }
                offsets[pane] = (start, first);
                editor.range(start..end.max(start))?
            } else {
                self.tool_text(editor)?
            };
            texts.push(text);
        }
        let options = self.compare_options.clone();
        let generation = self.compare_generation;
        let options_key = format!("{options:?}");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = comparison::compare(&texts[0], &texts[1], &options).map(|mut result| {
                result.offset(offsets[0].0, offsets[0].1, offsets[1].0, offsets[1].1);
                result
            });
            let _ = tx.send(CompareResult {
                left: left_id,
                right: right_id,
                left_rev,
                right_rev,
                generation,
                options: options_key,
                result,
            });
        });
        self.compare_rx = Some(rx);
        self.compare_due = None;
        self.note("Comparing in background...");
        Ok(())
    }

    fn apply_compare(&mut self, result: CompareResult) -> Result<()> {
        if !self.comparing || result.generation != self.compare_generation {
            return Ok(());
        }
        let Some(right) = self.secondary else {
            return Ok(());
        };
        let left = self.primary;
        if self.documents[left].snapshot.id != result.left
            || self.documents[right].snapshot.id != result.right
            || self.documents[left].revision != result.left_rev
            || self.documents[right].revision != result.right_rev
            || self.compare_pair != Some([result.left, result.right])
            || result.options != format!("{:?}", self.compare_options)
        {
            if self.comparing {
                self.compare_due = Some(Instant::now() + Duration::from_millis(300));
            }
            return Ok(());
        }
        self.clear_compare_marks();
        let comparison = result.result?;
        self.differences = comparison.differences;
        for diff in &self.differences {
            for line in diff.left.clone() {
                self.editors[0].send(SCI_MARKERADD, line, 20);
            }
            for line in diff.right.clone() {
                self.editors[1].send(SCI_MARKERADD, line, 21);
            }
            for range in &diff.left_inline {
                self.editors[0].indicator(20, range.clone())?;
            }
            for range in &diff.right_inline {
                self.editors[1].indicator(21, range.clone())?;
            }
        }
        for moved in &comparison.moves {
            self.editors[0].send(SCI_MARKERADD, moved.left, 22);
            self.editors[1].send(SCI_MARKERADD, moved.right, 22);
        }
        if self.compare_options.align {
            let zoom = self.editor().send(SCI_GETZOOM, 0, 0);
            for editor in &self.editors {
                editor.send(SCI_SETZOOM, zoom as usize, 0);
            }
            self.compare_leading = [
                self.editors[0].apply_compare_padding(&comparison.left_padding)?,
                self.editors[1].apply_compare_padding(&comparison.right_padding)?,
            ];
            self.compare_aligned = true;
            self.align_compare_row(self.compare_row);
        }
        let ignored: Vec<_> = [
            (self.compare_options.ignore_whitespace, "whitespace"),
            (self.compare_options.ignore_case, "case"),
            (self.compare_options.ignore_empty_lines, "empty lines"),
            (
                !self.compare_options.ignore_regex.is_empty(),
                "regex matches",
            ),
        ]
        .into_iter()
        .filter_map(|(enabled, label)| enabled.then_some(label))
        .collect();
        self.note(format!(
            "{} difference groups, {} moved lines. Red: left; green: right; purple: moved. {}{}F7 to navigate.",
            self.differences.len(),
            comparison.moves.len(),
            if self.compare_selection.is_some() {
                "Selected lines only. "
            } else {
                ""
            },
            if ignored.is_empty() {
                String::new()
            } else {
                format!("Ignoring {}. ", ignored.join(", "))
            },
        ));
        if self.compare_jump && !self.differences.is_empty() {
            self.difference = self.differences.len() - 1;
            self.navigate_difference(false);
        }
        self.compare_jump = false;
        self.difference = self
            .difference
            .min(self.differences.len().saturating_sub(1));
        Ok(())
    }

    fn navigate_difference(&mut self, previous: bool) {
        if self.differences.is_empty() {
            return;
        }
        let count = self.differences.len();
        self.difference = (self.difference + if previous { count - 1 } else { 1 }) % count;
        let diff = &self.differences[self.difference];
        let mut aligned_row = usize::MAX;
        for (pane, (editor, line)) in [
            (&self.editors[0], diff.left.start),
            (&self.editors[1], diff.right.start),
        ]
        .into_iter()
        .enumerate()
        {
            let line = line.min(editor.send(SCI_GETLINECOUNT, 0, 0).saturating_sub(1) as usize);
            editor.send(SCI_GOTOLINE, line, 0);
            editor.send(SCI_ENSUREVISIBLEENFORCEPOLICY, line, 0);
            let visible = editor.send(SCI_VISIBLEFROMDOCLINE, line, 0).max(0) as usize;
            aligned_row = aligned_row.min(visible + self.compare_leading[pane]);
            editor.send(SCI_SETFIRSTVISIBLELINE, visible.saturating_sub(4), 0);
        }
        if self.compare_aligned {
            self.align_compare_row(aligned_row.saturating_sub(4));
        }
        self.note(format!("Difference {} of {count}", self.difference + 1));
    }

    fn schedule_json(&mut self) {
        self.json_document = None;
        self.json_due = Some(Instant::now() + Duration::from_millis(350));
        self.tree.set_sensitive(false);
    }

    fn launch_json(&mut self) -> Result<()> {
        if self.json_rx.is_some() {
            return Ok(());
        }
        let doc = &self.documents[self.index()];
        let (document, revision) = (doc.snapshot.id, doc.revision);
        let text = self.tool_text(&self.editor())?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(JsonResult {
                document,
                revision,
                result: core::json_tree(&text),
            });
        });
        self.json_rx = Some(rx);
        self.json_due = None;
        self.note("Updating JSON tree...");
        Ok(())
    }

    fn apply_json(&mut self, result: JsonResult) -> Result<()> {
        let doc = &self.documents[self.index()];
        if !self.tree_visible {
            return Ok(());
        }
        if result.document != doc.snapshot.id || result.revision != doc.revision {
            self.schedule_json();
            return Ok(());
        }
        let nodes = match result.result {
            Ok(nodes) => nodes,
            Err(error) => {
                self.json_document = None;
                self.note(format!("JSON paused: {error}"));
                return Ok(());
            }
        };
        let selected_old = self.tree.selected();
        let selected = selected_old
            .and_then(|index| self.json_nodes.get(index))
            .map(|node| node.pointer.clone());
        let expanded_pointers: HashSet<String> = self
            .tree
            .expanded()
            .into_iter()
            .filter_map(|index| self.json_nodes.get(index))
            .map(|node| node.pointer.clone())
            .collect();
        let rows: Vec<cocoa::JsonRow> = nodes
            .iter()
            .map(|node| cocoa::JsonRow {
                parent: node.parent,
                label: node.label.clone(),
            })
            .collect();
        let expanded: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.parent.is_none() || expanded_pointers.contains(&node.pointer))
            .map(|(index, _)| index)
            .collect();
        let selected =
            selected.and_then(|pointer| nodes.iter().position(|node| node.pointer == pointer));
        self.tree.set_rows(&rows, &expanded, selected);
        self.json_nodes = nodes;
        self.json_document = Some(result.document);
        self.tree.set_sensitive(true);
        self.note("Live JSON tree: select a node to jump to its value.");
        Ok(())
    }

    fn definition_text(path: &Path) -> Result<String> {
        let bytes = session::read_bounded(path, 1024 * 1024)?;
        let (text, encoding) = core::decode(&bytes, None)?;
        if matches!(encoding, Encoding::Legacy(_)) {
            return Err("Definitions must be UTF-8 or BOM-marked Unicode.".into());
        }
        Ok(text)
    }

    fn import_language(&mut self, path: &Path) -> Result<()> {
        let definitions = udl::import(&Self::definition_text(path)?)?;
        let mut languages = self.languages.clone();
        let mut changed = Vec::new();
        for definition in definitions {
            changed.push(languages::add_custom(&mut languages, definition)?);
        }
        self.languages = languages;
        for doc in &mut self.documents {
            if doc.language == 0
                && let Some(path) = &doc.snapshot.path
            {
                doc.language = languages::detect(path, &self.languages);
                doc.snapshot.language = self.languages[doc.language].name.clone();
            }
            if changed.contains(&doc.language) {
                doc.snapshot.language = self.languages[doc.language].name.clone();
                doc.revision += 1;
                doc.styled_revision = None;
            }
        }
        self.make_menu();
        if !self.documents.is_empty() {
            self.refresh_views()?;
        }
        self.touch();
        self.note(format!(
            "Imported {} data-only language definition(s).",
            changed.len()
        ));
        Ok(())
    }

    fn import_api(&mut self, path: &Path) -> Result<()> {
        let language = &self.languages[self.documents[self.index()].language].name;
        let entries = completion::import_api(&Self::definition_text(path)?, language)?;
        let mut api = self.completion_api.clone();
        api.retain(|old| {
            !entries.iter().any(|new| {
                new.language == old.language && new.receiver == old.receiver && new.name == old.name
            })
        });
        api.extend(entries);
        if api.len() > 10_000 {
            return Err("The completion catalog is limited to 10,000 imported overloads.".into());
        }
        self.completion_api = api;
        self.touch();
        self.note("Completion signatures imported for the active language.");
        Ok(())
    }

    fn remove_language(&mut self) -> Result<()> {
        let language = self.documents[self.index()].language;
        if self.languages[language].custom.is_none() {
            return Err("Select a user-defined language first.".into());
        }
        let removed = self.languages.remove(language);
        self.completion_api
            .retain(|api| api.language != removed.name);
        for doc in &mut self.documents {
            if doc.language == language {
                doc.language = 0;
                doc.snapshot.language = self.languages[0].name.clone();
                doc.revision += 1;
                doc.styled_revision = None;
            } else if doc.language > language {
                doc.language -= 1;
            }
        }
        self.make_menu();
        self.refresh_views()?;
        self.touch();
        self.note("User-defined language removed; document text is unchanged.");
        Ok(())
    }

    fn launch_highlight(&mut self) -> Result<()> {
        if self.highlight_rx.is_some() {
            return Ok(());
        }
        let index = [Some(self.primary), self.secondary]
            .into_iter()
            .flatten()
            .find(|index| {
                let doc = &self.documents[*index];
                self.languages[doc.language].uses_container()
                    && doc.styled_revision != Some(doc.revision)
                    && doc.last_edit.elapsed() >= Duration::from_millis(200)
            });
        let Some(index) = index else {
            return Ok(());
        };
        let doc = &self.documents[index];
        let definition = self.languages[doc.language].clone();
        let (document, revision, language) =
            (doc.snapshot.id, doc.revision, definition.name.clone());
        self.scratch.attach(&doc.handle);
        let text = self.scratch.text()?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(HighlightResult {
                document,
                revision,
                language,
                result: definition.highlight(&text),
            });
        });
        self.highlight_rx = Some(rx);
        Ok(())
    }

    /// Shows the active document in the viewer window, creating or retargeting it.
    fn open_markdown_view(&mut self) -> Result<()> {
        let document = self.documents[self.index()].snapshot.id;
        if self
            .markdown_view
            .as_ref()
            .is_none_or(|view| view.window.is_closed())
        {
            let window = cocoa::MarkdownViewer::new(|path| {
                queue(match LaunchRequest::new(vec![path], vec![], vec![]) {
                    Ok(request) => Event::Launch(request),
                    Err(error) => Event::Error(error),
                })
            })?;
            window.set_appearance(self.appearance());
            window.load(None);
            self.markdown_view = Some(MarkdownView {
                window,
                document,
                path: None,
                title: String::new(),
                shown: None,
                rx: None,
            });
        }
        if let Some(view) = &mut self.markdown_view
            && view.document != document
        {
            view.document = document;
            view.path = None;
            view.window.load(None);
            view.shown = None;
            view.rx = None;
        }
        self.poll_markdown_view()?;
        if let Some(view) = &self.markdown_view {
            view.window.present();
        }
        Ok(())
    }

    /// Keeps the viewer in step with its document. Closing the document's tab leaves the
    /// last rendering on screen.
    fn poll_markdown_view(&mut self) -> Result<()> {
        let Some(view) = &mut self.markdown_view else {
            return Ok(());
        };
        if view.window.is_closed() {
            self.markdown_view = None;
            return Ok(());
        }
        let mut failure = None;
        if let Some(rx) = &view.rx {
            match rx.try_recv() {
                Ok(rendered) => {
                    view.rx = None;
                    if rendered.document == view.document {
                        view.shown = Some(rendered.revision);
                        match rendered.result {
                            Ok(html) => view.window.set_body(&html),
                            Err(error) => failure = Some(error),
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    view.rx = None;
                    // Do not retry a document that crashed the worker until it changes.
                    view.shown = document_position(&self.documents, view.document)
                        .map(|index| self.documents[index].revision);
                    return Err("Markdown viewer worker stopped unexpectedly.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(index) = document_position(&self.documents, view.document) {
            let doc = &self.documents[index];
            if view.title != doc.snapshot.title {
                view.title = doc.snapshot.title.clone();
                view.window
                    .set_title(&format!("{} - Markdown viewer", view.title));
            }
            if view.path != doc.snapshot.path {
                view.path = doc.snapshot.path.clone();
                view.window.load(view.path.as_deref());
                view.shown = None;
                view.rx = None;
            }
            if view.rx.is_none()
                && view.shown != Some(doc.revision)
                && (view.shown.is_none() || doc.last_edit.elapsed() >= Duration::from_millis(200))
            {
                let (document, revision) = (view.document, doc.revision);
                self.scratch.attach(&doc.handle);
                if self.scratch.length() > core::MAX_TOOL_BYTES {
                    view.shown = Some(revision);
                    failure = Some("This tool is limited to 16 MiB documents.".into());
                } else {
                    let text = self.scratch.text()?;
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(MarkdownResult {
                            document,
                            revision,
                            result: crate::markdown::render(&text),
                        });
                    });
                    view.rx = Some(rx);
                }
            }
        }
        if let Some(error) = failure {
            self.note(format!("Markdown viewer paused: {error}"));
        }
        Ok(())
    }

    /// Menu commands arrive here even while the viewer is the key window. Returns true if
    /// the viewer consumed the command, so that it cannot act on the editor behind it.
    fn markdown_view_command(&mut self, command: usize) -> bool {
        let Some(view) = self.markdown_view.as_ref().filter(|v| v.window.is_key()) else {
            return false;
        };
        let action = match command {
            COPY => cocoa::ViewerAction::Copy,
            SELECT_ALL => cocoa::ViewerAction::SelectAll,
            ZOOM_RESET => cocoa::ViewerAction::ZoomReset,
            CLOSE => cocoa::ViewerAction::Close,
            UNDO
            | REDO
            | CUT
            | PASTE
            | COMPLETE
            | PARAMETER_HINT
            | JSON_FORMAT
            | JSON_COMPACT
            | UPPER..=SELECT_MATCHES
            | TITLE_CASE..=REMOVE_EMPTY_ONLY
            | JOIN_LINES => {
                self.note(
                    "The Markdown viewer is read-only. Focus the editor to modify the document.",
                );
                return true;
            }
            NEW | OPEN | FIND | FIND_FILES => {
                self.window.present();
                return false;
            }
            _ => return false,
        };
        view.window.perform(action);
        true
    }

    fn line_operation(&mut self, operation: LineOp) -> Result<()> {
        let editor = self.editor();
        let selection = editor.selection();
        let range = if selection.is_empty() {
            0..editor.length()
        } else {
            let first = editor.send(SCI_LINEFROMPOSITION, selection.start, 0) as usize;
            let last_position = editor.send(SCI_POSITIONBEFORE, selection.end, 0) as usize;
            let last = editor.send(SCI_LINEFROMPOSITION, last_position, 0) as usize;
            let start = editor.send(SCI_POSITIONFROMLINE, first, 0) as usize;
            let end = editor.send(SCI_POSITIONFROMLINE, last + 1, 0);
            start..if end < 0 {
                editor.length()
            } else {
                end as usize
            }
        };
        if range.len() > core::MAX_TOOL_BYTES {
            return Err("Line operations are limited to 16 MiB.".into());
        }
        let out = core::lines(
            &editor.range(range.clone())?,
            operation,
            self.documents[self.index()].snapshot.eol,
        )?;
        editor.replace(range.clone(), &out)?;
        editor.select(range.start..range.start + out.len());
        Ok(())
    }

    fn command(&mut self, command: usize) -> Result<()> {
        if self.markdown_view_command(command) {
            return Ok(());
        }
        let result_focus = self.results.has_focus();
        if result_focus
            && matches!(
                command,
                UNDO | REDO
                    | CUT
                    | PASTE
                    | DUPLICATE
                    | DELETE_LINE
                    | UPPER
                    | LOWER
                    | TITLE_CASE
                    | SENTENCE_CASE
                    | INVERT_CASE
                    | SORT
                    | SORT_DESC
                    | UNIQUE
                    | TRIM
                    | REMOVE_EMPTY
                    | SORT_IGNORE_CASE
                    | SORT_DESC_IGNORE_CASE
                    | SORT_NATURAL
                    | SORT_NUMERIC
                    | SORT_NUMERIC_DESC
                    | SORT_NUMERIC_COMMA
                    | REVERSE_LINES
                    | UNIQUE_ADJACENT
                    | TRIM_START
                    | TRIM_BOTH
                    | REMOVE_EMPTY_ONLY
                    | JOIN_LINES
                    | ADD_NEXT
                    | SELECT_MATCHES
            )
        {
            self.note("Search results are read-only. Focus an editing pane to modify a document.");
            return Ok(());
        }
        let editor = if result_focus && matches!(command, COPY | SELECT_ALL) {
            self.results.editor.clone()
        } else {
            self.editor()
        };
        match command {
            NEW => self.new_document()?,
            OPEN => {
                if let Some(path) = self.dialog(false)? {
                    self.open_path(&path, None)?;
                }
            }
            SAVE | SAVE_AS => {
                self.save_document(command == SAVE_AS)?;
            }
            CLOSE => self.close_document()?,
            EXIT => self.close()?,
            UNDO | REDO | CUT | COPY | PASTE | SELECT_ALL | DUPLICATE | DELETE_LINE => {
                editor.send(
                    match command {
                        UNDO => SCI_UNDO,
                        REDO => SCI_REDO,
                        CUT => SCI_CUT,
                        COPY => SCI_COPY,
                        PASTE => SCI_PASTE,
                        SELECT_ALL => SCI_SELECTALL,
                        DUPLICATE => SCI_SELECTIONDUPLICATE,
                        _ => SCI_LINEDELETE,
                    },
                    0,
                    0,
                );
            }
            UPPER | LOWER | TITLE_CASE | SENTENCE_CASE | INVERT_CASE => {
                let operation = match command {
                    UPPER => CaseOp::Upper,
                    LOWER => CaseOp::Lower,
                    TITLE_CASE => CaseOp::Title,
                    SENTENCE_CASE => CaseOp::Sentence,
                    _ => CaseOp::Invert,
                };
                editor.transform_selections(|text| core::change_case(text, operation))?;
            }
            SORT
            | SORT_DESC
            | UNIQUE
            | TRIM
            | REMOVE_EMPTY
            | SORT_IGNORE_CASE
            | SORT_DESC_IGNORE_CASE
            | SORT_NATURAL
            | SORT_NUMERIC
            | SORT_NUMERIC_DESC
            | SORT_NUMERIC_COMMA
            | REVERSE_LINES
            | UNIQUE_ADJACENT
            | TRIM_START
            | TRIM_BOTH
            | REMOVE_EMPTY_ONLY
            | JOIN_LINES => self.line_operation(match command {
                SORT => LineOp::Sort,
                SORT_DESC => LineOp::SortDescending,
                UNIQUE => LineOp::Unique,
                TRIM => LineOp::Trim,
                REMOVE_EMPTY => LineOp::RemoveEmpty,
                SORT_IGNORE_CASE => LineOp::SortIgnoreCase,
                SORT_DESC_IGNORE_CASE => LineOp::SortDescendingIgnoreCase,
                SORT_NATURAL => LineOp::SortNatural,
                SORT_NUMERIC => LineOp::SortNumeric,
                SORT_NUMERIC_DESC => LineOp::SortNumericDescending,
                SORT_NUMERIC_COMMA => LineOp::SortNumericComma,
                REVERSE_LINES => LineOp::Reverse,
                UNIQUE_ADJACENT => LineOp::UniqueAdjacent,
                TRIM_START => LineOp::TrimStart,
                TRIM_BOTH => LineOp::TrimBoth,
                REMOVE_EMPTY_ONLY => LineOp::RemoveEmptyOnly,
                _ => LineOp::Join,
            })?,
            PARAMETER_HINT => editor.call_tip(
                &self.languages[self.documents[self.index()].language],
                &self.completion_api,
            )?,
            COMPLETE => editor.complete(
                &self.languages[self.documents[self.index()].language],
                &self.completion_api,
                true,
            )?,
            IMPORT_LANGUAGE | IMPORT_API => {
                if let Some(path) = self.dialog(false)? {
                    if command == IMPORT_LANGUAGE {
                        self.import_language(&path)?;
                    } else {
                        self.import_api(&path)?;
                    }
                }
            }
            REMOVE_LANGUAGE => self.remove_language()?,
            ADD_NEXT => {
                editor.send(SCI_MULTIPLESELECTADDNEXT, 0, 0);
            }
            SELECT_MATCHES => {
                editor.send(SCI_MULTIPLESELECTADDEACH, 0, 0);
            }
            FIND => self.show_search()?,
            FIND_FILES => {
                self.search.folder_visible = true;
                if self.search.view.directory().is_empty() {
                    let directory = self.documents[self.index()]
                        .snapshot
                        .path
                        .as_ref()
                        .and_then(|path| path.parent().map(Path::to_path_buf))
                        .or_else(|| std::env::current_dir().ok());
                    if let Some(directory) = directory {
                        self.search.view.set_directory(&directory.to_string_lossy());
                    }
                }
                self.show_search()?;
            }
            FIND_FILES_RUN => self.start_find_files()?,
            FIND_FOLDER => self.choose_search_folder(),
            TAB_PIN => self.pin_tab(self.documents[self.index()].snapshot.id),
            TAB_LEFT | TAB_RIGHT => {
                self.event(Event::StepTab(
                    self.focused,
                    self.documents[self.index()].snapshot.id,
                    command == TAB_LEFT,
                ))?;
            }
            SEARCH_CLOSE => {
                self.search.visible = false;
                self.layout();
                editor.focus();
            }
            FIND_NEXT | FIND_PREVIOUS => self.find(command == FIND_PREVIOUS)?,
            FIND_ALL_CURRENT => self.start_find_all(false)?,
            FIND_ALL_OPEN => self.start_find_all(true)?,
            RESULTS_TOGGLE => {
                self.set_results_visible(!self.results.visible);
                if self.results.visible {
                    self.results.editor.focus();
                } else {
                    self.editor().focus();
                }
            }
            RESULTS_NEXT => self.next_result(false)?,
            RESULTS_PREVIOUS => self.next_result(true)?,
            RESULTS_ACTIVATE => self.activate_result_position(self.results.editor.position())?,
            RESULTS_CLEAR => self.clear_find_results()?,
            RESULTS_CLOSE => {
                self.set_results_visible(false);
                self.editor().focus();
            }
            RESULTS_CANCEL => {
                if let Some(job) = &self.results.job {
                    job.cancelled.store(true, Ordering::Relaxed);
                    self.result_message("Cancelling search...");
                }
            }
            REPLACE | REPLACE_ALL => self.replace(command == REPLACE_ALL)?,
            SPLIT => {
                self.clear_compare();
                if self.secondary.is_some() {
                    for id in std::mem::take(&mut self.groups[1]) {
                        if !self.groups[0].contains(&id) {
                            self.groups[0].push(id);
                        }
                    }
                    self.primary = self.index();
                    self.secondary = None;
                    self.focused = 0;
                } else {
                    let id = self.documents[self.index()].snapshot.id;
                    self.transfer_tab(id, self.groups[self.focused].len() == 1)?;
                }
                self.normalize_groups();
                self.refresh_views()?;
                self.update_tabs();
                self.editor().focus();
                self.touch();
                self.note("Each pane has its own tabs. Open in split moves a tab; Clone explicitly shares it. F6 switches panes.");
            }
            TAB_SPLIT => self.split_tab(self.documents[self.index()].snapshot.id)?,
            TAB_CLONE => self.transfer_tab(self.documents[self.index()].snapshot.id, true)?,
            MAP => {
                self.map_visible = !self.map_visible;
                self.configure_map();
                self.layout();
            }
            MARKDOWN_VIEW => self.open_markdown_view()?,
            WRAP => {
                self.wrap = !self.wrap;
                for editor in &self.editors {
                    editor.send(SCI_SETWRAPMODE, self.effective_wrap() as usize, 0);
                }
            }
            MONITOR_FILES => {
                self.monitor_files = !self.monitor_files;
                if self.monitor_files {
                    self.monitor.reset();
                }
                self.last_monitor = Instant::now() - Duration::from_secs(1);
                if let Some(index) = self.monitor_item {
                    self.menu_items[index].set_checked(self.monitor_files);
                }
                self.touch();
                self.note(if self.monitor_files {
                    "External file monitoring enabled."
                } else {
                    "External file monitoring disabled."
                });
            }
            SYMBOL_SPACE | SYMBOL_EOL | SYMBOL_NONPRINTING | SYMBOL_CONTROLS | SYMBOL_ALL
            | SYMBOL_INDENT | SYMBOL_WRAP => {
                match command {
                    SYMBOL_SPACE => self.show_symbols.whitespace = !self.show_symbols.whitespace,
                    SYMBOL_EOL => self.show_symbols.eol = !self.show_symbols.eol,
                    SYMBOL_NONPRINTING => {
                        self.show_symbols.non_printing = !self.show_symbols.non_printing
                    }
                    SYMBOL_CONTROLS => self.show_symbols.controls = !self.show_symbols.controls,
                    SYMBOL_ALL => self.show_symbols.toggle_all(),
                    SYMBOL_INDENT => {
                        self.show_symbols.indent_guides = !self.show_symbols.indent_guides
                    }
                    SYMBOL_WRAP => self.show_symbols.wrap_markers = !self.show_symbols.wrap_markers,
                    _ => unreachable!(),
                }
                self.apply_symbols();
                self.touch();
            }
            ZOOM_RESET => {
                for editor in &self.editors {
                    editor.send(SCI_SETZOOM, 0, 0);
                }
            }
            EDITOR_FONT => {
                if let Some(font) = self.choose_editor_font()? {
                    self.set_editor_font(font);
                    self.editor().focus();
                }
            }
            THEME_SYSTEM | THEME_LIGHT | THEME_DARK => {
                self.theme = match command {
                    THEME_LIGHT => "light",
                    THEME_DARK => "dark",
                    _ => "system",
                }
                .into();
                self.apply_theme();
                self.touch();
            }
            COMPARE => self.start_compare()?,
            COMPARE_SELECTION => self.compare_selected_lines()?,
            COMPARE_CLIPBOARD => self.compare_snapshot(true)?,
            COMPARE_SAVED => self.compare_snapshot(false)?,
            COMPARE_SETTINGS => self.choose_compare_options()?,
            COMPARE_CLEAR => {
                self.clear_compare();
                self.note("Compare cleared.");
            }
            DIFF_NEXT | DIFF_PREVIOUS => self.navigate_difference(command == DIFF_PREVIOUS),
            JSON_FORMAT | JSON_COMPACT => {
                let text = core::format_json(
                    &self.tool_text(&editor)?,
                    command == JSON_COMPACT,
                    self.documents[self.index()].snapshot.eol,
                )?;
                editor.replace_all(&text)?;
            }
            JSON_TREE | JSON_REFRESH => {
                self.tree_visible = command == JSON_REFRESH || !self.tree_visible;
                if self.tree_visible {
                    self.schedule_json();
                    self.json_due = Some(Instant::now());
                    self.launch_json()?;
                } else {
                    self.json_due = None;
                    self.json_rx = None;
                }
                self.layout();
            }
            EOL_CRLF | EOL_LF | EOL_CR => {
                let eol = match command {
                    EOL_LF => Eol::Lf,
                    EOL_CR => Eol::Cr,
                    _ => Eol::CrLf,
                };
                editor.send(SCI_CONVERTEOLS, eol.scintilla(), 0);
                editor.send(SCI_SETEOLMODE, eol.scintilla(), 0);
                let index = self.index();
                self.documents[index].snapshot.eol = eol;
                self.documents[index].metadata_dirty = true;
                self.documents[index].snapshot.dirty = true;
                self.touch();
                self.update_tabs();
                self.update_status();
            }
            HIDE => cocoa::hide_app(),
            HIDE_OTHERS => cocoa::hide_other_apps(),
            SHOW_ALL => cocoa::show_all_apps(),
            ABOUT => {
                message(
                    Some(&self.window),
                    concat!(
                        "rstpd ",
                        env!("CARGO_PKG_VERSION"),
                        "\nNative macOS AppKit application with statically linked Scintilla Cocoa + Lexilla.\nNo plugins, script host or updater.\n\nOption+drag: rectangular selection\nCmd+click: multiple carets\nCmd+D / Shift+Cmd+L: next / all occurrences\nF6: other pane; Ctrl+Tab: next tab\nCtrl+Space: completion; Ctrl+Shift+Space: function parameters\nCmd+mouse wheel: zoom\nOpt+Cmd+J: format JSON/JSON5; Opt+Cmd+T: JSON tree\nF7 / Shift+F7: next / previous difference\n\nCompare, JSON and Markdown refresh after edits.\nLanguage menu: import data-only language/API XML.\nClose the app to preserve all tabs, including unsaved text.\nRecovery is local plaintext in ~/Library/Application Support/rstpd\nunless --session-dir is supplied.\nFiles: 256 MiB; search/replace: 128 MiB; line and JSON tools: 16 MiB.\n\nIndependent application; not affiliated with Notepad++."
                    ),
                    cocoa::ALERT_INFO,
                    &["Close"],
                );
            }
            id if (ENCODING_BASE..ENCODING_BASE + core::encoding_options().len()).contains(&id) => {
                let encoding = core::encoding_options()[id - ENCODING_BASE].clone();
                encoding.encode(&editor.text()?)?;
                let index = self.index();
                self.documents[index].snapshot.encoding = encoding;
                self.documents[index].metadata_dirty = true;
                self.documents[index].snapshot.dirty = true;
                self.touch();
                self.update_tabs();
                self.note("Encoding will be applied on Save.");
            }
            id if (REOPEN_BASE..REOPEN_BASE + core::encoding_options().len()).contains(&id) => {
                let index = self.index();
                let path = self.documents[index]
                    .snapshot
                    .path
                    .clone()
                    .ok_or("This document has no file to reopen.")?;
                if confirm(
                    &self.window,
                    "Reload the file using this encoding? Current edits will be discarded.",
                ) {
                    let bytes = session::read_bounded(&path, core::MAX_DOCUMENT_BYTES)?;
                    let (text, encoding) =
                        core::decode(&bytes, Some(&core::encoding_options()[id - REOPEN_BASE]))?;
                    editor.set_text(&text)?;
                    let doc = &mut self.documents[index];
                    doc.snapshot.encoding = encoding;
                    doc.snapshot.eol = Eol::detect(&text);
                    doc.snapshot.disk_hash = Some(session::fingerprint(&bytes));
                    doc.snapshot.dirty = false;
                    doc.base_dirty = false;
                    doc.metadata_dirty = false;
                    doc.revision += 1;
                    doc.styled_revision = None;
                    self.invalidate_tools(self.documents[index].snapshot.id);
                    self.touch();
                    self.refresh_views()?;
                    self.update_tabs();
                }
            }
            id if (LANGUAGE_BASE..LANGUAGE_BASE + self.languages.len()).contains(&id) => {
                let index = self.index();
                self.documents[index].language = id - LANGUAGE_BASE;
                self.documents[index].revision += 1;
                self.documents[index].styled_revision = None;
                self.documents[index].snapshot.language =
                    self.languages[id - LANGUAGE_BASE].name.clone();
                self.refresh_views()?;
                self.touch();
                self.update_status();
            }
            _ => return Err(format!("Unknown command: {command}")),
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<()> {
        self.poll_monitor();
        self.poll_find_results()?;
        while let Ok((revision, result)) = self.recovery.rx.try_recv() {
            self.recovery_busy = false;
            match result {
                Ok(()) => {
                    self.recovered_revision = revision;
                    self.recovery_error = None;
                }
                Err(error) => {
                    self.recovery_error = Some(error);
                }
            }
            self.update_status();
        }
        if let Some(rx) = &self.compare_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.compare_rx = None;
                    if let Err(error) = self.apply_compare(result) {
                        self.note(format!("Compare paused: {error}"));
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.compare_rx = None;
                    return Err("Compare worker stopped unexpectedly.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.comparing
            && self.compare_rx.is_none()
            && self.compare_due.is_some_and(|due| Instant::now() >= due)
        {
            self.compare_due = None;
            if let Err(error) = self.launch_compare() {
                self.note(format!("Compare paused: {error}"));
            }
        }
        if let Some(rx) = &self.json_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.json_rx = None;
                    self.apply_json(result)?;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.json_rx = None;
                    return Err("JSON worker stopped unexpectedly.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.tree_visible
            && self.json_rx.is_none()
            && self.json_due.is_some_and(|due| Instant::now() >= due)
        {
            self.json_due = None;
            if let Err(error) = self.launch_json() {
                self.note(format!("JSON paused: {error}"));
            }
        }
        if let Some(rx) = &self.highlight_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.highlight_rx = None;
                    if let Some(index) = self.documents.iter().position(|doc| {
                        doc.snapshot.id == result.document
                            && doc.revision == result.revision
                            && self.languages[doc.language].uses_container()
                            && self.languages[doc.language].name == result.language
                    }) {
                        self.documents[index].styled_revision = Some(result.revision);
                        self.scratch.attach(&self.documents[index].handle);
                        match result.result {
                            Ok(highlight) => self.scratch.highlight(&highlight)?,
                            Err(error) => {
                                self.scratch.clear_styles();
                                self.note(format!("Highlighting paused: {error}"));
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.highlight_rx = None;
                    return Err("Highlighting worker stopped unexpectedly.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.launch_highlight()?;
        self.poll_markdown_view()?;
        if self.revision != self.recovered_revision
            && !self.recovery_busy
            && self.last_autosave.elapsed() >= Duration::from_secs(3)
        {
            self.recovery.submit(self.revision, self.snapshot()?)?;
            self.recovery_busy = true;
            self.last_autosave = Instant::now();
            self.update_status();
        }
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        // The flush blocks on a full recovery write; leave the reason on the status bar
        // so the dialog below (which pumps the main loop) renders it if anything fails.
        self.note("Saving recovery before exit...");
        let saved = self
            .snapshot()
            .and_then(|snapshot| self.recovery.flush(self.revision + 1, snapshot));
        if let Err(error) = saved {
            self.recovery_error = Some(error.clone());
            self.update_status();
            let unsaved = self
                .documents
                .iter()
                .filter(|doc| doc.snapshot.dirty)
                .count();
            if message(
                Some(&self.window),
                &format!(
                    "Recovery could not be saved: {error}\n\nQuit anyway? {unsaved} tab(s) with unsaved edits will be lost.\nChoose Cancel to stay open and save them with File > Save as."
                ),
                cocoa::ALERT_ERROR,
                &["Cancel", "Quit anyway"],
            ) != 1
            {
                return Ok(());
            }
        }
        if let Some(job) = &self.results.job {
            job.cancelled.store(true, Ordering::Relaxed);
        }
        self.exiting = true;
        self.markdown_view = None;
        self.window.hide();
        self.window.destroy();
        Ok(())
    }

    fn event(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Launch(request) => {
                self.window.present();
                let mut failures = Vec::new();
                for path in request.language_paths {
                    if let Err(error) = self.import_language(&path) {
                        failures.push(error);
                    }
                }
                for path in request.paths {
                    if let Err(error) = self.open_path(&path, None) {
                        failures.push(error);
                    }
                }
                for path in request.api_paths {
                    if let Err(error) = self.import_api(&path) {
                        failures.push(error);
                    }
                }
                self.editor().focus();
                if !failures.is_empty() {
                    return Err(failures.join("\n"));
                }
            }
            Event::Command(command) => self.command(command)?,
            Event::Close => self.close()?,
            Event::Error(error) => return Err(error),
            Event::Theme => {
                if self.theme == "system" {
                    self.apply_theme();
                }
            }
            Event::MoveTab(pane, id, requested) => self.move_tab(pane, id, requested)?,
            Event::PinTab(id) => self.pin_tab(id),
            Event::SplitTab(pane, id) | Event::CloneTab(pane, id) => {
                let clone = matches!(event, Event::CloneTab(_, _));
                if pane > 1 || !self.groups[pane].contains(&id) {
                    return Err("This tab is no longer open in the source pane.".into());
                }
                self.focus_pane(pane);
                self.transfer_tab(id, clone)?;
            }
            Event::CompareTabs(current, target) => self.compare_tabs(current, target)?,
            Event::TabMenu(pane, id, action) => {
                if !self.groups[pane].contains(&id) {
                    return Ok(());
                }
                match action {
                    cocoa::TAB_PIN => self.pin_tab(id),
                    cocoa::TAB_MOVE_LEFT | cocoa::TAB_MOVE_RIGHT => {
                        let previous = action == cocoa::TAB_MOVE_LEFT;
                        self.focus_pane(pane);
                        self.event(Event::StepTab(pane, id, previous))?;
                    }
                    cocoa::TAB_SPLIT => {
                        self.focus_pane(pane);
                        self.split_tab(id)?;
                    }
                    cocoa::TAB_COMPARE => {
                        self.compare_tabs(self.tab_current.get(), id)?;
                    }
                    cocoa::TAB_CLONE => {
                        self.focus_pane(pane);
                        self.transfer_tab(id, true)?;
                    }
                    _ => {}
                }
            }
            Event::StepTab(pane, id, previous) => {
                if let Some(index) = self.groups[pane].iter().position(|entry| *entry == id) {
                    let requested = if previous {
                        index.saturating_sub(1)
                    } else {
                        (index + 1).min(self.groups[pane].len() - 1)
                    };
                    self.move_tab(pane, id, requested)?;
                }
            }
            Event::NewInPane(pane) => {
                if pane > 1 || (pane == 1 && self.secondary.is_none()) {
                    return Ok(());
                }
                self.focus_pane(pane);
                self.new_document()?;
            }
            Event::Tab(pane, id) | Event::CloseTab(pane, id) => {
                if pane > 1 || !self.groups[pane].contains(&id) {
                    return Ok(());
                }
                self.focus_pane(pane);
                if let Some(index) = self.documents.iter().position(|d| d.snapshot.id == id) {
                    let close = matches!(event, Event::CloseTab(_, _));
                    if self.comparing && (close || index != self.index()) {
                        self.clear_compare();
                    }
                    self.switch(index)?;
                    if close {
                        self.close_document()?;
                    }
                }
            }
            Event::NextTab(previous) => {
                let group = &self.groups[self.focused];
                let len = group.len();
                let position = group
                    .iter()
                    .position(|id| *id == self.documents[self.index()].snapshot.id)
                    .ok_or("The active document is outside its pane.")?;
                let id = group[(position + if previous { len - 1 } else { 1 }) % len];
                let index = document_position(&self.documents, id)
                    .ok_or("The next tab is no longer open.")?;
                if self.comparing {
                    self.clear_compare();
                }
                self.switch(index)?;
            }
            Event::OtherPane => {
                if self.secondary.is_some() {
                    self.focus_pane(1 - self.focused);
                    self.editor().focus();
                }
            }
            Event::Escape => {
                if self.results.has_focus() {
                    self.command(RESULTS_CLOSE)?;
                    return Ok(());
                }
                self.editor().send(SCI_AUTOCCANCEL, 0, 0);
                self.editor().send(SCI_CALLTIPCANCEL, 0, 0);
                if self.search.visible {
                    self.command(SEARCH_CLOSE)?;
                }
            }
            Event::Focus(pane, id) => {
                if self.pane_ids[pane].get() == id
                    && (pane == 0 || self.secondary.is_some())
                    && self.editors[pane].has_focus()
                {
                    self.focus_pane(pane);
                }
            }
            Event::Updated(pane, id) => {
                if self.pane_ids[pane].get() == id {
                    self.editors[pane].update_line_number_margin();
                    if self.compare_aligned {
                        let editor = &self.editors[pane];
                        let visible = editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
                        let expected = self.compare_row.saturating_sub(self.compare_leading[pane]);
                        let zoom = editor.send(SCI_GETZOOM, 0, 0);
                        if self.editors[1 - pane].send(SCI_GETZOOM, 0, 0) != zoom {
                            self.editors[1 - pane].send(SCI_SETZOOM, zoom as usize, 0);
                        }
                        let row = if visible == expected as isize {
                            self.compare_row
                        } else if visible <= 0 {
                            0
                        } else {
                            visible as usize + self.compare_leading[pane]
                        };
                        self.align_compare_row(row);
                    }
                }
                if pane == self.focused && self.pane_ids[pane].get() == id {
                    let index = self.index();
                    let editor = self.editor();
                    let position = editor.position();
                    if self.documents[index].snapshot.caret != position {
                        self.documents[index].snapshot.caret = position;
                        self.touch();
                        if editor.send(SCI_CALLTIPACTIVE, 0, 0) != 0 {
                            editor.call_tip(
                                &self.languages[self.documents[index].language],
                                &self.completion_api,
                            )?;
                        }
                    }
                    self.update_map_view();
                    if self.comparing && self.secondary.is_some() {
                        let visible = editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
                        if !self.compare_options.align {
                            let other = &self.editors[1 - pane];
                            let source = editor
                                .send(SCI_DOCLINEFROMVISIBLE, visible.max(0) as usize, 0)
                                .max(0) as usize;
                            let target =
                                core::corresponding_line(&self.differences, source, pane == 1);
                            let line = other.send(SCI_VISIBLEFROMDOCLINE, target, 0).max(0);
                            if other.send(SCI_GETFIRSTVISIBLELINE, 0, 0) != line {
                                other.send(SCI_SETFIRSTVISIBLELINE, line as usize, 0);
                            }
                        } else if !self.compare_aligned && !self.compare_jump {
                            self.compare_row = self.current_compare_row();
                            self.compare_native_row[pane] = visible.max(0) as usize;
                        }
                    }
                    self.update_status();
                }
            }
            Event::Changed(_pane, id) => {
                if let Some(index) = self.documents.iter().position(|doc| doc.snapshot.id == id) {
                    self.last_zero_match = None;
                    self.scratch.attach(&self.documents[index].handle);
                    if self.scratch.length() > core::MAX_DOCUMENT_BYTES {
                        self.scratch.send(SCI_UNDO, 0, 0);
                        return Err(
                            "The edit was undone because it exceeded the 256 MiB document limit."
                                .into(),
                        );
                    }
                    let doc = &mut self.documents[index];
                    let dirty = doc.base_dirty
                        || doc.metadata_dirty
                        || self.scratch.send(SCI_GETMODIFY, 0, 0) != 0;
                    let changed = doc.snapshot.dirty != dirty;
                    doc.snapshot.dirty = dirty;
                    doc.revision += 1;
                    doc.last_edit = Instant::now();
                    self.invalidate_tools(id);
                    self.touch();
                    if changed {
                        self.update_tabs();
                    }
                    self.update_status();
                }
            }
            Event::Style(pane, id) => {
                if self.pane_ids[pane].get() == id
                    && let Some(index) = self.documents.iter().position(|doc| doc.snapshot.id == id)
                    && self.languages[self.documents[index].language].uses_container()
                    && self.editors[pane].send(SCI_GETENDSTYLED, 0, 0)
                        < self.editors[pane].length() as isize
                {
                    self.documents[index].styled_revision = None;
                }
            }
            Event::Character(pane, id, ch) => {
                if pane == self.focused && self.pane_ids[pane].get() == id {
                    let editor = self.editor();
                    let language = &self.languages[self.documents[self.index()].language];
                    if char::from_u32(ch as u32).is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        editor.complete(language, &self.completion_api, false)?;
                    }
                    if ch == b'.' as i32 {
                        editor.complete(language, &self.completion_api, true)?;
                    }
                    editor.call_tip(language, &self.completion_api)?;
                    if ch == b'\n' as i32 && editor.send(SCI_GETSELECTIONS, 0, 0) == 1 {
                        let line = editor.send(SCI_LINEFROMPOSITION, editor.position(), 0) as usize;
                        if line > 0 {
                            editor.send(
                                SCI_SETLINEINDENTATION,
                                line,
                                editor.send(SCI_GETLINEINDENTATION, line - 1, 0),
                            );
                            let pos = editor.send(SCI_GETLINEINDENTPOSITION, line, 0) as usize;
                            editor.select(pos..pos);
                        }
                    }
                }
            }
            Event::Tree(index) => {
                if self.json_document != Some(self.documents[self.index()].snapshot.id) {
                    self.note("JSON tree is updating; navigation resumes when parsing completes.");
                } else if let Some(node) = self.json_nodes.get(index) {
                    self.editor().select(node.span.clone());
                    self.note(format!(
                        "JSON pointer: {}",
                        if node.pointer.is_empty() {
                            "/"
                        } else {
                            &node.pointer
                        }
                    ));
                }
            }
            Event::Uris(text) => {
                let mut failures = Vec::new();
                for dropped in parse_dropped_paths(&text) {
                    match dropped {
                        Ok(path) => {
                            if let Err(error) = self.open_path(&path, None) {
                                failures.push(error);
                            }
                        }
                        Err(error) => failures.push(error),
                    }
                }
                if let Some(first) = failures.first() {
                    return Err(match failures.len() {
                        1 => first.clone(),
                        count => format!("{first} ({} more file(s) also failed.)", count - 1),
                    });
                }
            }
            Event::Map(y) => {
                let first = self.map.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
                let height = self.map.send(SCI_TEXTHEIGHT, 0, 0).max(1);
                let line = (first + y.max(0) as isize / height)
                    .min(self.editor().send(SCI_GETLINECOUNT, 0, 0) - 1)
                    .max(0);
                self.editor().send(SCI_GOTOLINE, line as usize, 0);
                self.editor().focus();
            }
            Event::MapScroll(delta) => {
                self.map.send(SCI_LINESCROLL, 0, delta);
            }
            Event::CompareScroll(pane, id, delta) => {
                if self.compare_aligned && self.pane_ids[pane].get() == id {
                    self.align_compare_row(self.compare_row.saturating_add_signed(delta));
                }
            }
            Event::ResultActivate(position) => self.activate_result_position(position)?,
        }
        Ok(())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.window.destroy();
    }
}

#[cfg(any(test, feature = "gui-tests"))]
pub mod tests;

thread_local! {
    static RESULTS_VIEW: Cell<*mut std::ffi::c_void> = const { Cell::new(std::ptr::null_mut()) };
}

fn results_has_focus() -> bool {
    RESULTS_VIEW
        .with(|view| !view.get().is_null() && unsafe { cocoa::is_first_responder(view.get()) })
}

fn keyboard(event: cocoa::KeyEvent) -> bool {
    const ESCAPE: u32 = 53;
    const TAB: u32 = 48;
    const RETURN: u32 = 36;
    const KEYPAD_ENTER: u32 = 76;
    const SPACE: u32 = 49;
    const PAGE_UP: u32 = 116;
    const PAGE_DOWN: u32 = 121;
    const F3: u32 = 99;
    const F4: u32 = 118;
    const F6: u32 = 97;
    const F7: u32 = 98;

    if event.command() {
        // Standard Cmd shortcuts are handled by native menu key equivalents.
        return false;
    }
    let results = results_has_focus();
    if results && !event.control() && !event.option() {
        match event.key_code {
            RETURN | KEYPAD_ENTER => {
                queue(Event::Command(RESULTS_ACTIVATE));
                return true;
            }
            ESCAPE => {
                queue(Event::Command(RESULTS_CLOSE));
                return true;
            }
            _ => {}
        }
    }
    if event.text_input {
        let special = matches!(
            event.key_code,
            ESCAPE | F3 | F4 | F6 | F7 | PAGE_UP | PAGE_DOWN
        );
        if !special && (!event.control() || event.key_code != SPACE) {
            return false;
        }
    }
    if event.control() {
        match event.key_code {
            TAB => {
                queue(Event::NextTab(event.shift()));
                return true;
            }
            PAGE_UP if event.shift() => {
                queue(Event::Command(TAB_LEFT));
                return true;
            }
            PAGE_DOWN if event.shift() => {
                queue(Event::Command(TAB_RIGHT));
                return true;
            }
            SPACE => {
                queue(Event::Command(if event.shift() {
                    PARAMETER_HINT
                } else {
                    COMPLETE
                }));
                return true;
            }
            _ => {}
        }
        return false;
    }
    if event.option() {
        return false;
    }
    match event.key_code {
        F3 => queue(Event::Command(if event.shift() {
            FIND_PREVIOUS
        } else {
            FIND_NEXT
        })),
        F4 => queue(Event::Command(if event.shift() {
            RESULTS_PREVIOUS
        } else {
            RESULTS_NEXT
        })),
        F6 => queue(Event::OtherPane),
        F7 => queue(Event::Command(if event.shift() {
            DIFF_PREVIOUS
        } else {
            DIFF_NEXT
        })),
        ESCAPE => queue(Event::Escape),
        _ => return false,
    }
    true
}

pub fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (mut paths, mut language_paths, mut api_paths) = (Vec::new(), Vec::new(), Vec::new());
    let mut session_dir = None;
    let mut positional = false;
    while let Some(arg) = args.next() {
        if positional {
            paths.push(PathBuf::from(arg));
        } else if arg == "--" {
            positional = true;
        } else if arg == "--help" || arg == "-h" {
            println!(
                "rstpd {}\nUsage: rstpd [--session-dir DIR] [--import-language XML] [--completion-api XML] [--] [FILES...]\nNative macOS AppKit editor. Quit the app to preserve unsaved tabs.",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        } else if arg == "--version" {
            println!("rstpd {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        } else if arg == "--session-dir" {
            session_dir = Some(PathBuf::from(
                args.next().ok_or("--session-dir requires a directory.")?,
            ));
        } else if arg == "--import-language" {
            language_paths.push(PathBuf::from(
                args.next()
                    .ok_or("--import-language requires an XML file.")?,
            ));
        } else if arg == "--completion-api" {
            api_paths.push(PathBuf::from(
                args.next()
                    .ok_or("--completion-api requires an XML file.")?,
            ));
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(format!(
                "Unknown option: {}. Use -- before filenames beginning with '-'.",
                arg.to_string_lossy()
            ));
        } else {
            paths.push(PathBuf::from(arg));
        }
    }
    cocoa::init(false)?;
    cocoa::set_open_files_handler(|paths| {
        if paths.is_empty() {
            return;
        }
        match LaunchRequest::new(paths, vec![], vec![]) {
            Ok(request) => queue(Event::Launch(request)),
            Err(error) => queue(Event::Error(error)),
        }
    });
    let directory = match session_dir {
        Some(path) => path,
        None => session::macos_default_directory()?,
    };
    let lock = match session::try_lock_directory(&directory)? {
        Some(lock) => lock,
        None => {
            let mut forwarded = paths;
            EVENTS.with(|events| {
                for event in events.borrow_mut().drain(..) {
                    if let Event::Launch(request) = event {
                        forwarded.extend(request.paths);
                    }
                }
            });
            let request = LaunchRequest::new(forwarded, language_paths, api_paths)?;
            instance::forward(&directory, &request)?;
            return Ok(());
        }
    };
    let mut app = App::new_with_lock(&directory, lock)?;
    RESULTS_VIEW.with(|view| view.set(app.results.editor.raw_view()));
    for path in language_paths {
        app.import_language(&path)?;
    }
    for path in paths {
        if let Err(error) = app.open_path(&path, None) {
            show_error(&error);
        }
    }
    if app.documents.is_empty() {
        app.new_document()?;
    }
    for path in api_paths {
        app.import_api(&path)?;
    }
    app.window.show();
    app.apply_theme();
    app.layout();
    app.editor().focus();
    if let Some(warning) = app.startup_warning.take() {
        message(
            Some(&app.window),
            &warning,
            cocoa::ALERT_WARNING,
            &["Close"],
        );
    }
    let app = Rc::new(RefCell::new(app));
    let state = app.clone();
    let mut last_tick = Instant::now();
    let mut server = instance::Server::new(&directory)?;
    cocoa::run(16, move || {
        for request in server.poll() {
            queue(match request {
                Ok(request) => Event::Launch(request),
                Err(error) => Event::Error(error),
            });
        }
        let mut exiting = false;
        for _ in 0..512 {
            let event = EVENTS.with(|events| events.borrow_mut().pop_front());
            let Some(event) = event else {
                break;
            };
            let result = state.borrow_mut().event(event);
            if let Err(error) = result {
                eprintln!("rstpd: {error}");
                show_error(&error);
            }
            if state.borrow().exiting {
                exiting = true;
                break;
            }
        }
        if last_tick.elapsed() >= Duration::from_millis(250) {
            let result = state.borrow_mut().tick();
            if let Err(error) = result {
                eprintln!("rstpd: {error}");
                show_error(&error);
            }
            last_tick = Instant::now();
        }
        if exiting {
            cocoa::stop();
        }
    });
    if !app.borrow().exiting {
        return Err("The AppKit event loop stopped before recovery was saved.".into());
    }
    Ok(())
}
