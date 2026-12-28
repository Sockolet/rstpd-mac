use super::*;

thread_local! {
    static EXPECTED_MESSAGES: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn consume_expected_message() -> bool {
    EXPECTED_MESSAGES.with(|count| {
        let remaining = count.get();
        count.set(remaining.saturating_sub(1));
        remaining > 0
    })
}

struct DirectoryCleanup(PathBuf);

impl Drop for DirectoryCleanup {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "Could not remove test directory {}: {error}",
                self.0.display()
            );
        }
    }
}

fn pump(app: &mut App) {
    crate::cocoa::pump_events();
    for iteration in 0..4096 {
        let event = EVENTS.with(|events| events.borrow_mut().pop_front());
        let Some(event) = event else {
            break;
        };
        app.event(event).unwrap();
        assert!(iteration < 4095, "AppKit events did not settle");
    }
    app.tick().unwrap();
}

fn wait_for(app: &mut App, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        pump(app);
        if ready(app) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Background operation timed out: {}",
            app.note
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn text(app: &mut App, value: &str) {
    app.editor().set_text(value).unwrap();
    pump(app);
}

fn contrast(foreground: u32, background: u32) -> f64 {
    let luminance = |color: u32| {
        [0.2126, 0.7152, 0.0722]
            .iter()
            .enumerate()
            .map(|(index, weight)| {
                let value = ((color >> (index * 8)) & 255) as f64 / 255.0;
                weight
                    * if value <= 0.04045 {
                        value / 12.92
                    } else {
                        ((value + 0.055) / 1.055).powf(2.4)
                    }
            })
            .sum::<f64>()
    };
    let (a, b) = (luminance(foreground), luminance(background));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn style_font(editor: &Editor, style: usize) -> String {
    let size = unsafe { editor.send_raw(SCI_STYLEGETFONT, style, 0) } as usize;
    let mut bytes = vec![0; size + 1];
    unsafe {
        editor.send_raw(SCI_STYLEGETFONT, style, bytes.as_mut_ptr() as isize);
    }
    bytes.truncate(size);
    String::from_utf8(bytes).unwrap()
}

fn respond_to_font_dialog(app: &mut App, selection: &EditorFont, accept: bool) -> Result<()> {
    let initial = app.editor_font.clone();
    crate::cocoa::test_take_font_dialog_opened();
    crate::cocoa::test_set_font_dialog_response(accept.then_some(selection));
    let result = app.command(EDITOR_FONT);
    assert!(
        crate::cocoa::test_take_font_dialog_opened(),
        "The font command must open the native font chooser"
    );
    assert_eq!(crate::cocoa::test_font_dialog_initial(), Some(initial));
    result
}

fn exercise_editor_font_selection(app: &mut App) {
    assert_eq!(app.editor_font, EditorFont::default());
    text(app, "font sample\nsecond line\n");
    app.editor().replace(0..0, "x").unwrap();
    app.editor().select(3..8);
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    app.command(MAP).unwrap();
    app.editors[0].send(SCI_SETZOOM, 4, 0);
    app.editors[1].send(SCI_SETZOOM, 3, 0);
    pump(app);
    let original = serde_json::to_value(app.snapshot().unwrap().documents).unwrap();
    let original_revision = app.revision;
    let document_revision = app.documents[app.index()].revision;
    let selection = app.editor().selection();
    let caret = app.editor().position();
    let undo = app.editor().send(SCI_CANUNDO, 0, 0);
    let font = EditorFont::new("Helvetica", 1250).unwrap();
    respond_to_font_dialog(app, &font, false).unwrap();
    pump(app);
    assert_eq!(app.editor_font, EditorFont::default());
    assert_eq!(
        app.revision, original_revision,
        "Cancelling must not modify session settings"
    );
    assert_eq!(app.editors[0].send(SCI_GETZOOM, 0, 0), 4);
    assert_eq!(app.editors[1].send(SCI_GETZOOM, 0, 0), 3);
    assert_eq!(
        serde_json::to_value(app.snapshot().unwrap().documents).unwrap(),
        original
    );

    respond_to_font_dialog(app, &font, true).unwrap();
    pump(app);
    assert_eq!(app.editor_font, font);
    assert_eq!(app.documents[app.index()].revision, document_revision);
    assert_eq!(
        serde_json::to_value(app.snapshot().unwrap().documents).unwrap(),
        original,
        "Changing the font must not change text, document metadata, dirty flags or caret"
    );
    assert_eq!(app.editor().selection(), selection);
    assert_eq!(app.editor().position(), caret);
    assert_eq!(app.editor().send(SCI_CANUNDO, 0, 0), undo);
    for editor in &app.editors {
        assert_eq!(editor.send(SCI_GETZOOM, 0, 0), 0);
        for style in [0, 1, 32, 33, 38] {
            assert_eq!(style_font(editor, style), "Helvetica");
            assert_eq!(editor.send(SCI_STYLEGETSIZEFRACTIONAL, style, 0), 1250);
        }
    }
    assert_eq!(style_font(&app.map, 32), "Helvetica");
    assert_eq!(app.map.send(SCI_STYLEGETSIZEFRACTIONAL, 32, 0), 200);
    assert_eq!(app.map.send(SCI_GETMARGINWIDTHN, 0, 0), 0);
    app.editors[0].send(SCI_SETZOOM, 5, 0);
    app.command(ZOOM_RESET).unwrap();
    pump(app);
    assert_eq!(app.editor().send(SCI_STYLEGETSIZEFRACTIONAL, 32, 0), 1250);
    assert_eq!(app.editor().send(SCI_GETZOOM, 0, 0), 0);
    assert_eq!(app.snapshot().unwrap().editor_font, font);

    let before = app.editor_font.clone();
    crate::cocoa::test_take_font_dialog_opened();
    crate::cocoa::test_set_font_dialog_response_parts("Helvetica", 7300);
    app.command(EDITOR_FONT).unwrap();
    assert!(crate::cocoa::test_take_font_dialog_opened());
    assert_eq!(
        app.editor_font, before,
        "Sizes outside 4-72 pt are rejected"
    );

    app.command(MAP).unwrap();
    app.command(SPLIT).unwrap();
    pump(app);
}

fn wait_for_viewer(app: &mut App, script: &str, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        pump(app);
        let actual = app
            .markdown_view
            .as_ref()
            .expect("viewer is open")
            .window
            .test_eval(script);
        if actual == expected {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "{script}: expected {expected:?}, got {actual:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn exercise_markdown_viewer(app: &mut App, directory: &Path) {
    let folder = directory.join("md viewer");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("dot.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="7"/>"#,
    )
    .unwrap();
    let path = folder.join("read me.md");
    let source = concat!(
        "# Title\n\n**bold**\n\n![local](dot.svg)\n\n![remote](https://example.invalid/a.png)\n\n",
        "<img src=\"x\" onerror=\"document.title='ran'\"><script>document.title='ran'</script>\n\n",
        "</main>\n\n[other](other.md) [jump](#title)\n",
    );
    fs::write(&path, source).unwrap();
    app.open_path(&path, None).unwrap();
    let toolbar = app.toolbar.as_ref().unwrap();
    let last = toolbar.item_count() - 1;
    assert_eq!(toolbar.item_info(last).unwrap().3, MARKDOWN_VIEW as u32);
    toolbar.trigger_item(last);
    wait_for_viewer(
        app,
        "document.querySelector('h1#title')?.textContent",
        "Title",
    );
    wait_for_viewer(app, "document.querySelector('strong').textContent", "bold");
    wait_for_viewer(
        app,
        "document.querySelector('img[alt=local]').naturalWidth",
        "7",
    );
    wait_for_viewer(
        app,
        "document.querySelector('.rstpd-blocked-image').textContent",
        "remote",
    );
    wait_for_viewer(app, "document.scripts.length + document.title", "0");

    // Edits appear without reopening, and commands from another tab retarget the window.
    app.editor().replace(0..0, "Live edit\n\n").unwrap();
    wait_for_viewer(app, "document.querySelector('p').textContent", "Live edit");
    app.editor()
        .replace(0..0, &"filler\n\n".repeat(200))
        .unwrap();
    wait_for_viewer(app, "document.querySelector('p').textContent", "filler");
    app.markdown_view.as_ref().unwrap().window.test_page_down();
    wait_for_viewer(app, "document.body.scrollTop > 100", "1");
    wait_for_viewer(
        app,
        "document.body.scrollTo(0, 900); document.body.scrollTop",
        "900",
    );
    app.editor().replace(0..6, "Edited").unwrap();
    wait_for_viewer(app, "document.querySelector('p').textContent", "Edited");
    wait_for_viewer(app, "document.body.scrollTop", "900");
    app.editor().send(SCI_UNDO, 0, 0);
    app.editor().send(SCI_UNDO, 0, 0);
    app.command(THEME_DARK).unwrap();
    wait_for_viewer(
        app,
        "matchMedia('(prefers-color-scheme: dark)').matches",
        "1",
    );
    app.command(THEME_SYSTEM).unwrap();
    app.editor().send(SCI_UNDO, 0, 0);
    pump(app);
    app.new_document().unwrap();
    text(app, "second *document*");
    app.command(MARKDOWN_VIEW).unwrap();
    wait_for_viewer(app, "document.querySelector('em')?.textContent", "document");

    app.markdown_view
        .as_ref()
        .unwrap()
        .window
        .perform(crate::cocoa::ViewerAction::Close);
    wait_for(app, |app| app.markdown_view.is_none());
}

fn exercise_symbols_results_and_counts(app: &mut App) {
    text(app, "A\u{e9}\u{1f680}\r\ne\u{301}\t\0\u{4e2d}");
    assert!(app.status.text().contains("|   10 characters   |"));
    app.editor().select(3..7);
    pump(app);
    assert!(app.status.text().contains("1 of 10 characters"));
    let initial = app.editor().text().unwrap();
    let before = (
        app.editor().send(SCI_GETMODIFY, 0, 0),
        app.editor().send(SCI_CANUNDO, 0, 0),
    );
    if let Some((_, index)) = app.symbol_items.iter().find(|(id, _)| *id == SYMBOL_ALL) {
        app.menu_items[*index].activate();
    }
    pump(app);
    assert!(app.show_symbols.all_characters());
    app.command(SYMBOL_INDENT).unwrap();
    app.command(SYMBOL_WRAP).unwrap();
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    pump(app);
    for theme in [THEME_LIGHT, THEME_DARK] {
        app.command(theme).unwrap();
        pump(app);
        for editor in &app.editors {
            assert_eq!(editor.send(SCI_GETVIEWWS, 0, 0), 1);
            assert_eq!(editor.send(SCI_GETVIEWEOL, 0, 0), 1);
            assert_eq!(editor.send(SCI_GETINDENTATIONGUIDES, 0, 0), 3);
            assert_eq!(editor.send(SCI_GETWRAPVISUALFLAGS, 0, 0), 1);
            assert_eq!(editor.text().unwrap(), initial);
        }
    }
    assert_eq!(
        (
            app.editor().send(SCI_GETMODIFY, 0, 0),
            app.editor().send(SCI_CANUNDO, 0, 0)
        ),
        before
    );
    assert_eq!(app.map.send(SCI_GETVIEWWS, 0, 0), 0);
    app.editors[0].select(3..7);
    app.editors[1].select(0..3);
    app.event(Event::OtherPane).unwrap();
    pump(app);
    assert!(app.status.text().contains("2 of 10 characters"));
    app.event(Event::OtherPane).unwrap();
    pump(app);
    assert!(app.status.text().contains("1 of 10 characters"));
    app.command(SYMBOL_EOL).unwrap();
    let index = app
        .symbol_items
        .iter()
        .find(|(id, _)| *id == SYMBOL_ALL)
        .unwrap()
        .1;
    assert!(!app.menu_items[index].is_checked());
    app.command(SYMBOL_ALL).unwrap();
    assert!(app.menu_items[index].is_checked());
    app.command(SPLIT).unwrap();
    pump(app);
    let first = app.index();
    let first_id = app.documents[first].snapshot.id;
    text(app, "\u{e9} alpha\r\nalpha\n");
    app.new_document().unwrap();
    assert_eq!(app.editor().send(SCI_GETVIEWWS, 0, 0), 1);
    assert!(app.status.text().contains("0 characters"));
    text(app, "alpha beta alpha");
    let second = app.index();
    let second_id = app.documents[second].snapshot.id;
    app.command(FIND).unwrap();
    app.search.view.set_mode(0);
    app.search.view.set_query("alpha");
    for size in [(780, 600), (1280, 840)] {
        app.window.resize(size.0, size.1);
        wait_for(app, |app| app.search.view.query_width() > 100);
        assert!(
            app.search.view.controls_do_not_overlap(),
            "Search controls overlap at {size:?}"
        );
    }
    app.search.view.trigger_button(FIND_ALL_CURRENT);
    wait_for(app, |app| {
        app.results.job.is_none() && app.results.data.is_some()
    });
    assert_eq!(app.results.data.as_ref().unwrap().count(), 2);
    assert!(app.results.view.is_visible());
    assert_eq!(app.results.editor.send(SCI_GETREADONLY, 0, 0), 1);
    app.command(FIND_ALL_OPEN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 4);
    assert_eq!(app.results.data.as_ref().unwrap().files.len(), 2);
    assert_eq!(app.results.links.len(), 4);
    app.command(RESULTS_NEXT).unwrap();
    pump(app);
    assert_eq!(app.documents[app.index()].snapshot.id, first_id);
    assert_eq!(app.editor().selection(), 3..8);
    assert!(app.status.text().contains("5 of "));
    app.command(RESULTS_NEXT).unwrap();
    assert_eq!(
        app.editor().range(app.editor().selection()).unwrap(),
        "alpha"
    );
    app.command(RESULTS_NEXT).unwrap();
    pump(app);
    assert_eq!(app.documents[app.index()].snapshot.id, second_id);
    assert_eq!(app.editor().selection(), 0..5);
    app.command(RESULTS_PREVIOUS).unwrap();
    pump(app);
    assert_eq!(app.documents[app.index()].snapshot.id, first_id);
    let row = app.results.links[2].row;
    let position = app.results.editor.send(SCI_POSITIONFROMLINE, row, 0) as usize;
    app.event(Event::ResultActivate(position)).unwrap();
    pump(app);
    assert_eq!(app.documents[app.index()].snapshot.id, second_id);
    let divider = app.content.results_position();
    app.content.set_results_position(divider.saturating_sub(40));
    pump(app);
    assert_ne!(app.content.results_position(), divider);
    for theme in [THEME_LIGHT, THEME_DARK] {
        app.command(theme).unwrap();
        pump(app);
        assert_eq!(app.results.editor.send(SCI_GETREADONLY, 0, 0), 1);
        assert_eq!(
            app.results.editor.send(SCI_STYLEGETBACK, 32, 0),
            app.palette.background as isize
        );
    }
    app.editor()
        .select(app.editor().length()..app.editor().length());
    app.editor()
        .replace(app.editor().length()..app.editor().length(), "!")
        .unwrap();
    pump(app);
    let caret = app.editor().position();
    app.event(Event::ResultActivate(position)).unwrap();
    assert!(app.note.contains("changed since the search"));
    assert_eq!(app.editor().position(), caret);
    app.command(RESULTS_TOGGLE).unwrap();
    app.command(RESULTS_TOGGLE).unwrap();
    pump(app);
    assert!(
        app.results.has_focus(),
        "Results must receive keyboard focus"
    );
    let old_text = app.editor().text().unwrap();
    app.command(PASTE).unwrap();
    assert_eq!(app.editor().text().unwrap(), old_text);
    app.command(SELECT_ALL).unwrap();
    assert_eq!(
        app.results.editor.selection(),
        0..app.results.editor.length()
    );
    app.command(RESULTS_CLOSE).unwrap();
    pump(app);
    assert!(!app.results.view.is_visible());
    app.command(UNDO).unwrap();
    pump(app);
    app.command(FIND_ALL_OPEN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    app.results
        .editor
        .send(SCI_GOTOLINE, app.results.links[2].row, 0);
    app.command(RESULTS_ACTIVATE).unwrap();
    pump(app);
    assert_eq!(app.documents[app.index()].snapshot.id, second_id);
    app.search.view.set_query("missing-text");
    app.command(FIND_ALL_CURRENT).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 0);
    app.command(FIND_ALL_OPEN).unwrap();
    app.command(RESULTS_CANCEL).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.note, "Search cancelled.");
    app.search.view.set_query("^");
    app.search.view.set_mode(2);
    app.new_document().unwrap();
    pump(app);
    let empty = app.index();
    app.command(FIND_ALL_CURRENT).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 1);
    app.command(RESULTS_NEXT).unwrap();
    pump(app);
    assert_eq!(app.editor().selection(), 0..0);
    app.remove_document(empty).unwrap();
    pump(app);
    app.command(RESULTS_NEXT).unwrap();
    assert!(app.note.contains("document was closed"));
    app.command(RESULTS_CLEAR).unwrap();
    assert!(app.results.links.is_empty());
    app.command(RESULTS_CLOSE).unwrap();
    app.command(SEARCH_CLOSE).unwrap();
    app.remove_document(second).unwrap();
    pump(app);
    assert_eq!(app.index(), first);
    text(app, "");
    app.search.view.set_query("");
    app.search.view.set_mode(0);
    assert!(app.snapshot().unwrap().show_symbols.all_characters());
}

fn with_message_response(app: &mut App, response: i32, action: impl FnOnce(&mut App)) {
    struct Restore(usize);
    impl Drop for Restore {
        fn drop(&mut self) {
            EXPECTED_MESSAGES.with(|count| count.set(self.0));
        }
    }
    let _restore = Restore(EXPECTED_MESSAGES.with(|count| count.replace(1)));
    crate::cocoa::test_push_alert_response(response);
    action(app);
    assert_eq!(
        EXPECTED_MESSAGES.with(Cell::get),
        0,
        "Expected a native confirmation dialog"
    );
    crate::cocoa::test_clear_alert_responses();
}

fn document_index(app: &App, id: u64) -> usize {
    app.documents
        .iter()
        .position(|doc| doc.snapshot.id == id)
        .unwrap()
}

fn current_position(app: &App, pane: usize) -> Option<usize> {
    let selected = if pane == 0 {
        Some(app.primary)
    } else {
        app.secondary
    }?;
    let id = app.documents.get(selected)?.snapshot.id;
    app.groups[pane].iter().position(|entry| *entry == id)
}

fn tab_action(label: &str) -> u32 {
    match label {
        "Pin tab" | "Unpin tab" => crate::cocoa::TAB_PIN,
        "Move tab left" => crate::cocoa::TAB_MOVE_LEFT,
        "Move tab right" => crate::cocoa::TAB_MOVE_RIGHT,
        "Open in split view" => crate::cocoa::TAB_SPLIT,
        "Compare with current view" => crate::cocoa::TAB_COMPARE,
        "Clone to other pane" => crate::cocoa::TAB_CLONE,
        other => panic!("unknown tab action: {other}"),
    }
}

fn tab_context_menu(app: &App, id: u64) -> Vec<(u32, bool)> {
    let pane = if app.groups[app.focused].contains(&id) {
        app.focused
    } else {
        1 - app.focused
    };
    app.tabs[pane].context_menu_items(id)
}

fn tab_context_item(items: &[(u32, bool)], label: &str) -> (u32, bool) {
    let action = tab_action(label);
    *items
        .iter()
        .find(|(candidate, _)| *candidate == action)
        .expect("tab action label")
}

fn activate_tab_context(app: &mut App, id: u64, label: &str) {
    let pane = if app.groups[app.focused].contains(&id) {
        app.focused
    } else {
        1 - app.focused
    };
    app.tabs[pane].invoke_context_action(id, tab_action(label));
    pump(app);
}

fn exercise_tab_order(app: &mut App) {
    let original = app.documents[app.index()].snapshot.id;
    app.new_document().unwrap();
    let edited = app.documents[app.index()].snapshot.id;
    app.editor().replace(0..0, "retained undo").unwrap();
    app.new_document().unwrap();
    let right = app.documents[app.index()].snapshot.id;
    pump(app);
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    app.switch(document_index(app, original)).unwrap();
    pump(app);
    let panes = app.pane_documents();
    app.event(Event::PinTab(edited)).unwrap();
    app.event(Event::PinTab(original)).unwrap();
    assert_eq!(app.groups[0][0], edited);
    assert_eq!(app.pane_documents(), panes);
    assert_eq!(app.documents[app.index()].snapshot.id, original);
    app.event(Event::MoveTab(
        0,
        right,
        app.groups[0].iter().position(|id| *id == right).unwrap(),
    ))
    .unwrap();
    app.event(Event::MoveTab(0, right, 0)).unwrap();
    pump(app);
    assert_eq!(
        *app.groups[0].last().unwrap(),
        right,
        "Unpinned tabs cannot cross the pinned partition"
    );
    assert_eq!(app.pane_documents(), panes);
    app.event(Event::MoveTab(0, original, 0)).unwrap();
    app.event(Event::PinTab(edited)).unwrap();
    app.event(Event::StepTab(0, original, false)).unwrap();
    assert_eq!(app.groups[0][0], original);
    let edited_index = document_index(app, edited);
    app.scratch.attach(&app.documents[edited_index].handle);
    assert_eq!(app.scratch.text().unwrap(), "retained undo");
    assert_ne!(app.scratch.send(SCI_CANUNDO, 0, 0), 0);
    assert!(app.documents[edited_index].snapshot.dirty);
    assert!(app.snapshot().unwrap().documents[document_index(app, original)].pinned);
    app.command(SPLIT).unwrap();

    app.window.resize(1280, 840);
    pump(app);
    assert!(
        app.tabs[0].visible_bounds().len() >= 2,
        "Full native tab headers must stay visible"
    );
    let count = app.documents.len();
    app.tabs[0].simulate_double_click_empty();
    pump(app);
    assert_eq!(app.documents.len(), count + 1);
    assert!(!app.documents.last().unwrap().snapshot.pinned);
    while let Some(index) = app
        .documents
        .iter()
        .position(|doc| doc.snapshot.id != original)
    {
        app.remove_document(index).unwrap();
    }
    app.switch(document_index(app, original)).unwrap();
    pump(app);
}

fn exercise_tab_context_actions(app: &mut App) {
    let original = app.documents[app.index()].snapshot.id;
    text(app, "current document\n");
    app.new_document().unwrap();
    let target = app.documents[app.index()].snapshot.id;
    text(app, "target document\n");
    app.editor().replace(0..0, "edited ").unwrap();
    app.new_document().unwrap();
    let unrelated = app.documents[app.index()].snapshot.id;
    text(app, "unrelated document\n");
    app.switch(document_index(app, original)).unwrap();
    pump(app);
    app.editor().select(1..4);
    pump(app);
    let selection = app.editor().selection();
    let count = app.documents.len();
    activate_tab_context(app, target, "Open in split view");
    assert_eq!(app.pane_documents(), (original, Some(target)));
    assert_eq!(app.focused, 1);
    assert_eq!(app.editors[0].selection(), selection);
    assert_eq!(app.editors[1].text().unwrap(), "edited target document\n");
    assert_ne!(app.editors[1].send(SCI_CANUNDO, 0, 0), 0);
    assert!(app.documents[document_index(app, target)].snapshot.dirty);
    assert!(!app.comparing);

    activate_tab_context(app, unrelated, "Open in split view");
    assert_eq!(app.pane_documents(), (original, Some(unrelated)));
    assert_eq!(
        app.focused, 1,
        "Moving a tab activates its destination pane"
    );
    app.event(Event::Tab(1, target)).unwrap();
    pump(app);
    activate_tab_context(app, original, "Compare with current view");
    wait_for(app, |app| {
        app.compare_rx.is_none() && app.compare_due.is_none()
    });
    assert_eq!(app.compare_pair, Some([target, original]));
    assert_eq!(app.pane_documents(), (target, Some(original)));
    assert!(
        app.editors[0].has_focus(),
        "Comparison must keep input focus on the current document"
    );
    assert!(!app.differences.is_empty());
    assert_eq!(
        app.documents.len(),
        count,
        "Context actions must reuse existing documents"
    );
    assert_eq!(app.editors[0].text().unwrap(), "edited target document\n");
    assert_ne!(app.editors[0].send(SCI_CANUNDO, 0, 0), 0);

    let menu = tab_context_menu(app, target);
    assert!(!tab_context_item(&menu, "Compare with current view").1);
    assert!(app.event(Event::CompareTabs(target, target)).is_err());
    assert_eq!(
        app.compare_pair,
        Some([target, original]),
        "A rejected self-comparison must preserve the current pair"
    );
    assert!(app.event(Event::CompareTabs(target, u64::MAX)).is_err());
    assert!(app.event(Event::SplitTab(0, u64::MAX)).is_err());
    activate_tab_context(app, unrelated, "Open in split view");
    assert!(!app.comparing);
    assert_eq!(app.pane_documents(), (unrelated, Some(original)));
    assert!(app.compare_pair.is_none());
    for editor in &app.editors {
        assert_eq!(
            editor.send(SCI_MARKERGET, 0, 0) & ((1 << 20) | (1 << 21) | (1 << 22)),
            0
        );
    }
    app.command(SPLIT).unwrap();
    while let Some(index) = app
        .documents
        .iter()
        .position(|doc| doc.snapshot.id != original)
    {
        app.remove_document(index).unwrap();
    }
    app.switch(document_index(app, original)).unwrap();
    text(app, "");
}

fn exercise_large_search(app: &mut App) {
    let original = app.documents[app.index()].snapshot.id;
    app.new_document().unwrap();
    let large = app.documents[app.index()].snapshot.id;
    let size = 50 * 1024 * 1024;
    let needle = "SEARCH-98765";
    let line = "ordinary log entry\n";
    let mut value = line.repeat(size / line.len() + 1);
    value.truncate(size);
    let last = size - needle.len();
    value.replace_range(0..needle.len(), needle);
    value.replace_range(last..size, needle);
    text(app, &value);
    drop(value);
    app.search.view.set_query(needle);
    app.search.view.set_mode(0);
    app.search.view.set_case(true);
    app.search.view.set_word(false);
    app.editor().select(0..0);
    app.command(FIND_NEXT).unwrap();
    assert_eq!(app.editor().selection(), 0..needle.len());
    app.command(FIND_NEXT).unwrap();
    assert_eq!(app.editor().selection(), last..size);
    app.command(FIND_PREVIOUS).unwrap();
    assert_eq!(app.editor().selection(), 0..needle.len());
    app.command(FIND_ALL_CURRENT).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 2);
    app.command(RESULTS_NEXT).unwrap();
    app.command(RESULTS_NEXT).unwrap();
    assert_eq!(app.editor().selection(), last..size);
    app.search.view.set_replace("FOUND!-98765");
    app.command(REPLACE_ALL).unwrap();
    assert_eq!(app.editor().range(0..needle.len()).unwrap(), "FOUND!-98765");
    app.command(UNDO).unwrap();
    assert_eq!(app.editor().range(0..needle.len()).unwrap(), needle);
    app.command(RESULTS_CLEAR).unwrap();
    app.command(RESULTS_CLOSE).unwrap();
    app.remove_document(document_index(app, large)).unwrap();
    app.switch(document_index(app, original)).unwrap();
    pump(app);
}

fn exercise_external_reload(app: &mut App, directory: &Path) {
    let original = app.documents[app.index()].snapshot.id;
    let path = directory.join("monitor.txt");
    let initial: String = (0..160).map(|line| format!("line {line:03}\n")).collect();
    fs::write(&path, &initial).unwrap();
    app.open_path(&path, None).unwrap();
    let id = app.documents[app.index()].snapshot.id;
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    app.editors[0].select(90..99);
    app.editors[0].send(SCI_ADDSELECTION, 117, 108);
    app.editors[1].select(180..189);
    app.editors[0].send(SCI_SETFIRSTVISIBLELINE, 8, 0);
    app.editors[1].send(SCI_SETFIRSTVISIBLELINE, 16, 0);
    pump(app);
    let views: Vec<_> = app
        .editors
        .iter()
        .map(|editor| {
            (
                editor.selection(),
                editor.position(),
                editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0),
            )
        })
        .collect();
    let updated = initial.replace("line", "text");
    fs::write(&path, &updated).unwrap();
    app.last_monitor = Instant::now() - Duration::from_secs(2);
    wait_for(app, |app| {
        app.documents[document_index(app, id)].snapshot.disk_hash
            == Some(session::fingerprint(updated.as_bytes()))
    });
    pump(app);
    assert_eq!(app.editors[0].text().unwrap(), updated);
    assert!(!app.document_dirty(document_index(app, id)));
    assert_eq!(app.editors[0].send(SCI_GETSELECTIONS, 0, 0), 2);
    assert_eq!(app.editors[0].send(SCI_GETSELECTIONNANCHOR, 0, 0), 90);
    assert_eq!(app.editors[0].send(SCI_GETSELECTIONNCARET, 0, 0), 99);
    for (editor, (selection, caret, scroll)) in app.editors.iter().zip(views) {
        assert_eq!(editor.selection(), selection);
        assert_eq!(editor.position(), caret);
        assert_eq!(editor.send(SCI_GETFIRSTVISIBLELINE, 0, 0), scroll);
    }
    wait_for(app, |app| !app.monitor_busy);
    let paused = format!("{updated}changed while monitoring was paused\n");
    fs::write(&path, &paused).unwrap();
    app.last_monitor = Instant::now() - Duration::from_secs(2);
    app.poll_monitor();
    assert!(app.monitor_busy);
    app.command(MONITOR_FILES).unwrap();
    assert!(!app.monitor_files && app.monitor_busy);
    wait_for(app, |app| !app.monitor_busy);
    assert_eq!(
        app.editor().text().unwrap(),
        updated,
        "Disabled monitoring must discard the outstanding result"
    );
    assert_eq!(
        app.documents[document_index(app, id)].snapshot.disk_hash,
        Some(session::fingerprint(updated.as_bytes()))
    );
    app.command(MONITOR_FILES).unwrap();
    wait_for(app, |app| {
        app.documents[document_index(app, id)].snapshot.disk_hash
            == Some(session::fingerprint(paused.as_bytes()))
    });
    assert_eq!(
        app.editor().text().unwrap(),
        paused,
        "Re-enabling must rescan an unchanged external version whose earlier result was discarded"
    );
    let baseline = app.documents[document_index(app, id)].snapshot.disk_hash;
    let revision = app.documents[document_index(app, id)].revision;
    app.editor().replace(0..0, "unsaved ").unwrap();
    assert_eq!(
        app.documents[document_index(app, id)].revision,
        revision,
        "Dirty notification is deliberately still queued"
    );
    let external = format!("external\n{updated}");
    fs::write(&path, &external).unwrap();
    with_message_response(app, 0, |app| {
        app.apply_external_change(monitor::Change {
            id,
            path: fs::canonicalize(&path).unwrap(),
            baseline_hash: baseline,
            result: Ok(monitor::Snapshot {
                hash: session::fingerprint(external.as_bytes()),
                text: external.clone(),
                encoding: Encoding::Utf8,
                eol: Eol::Lf,
            }),
        })
        .unwrap();
    });
    assert!(app.editor().text().unwrap().starts_with("unsaved "));
    assert_eq!(
        app.documents[document_index(app, id)].snapshot.disk_hash,
        baseline
    );
    with_message_response(app, 0, |app| {
        assert!(
            !app.save_document(false).unwrap(),
            "Save must still warn after declining reload"
        );
    });
    // Disable the asynchronous scan while checking a manually delivered worker reply.
    app.command(MONITOR_FILES).unwrap();
    pump(app);
    app.last_autosave = Instant::now() - Duration::from_secs(4);
    app.touch();
    wait_for(app, |app| {
        !app.recovery_busy && app.recovered_revision == app.revision
    });
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        external,
        "Recovery must not overwrite the original file"
    );
    with_message_response(app, 1, |app| {
        app.command(MONITOR_FILES).unwrap();
        wait_for(app, |app| {
            app.documents[document_index(app, id)].snapshot.disk_hash
                == Some(session::fingerprint(external.as_bytes()))
        });
    });
    pump(app);
    assert_eq!(app.editor().text().unwrap(), external);
    assert!(!app.document_dirty(document_index(app, id)));
    app.apply_external_change(monitor::Change {
        id,
        path: fs::canonicalize(&path).unwrap(),
        baseline_hash: baseline,
        result: Ok(monitor::Snapshot {
            hash: 0,
            text: "stale worker reply".into(),
            encoding: Encoding::Utf8,
            eol: Eol::Lf,
        }),
    })
    .unwrap();
    assert_eq!(app.editor().text().unwrap(), external);
    app.command(SPLIT).unwrap();
    app.remove_document(document_index(app, id)).unwrap();
    app.switch(document_index(app, original)).unwrap();
    assert!(app.monitor_files);
    pump(app);
}

fn exercise_folder_search(app: &mut App, directory: &Path) {
    let original = app.documents[app.index()].snapshot.id;
    let folder = directory.join("folder-search");
    fs::create_dir(&folder).unwrap();
    fs::create_dir(folder.join("nested")).unwrap();
    for (path, contents) in [
        (folder.join("a.txt"), "needle current"),
        (folder.join("skip.txt"), "needle excluded"),
        (folder.join("other.rs"), "needle source"),
        (folder.join(".hidden.txt"), "needle hidden"),
        (folder.join("nested").join("deep.txt"), "needle deep"),
    ] {
        fs::write(path, contents).unwrap();
    }
    app.command(MONITOR_FILES).unwrap();
    app.command(FIND_FILES).unwrap();
    app.search.view.set_query("needle");
    app.search.view.set_mode(0);
    app.search.view.set_directory(&folder.to_string_lossy());
    app.search.view.set_filters("*.txt;!skip*");
    app.search.view.set_recursive(false);
    app.search.view.set_hidden(false);
    app.command(FIND_FILES_RUN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 1);
    assert!(
        !app.note.contains("some documents changed"),
        "Disk result IDs are not open-tab IDs"
    );
    app.command(RESULTS_NEXT).unwrap();
    pump(app);
    assert_eq!(
        app.editor().range(app.editor().selection()).unwrap(),
        "needle"
    );
    let opened = app.documents[app.index()].snapshot.id;
    app.remove_document(document_index(app, opened)).unwrap();
    app.command(RESULTS_NEXT).unwrap();
    pump(app);
    let reopened = app.documents[app.index()].snapshot.id;
    assert_ne!(opened, reopened, "Disk results may reopen a closed file");
    app.editor().replace(0..0, "unsaved ").unwrap();
    let caret = app.editor().position();
    app.command(RESULTS_NEXT).unwrap();
    assert!(app.note.contains("changed since the search"));
    assert_eq!(app.editor().position(), caret);
    app.command(UNDO).unwrap();
    pump(app);
    fs::write(folder.join("a.txt"), "different disk data").unwrap();
    app.command(RESULTS_NEXT).unwrap();
    assert!(app.note.contains("changed or is unavailable"));
    assert_eq!(app.editor().text().unwrap(), "needle current");
    app.remove_document(document_index(app, reopened)).unwrap();
    fs::write(folder.join("a.txt"), "needle current").unwrap();
    app.search.view.set_recursive(true);
    app.command(FIND_FILES_RUN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 2);
    app.search.view.set_hidden(true);
    app.command(FIND_FILES_RUN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert_eq!(app.results.data.as_ref().unwrap().count(), 3);
    fs::write(folder.join("binary.txt"), b"needle\0binary").unwrap();
    app.command(FIND_FILES_RUN).unwrap();
    wait_for(app, |app| app.results.job.is_none());
    assert!(app.results.data.as_ref().unwrap().skipped > 0);
    assert!(!app.results.data.as_ref().unwrap().warnings.is_empty());
    app.command(RESULTS_CLEAR).unwrap();
    app.command(RESULTS_CLOSE).unwrap();
    app.command(SEARCH_CLOSE).unwrap();
    app.search.folder_visible = false;
    app.search.view.set_query("");
    app.switch(document_index(app, original)).unwrap();
    app.command(MONITOR_FILES).unwrap();
    pump(app);
}

fn wait_for_comparison(app: &mut App) {
    wait_for(app, |app| {
        app.compare_rx.is_none() && app.compare_due.is_none()
    });
    assert!(!app.note.starts_with("Compare paused:"), "{}", app.note);
}

fn respond_to_compare_options(app: &mut App, options: CompareOptions, accept: bool) {
    let initial = app.compare_options.clone();
    crate::cocoa::test_take_compare_dialog_opened();
    crate::cocoa::test_set_compare_dialog_response(accept.then_some(&options));
    app.command(COMPARE_SETTINGS).unwrap();
    assert!(crate::cocoa::test_take_compare_dialog_opened());
    assert_eq!(
        format!("{:?}", crate::cocoa::test_compare_dialog_initial().unwrap()),
        format!("{:?}", initial),
        "The native compare dialog must see the current options"
    );
}

fn exercise_compare_modes(app: &mut App, directory: &Path) {
    let original = app.documents[app.index()].snapshot.id;
    app.new_document().unwrap();
    let left = app.documents[app.index()].snapshot.id;
    text(app, "prefix left\nsame\nold value\nend\n");
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    app.editors[0].select(13..17);
    app.editors[1].select(13..17);
    assert!(
        app.command(COMPARE_SELECTION)
            .unwrap_err()
            .contains("two different documents")
    );
    assert!(!app.comparing && app.compare_pair.is_none());
    app.command(SPLIT).unwrap();
    app.new_document().unwrap();
    let right = app.documents[app.index()].snapshot.id;
    text(app, "prefix right\nextra\nsame\nnew value\nend\n");
    app.begin_compare(document_index(app, left), document_index(app, right), None)
        .unwrap();
    wait_for_comparison(app);
    let texts = [
        app.editors[0].text().unwrap(),
        app.editors[1].text().unwrap(),
    ];
    let undo = [
        app.editors[0].send(SCI_CANUNDO, 0, 0),
        app.editors[1].send(SCI_CANUNDO, 0, 0),
    ];
    assert_ne!(app.editors[0].send(SCI_ANNOTATIONGETLINES, 0, 0), 0);
    app.command(WRAP).unwrap();
    assert_eq!(
        app.editors[0].send(SCI_GETWRAPMODE, 0, 0),
        0,
        "Alignment temporarily disables wrap"
    );
    app.editors[0].select(13..17);
    app.editors[1].select(21..23);
    app.command(COMPARE_SELECTION).unwrap();
    wait_for_comparison(app);
    assert!(
        app.differences.is_empty(),
        "Only the selected complete 'same' lines are compared"
    );
    assert_eq!(app.compare_selection, Some([1..2, 2..3]));
    assert_eq!(app.editors[0].text().unwrap(), texts[0]);
    assert_eq!(app.editors[1].text().unwrap(), texts[1]);
    for (pane, editor) in app.editors.iter().enumerate() {
        assert_eq!(editor.send(SCI_CANUNDO, 0, 0), undo[pane]);
    }
    let old_generation = app.compare_generation;
    let options = CompareOptions {
        ignore_whitespace: true,
        ignore_case: true,
        ignore_empty_lines: true,
        ignore_regex: "[0-9]+".into(),
        ..CompareOptions::default()
    };
    respond_to_compare_options(app, options.clone(), false);
    assert!(!app.compare_options.ignore_case);
    assert_eq!(app.compare_generation, old_generation);
    respond_to_compare_options(app, options, true);
    wait_for_comparison(app);
    app.apply_compare(CompareResult {
        left,
        right,
        left_rev: app.documents[document_index(app, left)].revision,
        right_rev: app.documents[document_index(app, right)].revision,
        generation: old_generation,
        options: format!("{:?}", app.compare_options),
        result: Err("obsolete options reply".into()),
    })
    .unwrap();
    assert!(app.comparing && app.differences.is_empty());
    let valid_options = format!("{:?}", app.compare_options);
    assert!(
        app.set_compare_options(CompareOptions {
            ignore_regex: "(".into(),
            ..CompareOptions::default()
        })
        .is_err()
    );
    assert_eq!(format!("{:?}", app.compare_options), valid_options);
    app.editors[0].replace(12..12, "edited ").unwrap();
    pump(app);
    assert!(
        !app.comparing,
        "Selected-line comparisons require reselection after edits"
    );
    assert!(app.compare_selection.is_none());
    assert!(app.compare_pair.is_none());
    assert!(app.compare_rx.is_none() && app.compare_due.is_none());
    assert_eq!(app.compare_leading, [0, 0]);
    assert!(
        app.editors
            .iter()
            .all(|_| app.pane_frames.iter().all(|pane| pane.top_inset() == 0))
    );
    assert!(app.note.contains("reselect lines"));
    app.command(COMPARE_CLEAR).unwrap();
    app.editors[0].set_text("A 1\n\nsame\n").unwrap();
    app.editors[1].set_text("a2\nsame\n").unwrap();
    pump(app);
    app.begin_compare(document_index(app, left), document_index(app, right), None)
        .unwrap();
    wait_for_comparison(app);
    assert!(
        app.differences.is_empty(),
        "Whitespace/case/empty-line/regex options affect comparison"
    );
    app.command(COMPARE_CLEAR).unwrap();
    app.editors[0]
        .set_text("start\nmoved\nkeep\nend\n")
        .unwrap();
    app.editors[1]
        .set_text("start\nkeep\nmoved\nend\n")
        .unwrap();
    pump(app);
    app.set_compare_options(CompareOptions::default()).unwrap();
    app.begin_compare(document_index(app, left), document_index(app, right), None)
        .unwrap();
    wait_for_comparison(app);
    assert!((0..4).any(|line| app.editors[0].send(SCI_MARKERGET, line, 0) & (1 << 22) != 0));
    app.set_compare_options(CompareOptions {
        detect_moves: false,
        ..CompareOptions::default()
    })
    .unwrap();
    wait_for_comparison(app);
    assert!((0..4).all(|line| app.editors[0].send(SCI_MARKERGET, line, 0) & (1 << 22) == 0));
    app.command(COMPARE_CLEAR).unwrap();
    let common: String = (0..120)
        .map(|line| format!("common line {line}\n"))
        .collect();
    app.editors[0].set_text(&common).unwrap();
    app.editors[1]
        .set_text(&format!("inserted header\n{common}"))
        .unwrap();
    pump(app);
    app.begin_compare(document_index(app, left), document_index(app, right), None)
        .unwrap();
    wait_for_comparison(app);
    pump(app);
    assert_eq!(
        app.compare_row, 0,
        "The initial viewport starts before leading spacer rows"
    );
    assert_eq!(app.compare_leading, [1, 0]);
    assert_eq!(
        app.pane_frames[0].top_inset(),
        app.editors[0].send(SCI_TEXTHEIGHT, 0, 0) as i32
    );
    wait_for(app, |app| {
        app.pane_frames[0].top_inset() == app.editors[0].send(SCI_TEXTHEIGHT, 0, 0) as i32
    });
    app.align_compare_row(5);
    pump(app);
    assert_eq!(app.pane_frames[0].top_inset(), 0);
    assert_eq!(app.editors[0].send(SCI_GETFIRSTVISIBLELINE, 0, 0), 4);
    assert_eq!(app.editors[1].send(SCI_GETFIRSTVISIBLELINE, 0, 0), 5);
    assert_eq!(app.editors[0].text().unwrap(), common);
    app.launch_compare().unwrap();
    wait_for_comparison(app);
    pump(app);
    assert_eq!(
        app.compare_row, 5,
        "Applying a refreshed comparison preserves its virtual top row"
    );
    assert_eq!(app.editors[0].send(SCI_GETFIRSTVISIBLELINE, 0, 0), 4);
    let end = app.editors[1].length();
    app.editors[1]
        .replace(end..end, "added at the end\n")
        .unwrap();
    wait_for_comparison(app);
    pump(app);
    assert_eq!(
        app.compare_row, 5,
        "Live edits must not reset comparison scrolling"
    );
    assert_eq!(app.editors[0].send(SCI_GETFIRSTVISIBLELINE, 0, 0), 4);
    app.editors[0].send(SCI_SETFIRSTVISIBLELINE, 0, 0);
    app.event(Event::Updated(0, left)).unwrap();
    pump(app);
    assert_eq!(
        app.compare_row, 0,
        "Returning to the top restores leading spacer rows"
    );
    assert_eq!(app.editors[1].send(SCI_GETFIRSTVISIBLELINE, 0, 0), 0);
    assert_eq!(
        app.pane_frames[0].top_inset(),
        app.editors[0].send(SCI_TEXTHEIGHT, 0, 0) as i32
    );
    let minimum_height = app.window.preferred_height();
    app.command(COMPARE_CLEAR).unwrap();
    app.editors[1]
        .set_text(&format!("{}{}", "inserted header\n".repeat(512), common))
        .unwrap();
    pump(app);
    app.begin_compare(document_index(app, left), document_index(app, right), None)
        .unwrap();
    wait_for_comparison(app);
    pump(app);
    assert_eq!(app.compare_leading, [512, 0]);
    assert_eq!(
        app.compare_top,
        [512, 0],
        "Logical spacers must not be truncated with rendered pixels"
    );
    assert_eq!(app.current_compare_row(), 0);
    assert!(app.pane_frames[0].top_inset() < app.pane_frames[0].height());
    assert!(app.pane_frames[0].height() > 0);
    assert_eq!(
        app.window.preferred_height(),
        minimum_height,
        "Large leading gaps must not enlarge the window's minimum height"
    );
    app.launch_compare().unwrap();
    wait_for_comparison(app);
    pump(app);
    assert_eq!(
        app.current_compare_row(),
        0,
        "Clamped pixel margins must not advance the logical viewport on refresh"
    );
    app.command(COMPARE_CLEAR).unwrap();
    assert_eq!(app.pane_frames[0].top_inset(), 0);
    assert_eq!(app.editors[0].send(SCI_GETWRAPMODE, 0, 0), 1);
    assert_eq!(app.editors[0].send(SCI_ANNOTATIONGETLINES, 0, 0), 0);
    app.command(WRAP).unwrap();
    app.command(SPLIT).unwrap();
    app.switch(document_index(app, left)).unwrap();
    text(app, &texts[0]);
    app.set_compare_options(CompareOptions::default()).unwrap();
    crate::cocoa::set_clipboard_text("clipboard comparison\n");
    app.command(COMPARE_CLIPBOARD).unwrap();
    wait_for_comparison(app);
    assert_eq!(app.editors[1].text().unwrap(), "clipboard comparison\n");
    assert!(
        app.documents[app.secondary.unwrap()]
            .snapshot
            .path
            .is_none()
    );
    assert!(app.documents[app.secondary.unwrap()].snapshot.dirty);
    assert_eq!(app.editors[0].text().unwrap(), texts[0]);
    app.command(COMPARE_CLEAR).unwrap();
    app.command(SPLIT).unwrap();
    app.switch(document_index(app, left)).unwrap();
    let path = directory.join("compare-saved.txt");
    app.save_to(&path, true).unwrap();
    app.editor().replace(0..0, "local changes\n").unwrap();
    pump(app);
    let local = app.editor().text().unwrap();
    app.command(COMPARE_SAVED).unwrap();
    wait_for_comparison(app);
    assert_eq!(app.editors[0].text().unwrap(), local);
    assert_eq!(app.editors[1].text().unwrap(), texts[0]);
    assert_eq!(fs::read_to_string(&path).unwrap(), texts[0]);
    let pair = app.compare_pair;
    app.event(Event::PinTab(left)).unwrap();
    app.event(Event::MoveTab(0, left, 0)).unwrap();
    assert_eq!(app.compare_pair, pair);
    assert_eq!(app.documents[app.primary].snapshot.id, left);
    app.editors[0].replace(0..0, "more ").unwrap();
    wait_for_comparison(app);
    assert_eq!(
        app.compare_pair, pair,
        "Live refresh keeps the original comparison pair"
    );
    app.command(COMPARE_CLEAR).unwrap();
    app.command(SPLIT).unwrap();
    while let Some(index) = app
        .documents
        .iter()
        .position(|doc| doc.snapshot.id != original)
    {
        app.remove_document(index).unwrap();
    }
    app.switch(document_index(app, original)).unwrap();
    pump(app);
}

fn exercise_pane_group_parity_and_recovery(directory: &Path) {
    let state = directory.join("pane-parity-state");
    let mut app = App::new(&state).unwrap();
    app.new_document().unwrap();
    app.window.show();
    app.layout();
    pump(&mut app);
    let original = app.documents[app.index()].snapshot.id;
    text(&mut app, "left shared\n");
    app.new_document().unwrap();
    let right = app.documents[app.index()].snapshot.id;
    text(&mut app, "right independent\n");
    app.new_document().unwrap();
    let unrelated = app.documents[app.index()].snapshot.id;
    text(&mut app, "not the comparison target\n");
    app.switch(document_index(&app, original)).unwrap();
    app.event(Event::SplitTab(0, right)).unwrap();
    pump(&mut app);
    assert_eq!(app.groups, [vec![original, unrelated], vec![right]]);
    assert_eq!(app.focused, 1);
    assert_eq!(app.groups[0].len(), 2);
    assert_eq!(app.groups[1].len(), 1);
    assert!(app.pane_frames[1].is_visible());
    app.editor().replace(0..0, "edited ").unwrap();
    pump(&mut app);
    assert_eq!(app.editors[0].text().unwrap(), "left shared\n");

    let count = app.documents.len();
    app.event(Event::NewInPane(1)).unwrap();
    assert_eq!(app.groups[0], vec![original, unrelated]);
    assert_eq!(app.groups[1].len(), 2);
    app.close_document().unwrap();
    pump(&mut app);
    assert_eq!(app.documents.len(), count);
    assert_eq!(app.groups[1], vec![right]);
    app.event(Event::NextTab(false)).unwrap();
    assert_eq!(app.documents[app.index()].snapshot.id, right);
    app.event(Event::OtherPane).unwrap();
    app.event(Event::NextTab(false)).unwrap();
    assert_eq!(app.documents[app.index()].snapshot.id, unrelated);
    assert_eq!(app.documents[app.secondary.unwrap()].snapshot.id, right);
    app.event(Event::NextTab(true)).unwrap();
    app.command(COMPARE).unwrap();
    wait_for_comparison(&mut app);
    assert_eq!(
        app.compare_pair,
        Some([original, right]),
        "Compare uses the selected split pair, not the next left tab"
    );
    app.command(COMPARE_CLEAR).unwrap();

    app.focus_pane(0);
    app.command(TAB_CLONE).unwrap();
    pump(&mut app);
    assert_eq!(app.documents.len(), count);
    assert!(app.groups[0].contains(&original) && app.groups[1].contains(&original));
    assert_eq!(app.focused, 1);
    app.editors[0].select(1..3);
    app.editors[1].select(0..2);
    assert_eq!(app.editors[0].selection(), 1..3);
    assert_eq!(app.editors[1].selection(), 0..2);
    app.editor().replace(0..0, "shared ").unwrap();
    assert_eq!(
        app.editors[0].text().unwrap(),
        app.editors[1].text().unwrap()
    );
    app.editor().send(SCI_UNDO, 0, 0);
    assert_eq!(app.editors[0].text().unwrap(), "left shared\n");
    assert_eq!(app.editors[1].text().unwrap(), "left shared\n");
    app.editor().replace(0..0, "unsaved ").unwrap();
    pump(&mut app);
    assert!(app.document_dirty(document_index(&app, original)));
    app.close_document().unwrap();
    pump(&mut app);
    assert_eq!(
        app.documents.len(),
        count,
        "Closing a dirty clone removes only that view, without a save dialog"
    );
    assert!(!app.groups[1].contains(&original));
    assert_eq!(app.editors[0].text().unwrap(), "unsaved left shared\n");
    app.event(Event::SplitTab(1, right)).unwrap();
    pump(&mut app);
    assert!(app.groups[0].contains(&right));
    assert_eq!(
        app.groups[1].len(),
        1,
        "Moving the source group's last tab leaves a blank tab"
    );
    let blank = app.groups[1][0];
    app.scratch
        .attach(&app.documents[document_index(&app, blank)].handle);
    assert_eq!(app.scratch.text().unwrap(), "");
    app.pin_tab(unrelated);
    app.event(Event::MoveTab(0, right, 0)).unwrap();
    assert_eq!(
        app.groups[0][0], unrelated,
        "Dragging cannot cross the pinned boundary"
    );

    app.switch(document_index(&app, original)).unwrap();
    app.command(TAB_CLONE).unwrap();
    app.focus_pane(0);
    app.switch(document_index(&app, unrelated)).unwrap();
    app.focus_pane(1);
    app.editor().focus();
    pump(&mut app);
    let saved = app.snapshot().unwrap();
    assert_eq!(saved.focused_pane, 1);
    assert_ne!(saved.pane_selected[0], saved.pane_selected[1]);
    assert_eq!(saved.documents.len(), count + 1);
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());

    let mut app = App::new(&state).unwrap();
    app.window.show();
    app.layout();
    app.editor().focus();
    pump(&mut app);
    let restored = app.snapshot().unwrap();
    assert_eq!(restored.pane_documents, saved.pane_documents);
    assert_eq!(restored.pane_selected, saved.pane_selected);
    assert_eq!(restored.focused_pane, saved.focused_pane);
    assert_eq!(app.editor().text().unwrap(), "unsaved left shared\n");
    assert_eq!(app.groups[0].len(), saved.pane_documents[0].len());
    assert_eq!(app.groups[1].len(), saved.pane_documents[1].len());
    app.close_document().unwrap();
    assert_eq!(app.documents.len(), saved.documents.len());
    app.close_document().unwrap();
    pump(&mut app);
    assert!(app.secondary.is_none());
    assert!(!app.pane_frames[1].is_visible());
    assert_eq!(app.focused, 0);

    let bomless = directory.join("bomless-utf16.txt");
    fs::write(&bomless, b"a\0b\0c\0").unwrap();
    app.open_path(&bomless, None).unwrap();
    pump(&mut app);
    assert_eq!(app.documents[app.index()].snapshot.encoding, Encoding::Utf8);
    assert_eq!(app.editor().text().unwrap(), "a\0b\0c\0");
    assert!(
        app.status
            .text()
            .contains(&format!("bytes look like {}", Encoding::Utf16Le.label()))
    );
    let encoding = core::encoding_options()
        .iter()
        .position(|encoding| *encoding == Encoding::Utf16Le)
        .unwrap();
    with_message_response(&mut app, 0, |app| {
        app.command(REOPEN_BASE + encoding).unwrap();
    });
    assert_eq!(app.documents[app.index()].snapshot.encoding, Encoding::Utf8);
    assert_eq!(app.editor().text().unwrap(), "a\0b\0c\0");
    with_message_response(&mut app, 1, |app| {
        app.command(REOPEN_BASE + encoding).unwrap();
    });
    assert_eq!(app.editor().text().unwrap(), "abc");
    assert_eq!(fs::read(&bomless).unwrap(), b"a\0b\0c\0");
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());

    let legacy_state = directory.join("pane-legacy-state");
    fs::create_dir(&legacy_state).unwrap();
    let mut legacy = serde_json::to_value(&saved).unwrap();
    for field in ["pane_documents", "pane_selected", "focused_pane"] {
        legacy.as_object_mut().unwrap().remove(field);
    }
    legacy["version"] = 1.into();
    fs::write(
        legacy_state.join("session.json"),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();
    let mut app = App::new(&legacy_state).unwrap();
    app.window.show();
    app.layout();
    pump(&mut app);
    assert_eq!(app.documents.len(), saved.documents.len());
    assert_eq!(app.groups[0].len(), saved.documents.len());
    assert!(app.groups[1].is_empty());
    assert!(app.secondary.is_none());
    assert_eq!(app.focused, 0);
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());

    let damaged_state = directory.join("pane-damaged-state");
    fs::create_dir(&damaged_state).unwrap();
    let mut damaged = serde_json::to_value(&saved).unwrap();
    damaged["pane_documents"] = serde_json::json!([[999, 0, 0], [1, 1, 999]]);
    damaged["pane_selected"] = serde_json::json!([2, 999]);
    damaged["focused_pane"] = 9000.into();
    fs::write(
        damaged_state.join("session.json"),
        serde_json::to_vec(&damaged).unwrap(),
    )
    .unwrap();
    let mut app = App::new(&damaged_state).unwrap();
    app.window.show();
    app.layout();
    app.editor().focus();
    pump(&mut app);
    assert!(
        app.startup_warning.is_none(),
        "Repairable layout metadata must not quarantine valid documents"
    );
    assert_eq!(app.documents.len(), saved.documents.len());
    let represented: HashSet<_> = app.groups.iter().flatten().copied().collect();
    assert_eq!(represented.len(), saved.documents.len());
    for group in &app.groups {
        assert_eq!(
            group.len(),
            group.iter().copied().collect::<HashSet<_>>().len()
        );
    }
    assert_eq!(
        app.snapshot()
            .unwrap()
            .documents
            .iter()
            .map(|doc| &doc.text)
            .collect::<Vec<_>>(),
        saved
            .documents
            .iter()
            .map(|doc| &doc.text)
            .collect::<Vec<_>>()
    );
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());

    let invalid_state = directory.join("quarantine-startup-state");
    fs::create_dir(&invalid_state).unwrap();
    let invalid_bytes = b"invalid recovery \xff that must be preserved unchanged";
    fs::write(invalid_state.join("session.json"), invalid_bytes).unwrap();
    let mut app = App::new(&invalid_state).unwrap();
    assert!(app.documents.is_empty());
    assert!(
        app.startup_warning
            .as_ref()
            .unwrap()
            .contains("moved, unchanged")
    );
    assert!(fs::read_dir(&invalid_state).unwrap().any(|entry| {
        let entry = entry.unwrap();
        entry
            .file_name()
            .to_string_lossy()
            .starts_with("session.invalid-")
            && fs::read(entry.path()).unwrap() == invalid_bytes
    }));
    app.new_document().unwrap();
    app.window.show();
    app.layout();
    pump(&mut app);
    assert_eq!(app.editor().text().unwrap(), "");
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());
}

fn visible_tab_bounds(app: &App, pane: usize) -> Vec<(usize, i32, i32)> {
    let bounds = app.tabs[pane].visible_bounds();
    app.groups[pane]
        .iter()
        .enumerate()
        .filter_map(|(position, id)| {
            bounds
                .iter()
                .find(|bounds| bounds.id == *id)
                .map(|bounds| (position, bounds.left, bounds.right))
        })
        .collect()
}

fn assert_tab_overflow(app: &mut App, pane: usize, selected: usize) -> Vec<(usize, i32, i32)> {
    wait_for(app, |app| {
        let visible = visible_tab_bounds(app, pane);
        visible.len() >= 2 && visible.last().is_some_and(|tab| tab.0 == selected)
    });
    let visible = visible_tab_bounds(app, pane);
    assert_eq!(current_position(app, pane), Some(selected));
    for adjacent in visible.windows(2) {
        assert_eq!(
            adjacent[0].0 + 1,
            adjacent[1].0,
            "Overflow tabs must remain consecutive"
        );
        assert!(
            adjacent[0].2 <= adjacent[1].1,
            "Tab headers must not overlap"
        );
    }
    visible
}

fn exercise_dynamic_tab_overflow(directory: &Path) {
    let state = directory.join("tab-overflow-state");
    let mut app = App::new(&state).unwrap();
    app.new_document().unwrap();
    app.window.show();
    app.window.resize(1100, 700);
    app.layout();
    app.editor().focus();
    pump(&mut app);
    let original_header = app.groups[0][0];
    for _ in 0..18 {
        app.new_document().unwrap();
        pump(&mut app);
    }
    assert_eq!(
        app.groups[0][0], original_header,
        "Adding/selecting tabs must preserve native page widgets and their viewport"
    );
    let order = app.groups.clone();
    let initial = assert_tab_overflow(&mut app, 0, 18);
    app.editor().replace(0..0, "edited newest").unwrap();
    pump(&mut app);
    assert_eq!(
        visible_tab_bounds(&app, 0),
        initial,
        "Dirty labels must not reset tab scrolling"
    );
    for theme in [THEME_DARK, THEME_LIGHT] {
        app.command(theme).unwrap();
        pump(&mut app);
        assert_tab_overflow(&mut app, 0, 18);
    }
    app.window.resize(800, 600);
    pump(&mut app);
    let narrow = assert_tab_overflow(&mut app, 0, 18);
    app.window.resize(1500, 800);
    wait_for(&mut app, |app| app.window.width() >= 1400);
    let wide = assert_tab_overflow(&mut app, 0, 18);
    assert!(
        wide.len() > narrow.len(),
        "Widening must reveal more preceding tabs"
    );
    assert_eq!(app.groups, order, "Viewport changes must not reorder tabs");
    app.event(Event::NextTab(true)).unwrap();
    pump(&mut app);
    assert_eq!(current_position(&app, 0), Some(17));
    assert!(visible_tab_bounds(&app, 0).iter().any(|tab| tab.0 == 17));
    app.event(Event::NextTab(false)).unwrap();
    assert_tab_overflow(&mut app, 0, 18);
    app.command(TAB_PIN).unwrap();
    pump(&mut app);
    assert_eq!(app.groups[0][0], order[0][18]);
    app.command(TAB_PIN).unwrap();
    app.event(Event::MoveTab(0, order[0][18], 18)).unwrap();
    pump(&mut app);
    assert_tab_overflow(&mut app, 0, 18);

    app.command(SPLIT).unwrap();
    for _ in 0..8 {
        app.new_document().unwrap();
        pump(&mut app);
    }
    assert_tab_overflow(&mut app, 1, 8);
    let right_view = visible_tab_bounds(&app, 1);
    app.focus_pane(0);
    app.event(Event::NextTab(true)).unwrap();
    assert_tab_overflow(&mut app, 0, 17);
    assert_eq!(
        visible_tab_bounds(&app, 1),
        right_view,
        "Each pane keeps its own viewport"
    );
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());
}

/// Needs the process main thread (AppKit), so it is not a libtest `#[test]`:
/// `tests/ui_workflows.rs` runs it.
pub fn macos_workflows_preserve_editing_features_and_recovery() {
    crate::cocoa::init(true).expect("AppKit must initialize for GUI tests");
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "rstpd-macos-workflows-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&directory).unwrap();
    let _cleanup = DirectoryCleanup(directory.clone());
    let state = directory.join("state");
    let mut app = App::new(&state).unwrap();
    assert!(
        App::new(&state).is_err(),
        "A second instance must not share recovery"
    );
    app.new_document().unwrap();
    app.window.show();
    app.layout();
    pump(&mut app);
    assert_eq!(app.documents.len(), 1);
    assert_eq!(app.documents[0].snapshot.eol, Eol::Lf);
    assert!(!app.search.view.is_visible());
    assert!(!app.tree.is_visible());
    assert!(!app.map_box.is_visible());
    assert!(!app.pane_frames[1].is_visible());
    assert!(app.palette.background != app.palette.text);
    assert!(!app.tabs[0].visible_bounds().is_empty());
    crate::cocoa::menu_activate_command(NEW as u32);
    pump(&mut app);
    assert_eq!(
        app.documents.len(),
        2,
        "Menu activation must reach the command queue"
    );
    app.tabs[0].select_index(0);
    pump(&mut app);
    assert_eq!(
        app.index(),
        0,
        "Native tab changes must select the corresponding document"
    );
    app.remove_document(1).unwrap();
    pump(&mut app);
    app.editor()
        .replace(0..0, "changed before switching")
        .unwrap();
    app.new_document().unwrap();
    pump(&mut app);
    assert!(
        app.documents[0].snapshot.dirty,
        "Deferred notifications must refer to the original document"
    );
    assert!(
        !app.documents[1].snapshot.dirty,
        "Switching panes must not dirty another document"
    );
    app.remove_document(0).unwrap();
    pump(&mut app);
    exercise_editor_font_selection(&mut app);
    exercise_symbols_results_and_counts(&mut app);
    exercise_tab_order(&mut app);
    exercise_tab_context_actions(&mut app);
    exercise_external_reload(&mut app, &directory);
    exercise_folder_search(&mut app, &directory);
    exercise_compare_modes(&mut app, &directory);
    exercise_large_search(&mut app);

    text(&mut app, "one\ntwo\n");
    app.command(SPLIT).unwrap();
    app.focus_pane(0);
    pump(&mut app);
    assert!(app.pane_frames[1].is_visible());
    app.editors[0].send(SCI_SETSELECTION, 3, 0);
    app.editors[0].send(SCI_ADDSELECTION, 7, 4);
    app.command(UPPER).unwrap();
    pump(&mut app);
    assert_eq!(app.editors[1].text().unwrap(), "ONE\nTWO\n");
    app.command(UNDO).unwrap();
    pump(&mut app);
    assert_eq!(app.editor().text().unwrap(), "one\ntwo\n");
    app.event(Event::OtherPane).unwrap();
    assert_eq!(app.focused, 1);
    app.command(SPLIT).unwrap();
    pump(&mut app);
    assert_eq!(app.focused, 0);

    for (command, operation) in [
        (LOWER, CaseOp::Lower),
        (UPPER, CaseOp::Upper),
        (TITLE_CASE, CaseOp::Title),
        (SENTENCE_CASE, CaseOp::Sentence),
        (INVERT_CASE, CaseOp::Invert),
    ] {
        text(&mut app, "aBc DeF. next WORD");
        app.editor().select(0..app.editor().length());
        app.command(command).unwrap();
        pump(&mut app);
        assert_eq!(
            app.editor().text().unwrap(),
            core::change_case("aBc DeF. next WORD", operation)
        );
        app.command(UNDO).unwrap();
        pump(&mut app);
        assert_eq!(app.editor().text().unwrap(), "aBc DeF. next WORD");
    }
    for (command, operation, input) in [
        (SORT, LineOp::Sort, "b\nA\na\n"),
        (SORT_DESC, LineOp::SortDescending, "b\nA\na\n"),
        (SORT_IGNORE_CASE, LineOp::SortIgnoreCase, "b\nA\na\n"),
        (
            SORT_DESC_IGNORE_CASE,
            LineOp::SortDescendingIgnoreCase,
            "b\nA\na\n",
        ),
        (SORT_NATURAL, LineOp::SortNatural, "file10\nfile2\nfile1\n"),
        (
            SORT_NUMERIC,
            LineOp::SortNumeric,
            "100000000000000000000\n3\n21\n",
        ),
        (
            SORT_NUMERIC_DESC,
            LineOp::SortNumericDescending,
            "2.1\n2.01\n-1\n",
        ),
        (
            SORT_NUMERIC_COMMA,
            LineOp::SortNumericComma,
            "2,1\n2,01\n-1\n",
        ),
        (REVERSE_LINES, LineOp::Reverse, "a\nb\nc\n"),
        (UNIQUE, LineOp::Unique, "a\nb\na\n"),
        (UNIQUE_ADJACENT, LineOp::UniqueAdjacent, "a\na\nb\na\n"),
        (TRIM, LineOp::Trim, " a  \nb \n"),
        (TRIM_START, LineOp::TrimStart, " a  \n b\n"),
        (TRIM_BOTH, LineOp::TrimBoth, " a  \n b \n"),
        (REMOVE_EMPTY, LineOp::RemoveEmpty, "a\n \n\nb\n"),
        (REMOVE_EMPTY_ONLY, LineOp::RemoveEmptyOnly, "a\n \n\nb\n"),
        (JOIN_LINES, LineOp::Join, "a\nb\nc\n"),
    ] {
        text(&mut app, input);
        app.command(command).unwrap();
        pump(&mut app);
        assert_eq!(
            app.editor().text().unwrap(),
            core::lines(input, operation, Eol::Lf).unwrap(),
            "command {command}"
        );
    }
    text(&mut app, "3\ninvalid\n1\n");
    assert!(app.command(SORT_NUMERIC).is_err());
    assert_eq!(app.editor().text().unwrap(), "3\ninvalid\n1\n");

    text(&mut app, "prefix:echo echo end\nprefix:stay stay!");
    app.command(FIND).unwrap();
    assert!(app.search.view.is_visible());
    app.search.view.set_mode(2);
    app.search.view.set_query(r"(?<=prefix:)(\w+)\s+\1(?!x)");
    app.search.view.set_replace("<$1>");
    app.command(FIND_NEXT).unwrap();
    assert_eq!(
        app.editor().range(app.editor().selection()).unwrap(),
        "echo echo"
    );
    app.command(REPLACE_ALL).unwrap();
    pump(&mut app);
    assert_eq!(
        app.editor().text().unwrap(),
        "prefix:<echo> end\nprefix:<stay>!"
    );
    app.command(UNDO).unwrap();
    pump(&mut app);
    app.search.view.set_mode(1);
    app.search.view.set_query(r"\n");
    app.command(FIND_NEXT).unwrap();
    assert_eq!(app.editor().range(app.editor().selection()).unwrap(), "\n");
    app.command(SEARCH_CLOSE).unwrap();
    assert!(!app.search.view.is_visible());
    text(&mut app, "ab");
    app.search.view.set_mode(2);
    app.search.view.set_query("(?=.)");
    app.command(FIND_NEXT).unwrap();
    let first = app.editor().position();
    app.command(FIND_NEXT).unwrap();
    assert!(
        app.editor().position() > first,
        "Zero-width searches must advance"
    );

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    app.import_language(&fixtures.join("custom-language.xml"))
        .unwrap();
    let custom = app
        .languages
        .iter()
        .position(|language| language.name == "Example data language")
        .unwrap();
    app.command(LANGUAGE_BASE + custom).unwrap();
    text(
        &mut app,
        include_str!("../../tests/fixtures/sample.rstlang"),
    );
    wait_for(&mut app, |app| {
        app.documents[app.index()].styled_revision == Some(app.documents[app.index()].revision)
    });
    assert_eq!(
        app.editor().send(
            SCI_GETSTYLEAT,
            app.editor().text().unwrap().find("say").unwrap(),
            0
        ),
        4
    );
    app.import_api(&fixtures.join("completion-api.xml"))
        .unwrap();
    assert!(
        app.completion_api
            .iter()
            .any(|api| api.name == "lookup_record")
    );
    app.command(REMOVE_LANGUAGE).unwrap();
    assert_eq!(
        app.languages[app.documents[app.index()].language].name,
        "Plain text"
    );
    app.import_language(&fixtures.join("custom-language.xml"))
        .unwrap();
    let rust = languages::detect(Path::new("test.rs"), &app.languages);
    app.command(LANGUAGE_BASE + rust).unwrap();
    app.import_api(&fixtures.join("completion-api.xml"))
        .unwrap();
    text(&mut app, "let text = String::from(\"hello\");\ntext.tr");
    app.editor().send(SCI_GOTOPOS, app.editor().length(), 0);
    app.command(COMPLETE).unwrap();
    assert_ne!(app.editor().send(SCI_AUTOCACTIVE, 0, 0), 0);
    app.editor().send(SCI_AUTOCCANCEL, 0, 0);
    text(&mut app, include_str!("../../tests/fixtures/functions.rs"));
    app.editor().send(SCI_GOTOPOS, app.editor().length(), 0);
    app.command(PARAMETER_HINT).unwrap();
    assert_ne!(app.editor().send(SCI_CALLTIPACTIVE, 0, 0), 0);
    app.editor().send(SCI_CALLTIPCANCEL, 0, 0);

    exercise_markdown_viewer(&mut app, &directory);
    let markdown = languages::detect(Path::new("test.md"), &app.languages);
    app.command(LANGUAGE_BASE + markdown).unwrap();
    text(
        &mut app,
        include_str!("../../tests/fixtures/highlighting.md"),
    );
    wait_for(&mut app, |app| {
        app.documents[app.index()].styled_revision == Some(app.documents[app.index()].revision)
    });
    for command in [THEME_LIGHT, THEME_DARK, THEME_SYSTEM] {
        app.command(command).unwrap();
        pump(&mut app);
        let editor = app.editor();
        let background = app.palette.background;
        let brightness =
            (background & 255) + ((background >> 8) & 255) + ((background >> 16) & 255);
        if command == THEME_LIGHT {
            assert!(
                brightness > 3 * 128,
                "The Adwaita light editor must have a light background"
            );
        } else if command == THEME_DARK {
            assert!(
                brightness < 3 * 128,
                "The Adwaita dark editor must have a dark background"
            );
        }
        assert_eq!(editor.send(SCI_STYLEGETBACK, 32, 0), background as isize);
        let text = editor.text().unwrap();
        assert!(
            contrast(app.palette.text, background) >= 4.5,
            "Body text must remain readable"
        );
        let link_style =
            editor.send(SCI_GETSTYLEAT, text.find("the documentation").unwrap(), 0) as usize;
        assert!(
            contrast(
                editor.send(SCI_STYLEGETFORE, link_style, 0) as u32,
                background
            ) >= 3.0,
            "Use the theme's link foreground, not a selection-background color, for link text"
        );
        let style = editor.send(SCI_GETSTYLEAT, text.find("bold words").unwrap(), 0) as usize;
        assert_ne!(editor.send(SCI_STYLEGETBOLD, style, 0), 0);
        assert_ne!(
            editor.send(
                SCI_INDICATORVALUEAT,
                crate::markdown::STRIKE_INDICATOR,
                text.find("removed words").unwrap() as isize
            ),
            0
        );
    }
    text(
        &mut app,
        &(0..1000).map(|i| format!("Line {i}\n")).collect::<String>(),
    );
    app.command(MAP).unwrap();
    pump(&mut app);
    assert!(app.map_box.is_visible());
    assert_eq!(app.map.send(SCI_STYLEGETSIZEFRACTIONAL, 32, 0), 200);
    assert_eq!(app.editor().send(SCI_GETREADONLY, 0, 0), 0);
    app.event(Event::MapScroll(20)).unwrap();
    assert!(app.map.send(SCI_GETFIRSTVISIBLELINE, 0, 0) > 0);
    app.event(Event::Map(20)).unwrap();
    assert!(app.editor().position() > 0);
    app.editor().replace(0..0, "Editable\n").unwrap();
    app.command(MAP).unwrap();
    app.command(WRAP).unwrap();
    assert_eq!(app.editor().send(SCI_GETWRAPMODE, 0, 0), 1);
    app.command(WRAP).unwrap();

    text(&mut app, "{one:0xFF, list:[1,2,], /* comment */ label:'a'}");
    app.command(JSON_FORMAT).unwrap();
    pump(&mut app);
    assert!(app.editor().text().unwrap().contains("0xFF"));
    assert!(app.editor().text().unwrap().contains("/* comment */"));
    app.command(JSON_COMPACT).unwrap();
    pump(&mut app);
    assert!(app.editor().text().unwrap().contains("0xFF"));
    text(&mut app, "{\"a\":[1,2]}");
    app.command(JSON_TREE).unwrap();
    wait_for(&mut app, |app| {
        app.json_document == Some(app.documents[app.index()].snapshot.id)
    });
    let index = app
        .json_nodes
        .iter()
        .position(|node| node.pointer == "/a/1")
        .unwrap();
    app.event(Event::Tree(index)).unwrap();
    assert_eq!(app.editor().range(app.editor().selection()).unwrap(), "2");
    let branch = app
        .json_nodes
        .iter()
        .position(|node| node.pointer == "/a")
        .unwrap();
    app.tree.expand_index(branch);
    app.editor().replace(0..1, "").unwrap();
    pump(&mut app);
    assert!(
        !app.tree.is_sensitive(),
        "Stale JSON spans must never remain navigable"
    );
    wait_for(&mut app, |app| app.note.starts_with("JSON paused:"));
    app.editor().replace(0..0, "{").unwrap();
    wait_for(&mut app, |app| {
        app.json_document == Some(app.documents[app.index()].snapshot.id)
    });
    let branch = app
        .json_nodes
        .iter()
        .position(|node| node.pointer == "/a")
        .unwrap();
    assert!(app.tree.expanded().contains(&branch));
    app.command(JSON_TREE).unwrap();

    app.new_document().unwrap();
    let left = app.index();
    text(&mut app, "one\nold\nthree\n");
    app.new_document().unwrap();
    text(&mut app, "one\nchanged\nthree\n");
    app.switch(left).unwrap();
    app.command(COMPARE).unwrap();
    wait_for(&mut app, |app| {
        app.compare_rx.is_none() && app.compare_due.is_none() && !app.differences.is_empty()
    });
    assert_ne!(app.editors[0].send(SCI_MARKERGET, 1, 0), 0);
    app.command(DIFF_NEXT).unwrap();
    app.command(DIFF_PREVIOUS).unwrap();
    app.editors[0].replace(4..7, "changed").unwrap();
    app.editors[0].send(SCI_GOTOPOS, 1, 0);
    wait_for(&mut app, |app| {
        app.compare_rx.is_none() && app.compare_due.is_none() && app.differences.is_empty()
    });
    assert_eq!(
        app.editors[0].position(),
        1,
        "Background compare must not move the caret"
    );
    app.command(COMPARE_CLEAR).unwrap();
    app.command(SPLIT).unwrap();
    pump(&mut app);

    let encoded = directory.join("encoded.txt");
    text(&mut app, "caf\u{e9}\ntext\n");
    app.command(EOL_CRLF).unwrap();
    let encoding = core::encoding_options()
        .iter()
        .position(|e| *e == Encoding::Utf16Be)
        .unwrap();
    app.command(ENCODING_BASE + encoding).unwrap();
    pump(&mut app);
    app.save_to(&encoded, true).unwrap();
    pump(&mut app);
    let bytes = fs::read(&encoded).unwrap();
    assert!(bytes.starts_with(b"\xfe\xff"));
    assert_eq!(
        core::decode(&bytes, None).unwrap().0,
        "caf\u{e9}\r\ntext\r\n"
    );
    assert!(!app.documents[app.index()].snapshot.dirty);
    app.new_document().unwrap();
    assert!(
        app.save_to(&encoded, true).is_err(),
        "Two tabs cannot overwrite the same file"
    );
    let dropped = directory.join("name with spaces.rs");
    fs::write(&dropped, "fn main() {}\n").unwrap();
    app.event(Event::Uris(format!("file://{}", dropped.display())))
        .unwrap();
    pump(&mut app);
    assert_eq!(
        app.documents[app.index()].snapshot.path.as_ref(),
        Some(&dropped)
    );
    assert!(
        app.event(Event::Uris("https://example.invalid/remote.txt".into()))
            .is_err()
    );

    app.new_document().unwrap();
    app.editor().replace(0..0, "recover me \u{1f680}").unwrap();
    app.editor().send(SCI_GOTOPOS, 3, 0);
    pump(&mut app);
    app.command(TAB_PIN).unwrap();
    app.command(MONITOR_FILES).unwrap();
    app.set_compare_options(CompareOptions {
        ignore_case: true,
        ..CompareOptions::default()
    })
    .unwrap();
    let tab_order: Vec<_> = app
        .documents
        .iter()
        .map(|doc| (doc.snapshot.title.clone(), doc.snapshot.pinned))
        .collect();
    let recovered_count = app.documents.len();
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());
    let mut app = App::new(&state).unwrap();
    app.window.show();
    app.layout();
    pump(&mut app);
    assert_eq!(app.documents.len(), recovered_count);
    assert_eq!(
        app.documents
            .iter()
            .map(|doc| (doc.snapshot.title.clone(), doc.snapshot.pinned))
            .collect::<Vec<_>>(),
        tab_order
    );
    assert!(app.documents[app.index()].snapshot.pinned);
    assert!(!app.monitor_files);
    assert!(app.compare_options.ignore_case);
    assert_eq!(app.editor().text().unwrap(), "recover me \u{1f680}");
    assert_eq!(app.editor().position(), 3);
    assert!(app.show_symbols.all_characters());
    assert_eq!(app.editor().send(SCI_GETVIEWWS, 0, 0), 1);
    assert_eq!(app.editor().send(SCI_GETVIEWEOL, 0, 0), 1);
    assert!(
        !app.results.view.is_visible(),
        "Search results are transient"
    );
    assert!(app.status.text().contains("12 characters"));
    assert!(app.documents[app.index()].snapshot.dirty);
    assert_eq!(app.editor_font, EditorFont::new("Helvetica", 1250).unwrap());
    assert_eq!(style_font(&app.editor(), 32), "Helvetica");
    assert_eq!(app.editor().send(SCI_STYLEGETSIZEFRACTIONAL, 32, 0), 1250);
    assert!(
        app.languages
            .iter()
            .any(|language| language.name == "Example data language")
    );
    assert!(
        app.completion_api
            .iter()
            .any(|api| api.name == "lookup_record")
    );
    let clean = app
        .documents
        .iter()
        .position(|doc| doc.snapshot.path.as_ref() == Some(&encoded))
        .unwrap();
    app.switch(clean).unwrap();
    app.close_document().unwrap();
    assert_eq!(app.documents.len(), recovered_count - 1);
    app.close().unwrap();
    drop(app);
    EVENTS.with(|events| events.borrow_mut().clear());
    exercise_pane_group_parity_and_recovery(&directory);
    exercise_dynamic_tab_overflow(&directory);
}

#[test]
fn dropped_paths_accept_local_uris_and_raw_scintilla_paths() {
    let paths = parse_dropped_paths(
        "# Finder list\nfile:///tmp/caf%C3%A9.txt\nfile://localhost/tmp/with%20space.txt\n/tmp/raw%20path.txt\nhttps://example.invalid/remote.txt\n",
    );
    assert_eq!(paths.len(), 4);
    assert_eq!(paths[0].as_ref().unwrap(), Path::new("/tmp/café.txt"));
    assert_eq!(paths[1].as_ref().unwrap(), Path::new("/tmp/with space.txt"));
    assert_eq!(paths[2].as_ref().unwrap(), Path::new("/tmp/raw%20path.txt"));
    assert!(
        paths[3]
            .as_ref()
            .unwrap_err()
            .contains("Only local file drops")
    );
}
