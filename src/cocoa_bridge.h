#ifndef RSTPD_COCOA_BRIDGE_H
#define RSTPD_COCOA_BRIDGE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* NSEventModifierFlags, reduced to the bits rstpd needs. */
enum {
    RSTPD_MOD_SHIFT = 1u << 0,
    RSTPD_MOD_CONTROL = 1u << 1,
    RSTPD_MOD_OPTION = 1u << 2,
    RSTPD_MOD_COMMAND = 1u << 3,
    RSTPD_MOD_FUNCTION = 1u << 4,
};

/* Context-menu actions issued by the native tab strip. */
enum {
    RSTPD_TAB_PIN = 0,
    RSTPD_TAB_MOVE_LEFT = 1,
    RSTPD_TAB_MOVE_RIGHT = 2,
    RSTPD_TAB_SPLIT = 3,
    RSTPD_TAB_COMPARE = 4,
    RSTPD_TAB_CLONE = 5,
};

typedef struct RstpdPaletteC {
    uint32_t background;
    uint32_t panel;
    uint32_t text;
    uint32_t muted;
    uint32_t border;
    uint32_t accent;
    uint32_t selection;
} RstpdPaletteC;

typedef struct RstpdFontC {
    char family[256];
    int32_t size_hundredths;
} RstpdFontC;

typedef struct RstpdCompareOptionsC {
    bool ignore_whitespace;
    bool ignore_case;
    bool ignore_empty_lines;
    bool detect_moves;
    bool align;
    char ignore_regex[32769];
} RstpdCompareOptionsC;

typedef struct RstpdTabSpec {
    uint64_t id;
    const char *title;
    bool pinned;
    bool selected;
} RstpdTabSpec;

typedef struct RstpdTabBounds {
    uint64_t id;
    int32_t left;
    int32_t right;
} RstpdTabBounds;

typedef struct RstpdToolbarButtonC {
    uint32_t command;
    const char *name;
    const char *tooltip;
    const char *sf_symbol;
    uint32_t group;
} RstpdToolbarButtonC;

typedef struct RstpdJsonRow {
    int64_t parent;
    const char *label;
} RstpdJsonRow;

typedef void (*RstpdVoidFn)(void *user_data);
typedef void (*RstpdCmdFn)(void *user_data, uint32_t command);
typedef bool (*RstpdKeyFn)(void *user_data, uint32_t key_code, uint32_t modifiers,
                           const char *characters, bool text_input);
typedef void (*RstpdStrFn)(void *user_data, const char *utf8_path);
typedef void (*RstpdOpenFilesFn)(void *user_data, const char *const *paths, size_t count);
typedef void (*RstpdMapFn)(void *user_data, int32_t value);
typedef void (*RstpdCompareScrollFn)(void *user_data, int32_t delta);
typedef void (*RstpdTabSelectFn)(void *user_data, uint32_t pane, uint64_t id);
typedef void (*RstpdTabCloseFn)(void *user_data, uint32_t pane, uint64_t id);
typedef void (*RstpdTabMoveFn)(void *user_data, uint32_t pane, uint64_t id, uint32_t target);
typedef void (*RstpdTabNewFn)(void *user_data, uint32_t pane);
typedef void (*RstpdTabActionFn)(void *user_data, uint32_t pane, uint64_t id, uint32_t action);
typedef void (*RstpdTreeFn)(void *user_data, uint64_t index);

/* Application lifecycle. */
bool rstpd_app_init(bool headless_test_mode);
bool rstpd_app_is_test_mode(void);
bool rstpd_app_is_initialized(void);
void rstpd_app_run(uint32_t interval_ms, RstpdVoidFn tick, void *user_data);
void rstpd_app_stop(void);
void rstpd_app_pump_events(uint32_t max_iterations);
bool rstpd_app_is_dark_system_appearance(void);
void rstpd_app_set_main_menu(void *menu_bar);
void rstpd_app_set_open_files_cb(RstpdOpenFilesFn callback, void *user_data);
void rstpd_app_set_theme_cb(RstpdVoidFn callback, void *user_data);
void rstpd_app_hide(void);
void rstpd_app_hide_others(void);
void rstpd_app_show_all(void);

/* Windows. */
void *rstpd_window_new(const char *title, int32_t width, int32_t height, int32_t min_width,
                       int32_t min_height, RstpdVoidFn on_close, RstpdKeyFn on_key,
                       void *user_data);
void rstpd_window_set_title(void *window, const char *title);
void rstpd_window_show(void *window);
void rstpd_window_present(void *window);
void rstpd_window_hide(void *window);
void rstpd_window_destroy(void *window);
void rstpd_window_set_appearance(void *window, int32_t mode);
RstpdPaletteC rstpd_window_resolve_palette(void *window, bool dark);
void rstpd_window_register_file_drop(void *window, RstpdStrFn callback, void *user_data);
void rstpd_window_resize(void *window, int32_t width, int32_t height);
int32_t rstpd_window_width(void *window);
int32_t rstpd_window_height(void *window);
int32_t rstpd_window_preferred_height(void *window);
bool rstpd_window_is_visible(void *window);
void rstpd_window_set_host_views(void *window, void *const *views, size_t count);
bool rstpd_view_is_first_responder(void *view);

/* Menus. */
void *rstpd_menubar_new(void);
void *rstpd_menu_add_submenu(void *parent_menu, const char *title);
void *rstpd_menu_add_item(void *menu, const char *title, uint32_t command,
                          const char *key_equivalent, uint32_t modifiers, bool checkable,
                          RstpdCmdFn callback, void *user_data);
void rstpd_menu_add_separator(void *menu);
void rstpd_menu_item_set_checked(void *item, bool checked);
bool rstpd_menu_item_is_checked(void *item);
void rstpd_menu_item_activate(void *item);
void rstpd_menu_item_release(void *item);
void rstpd_menu_release(void *menu);
void rstpd_menubar_release(void *menu_bar);
bool rstpd_menu_activate_command(uint32_t command);

/* Toolbar. */
void *rstpd_toolbar_attach(void *window, const RstpdToolbarButtonC *buttons, size_t count,
                           RstpdCmdFn callback, void *user_data);
size_t rstpd_toolbar_item_count(void *toolbar);
bool rstpd_toolbar_item_info(void *toolbar, size_t index, const char **name,
                             const char **tooltip, const char **sf_symbol, uint32_t *command);
void rstpd_toolbar_trigger_item(void *toolbar, size_t index);
bool rstpd_toolbar_item_has_image(void *toolbar, size_t index);
void rstpd_toolbar_destroy(void *toolbar);

/* Tab strip. */
void *rstpd_tab_bar_new(uint32_t pane, RstpdTabSelectFn on_select, RstpdTabCloseFn on_close,
                        RstpdTabMoveFn on_move, RstpdTabNewFn on_new,
                        RstpdTabActionFn on_action, void *user_data);
void rstpd_tab_bar_set_tabs(void *bar, const RstpdTabSpec *tabs, size_t count);
void rstpd_tab_bar_set_current(void *bar, uint64_t current);
void rstpd_tab_bar_set_visible(void *bar, bool visible);
bool rstpd_tab_bar_is_visible(void *bar);
int32_t rstpd_tab_bar_height(void *bar);
size_t rstpd_tab_bar_visible_bounds(void *bar, RstpdTabBounds *out, size_t max);
void rstpd_tab_bar_simulate_double_click_empty(void *bar);
void rstpd_tab_bar_select_index(void *bar, size_t index);
size_t rstpd_tab_bar_context_menu_items(void *bar, uint64_t id, uint32_t *actions,
                                        bool *enabled, size_t max);
void rstpd_tab_bar_invoke_context_action(void *bar, uint64_t id, uint32_t action);
void rstpd_tab_bar_destroy(void *bar);

/* Search bar. */
void *rstpd_search_bar_new(RstpdCmdFn callback, void *user_data, uint32_t enter_find,
                           uint32_t enter_replace);
void rstpd_search_bar_set_visible(void *bar, bool visible);
bool rstpd_search_bar_is_visible(void *bar);
void rstpd_search_bar_set_folder_visible(void *bar, bool visible);
bool rstpd_search_bar_folder_visible(void *bar);
int32_t rstpd_search_bar_height(void *bar);
const char *rstpd_search_bar_query(void *bar);
void rstpd_search_bar_set_query(void *bar, const char *text);
const char *rstpd_search_bar_replace(void *bar);
void rstpd_search_bar_set_replace(void *bar, const char *text);
uint32_t rstpd_search_bar_mode(void *bar);
void rstpd_search_bar_set_mode(void *bar, uint32_t mode);
bool rstpd_search_bar_case(void *bar);
void rstpd_search_bar_set_case(void *bar, bool active);
bool rstpd_search_bar_word(void *bar);
void rstpd_search_bar_set_word(void *bar, bool active);
const char *rstpd_search_bar_directory(void *bar);
void rstpd_search_bar_set_directory(void *bar, const char *text);
const char *rstpd_search_bar_filters(void *bar);
void rstpd_search_bar_set_filters(void *bar, const char *text);
bool rstpd_search_bar_recursive(void *bar);
void rstpd_search_bar_set_recursive(void *bar, bool active);
bool rstpd_search_bar_hidden(void *bar);
void rstpd_search_bar_set_hidden(void *bar, bool active);
void rstpd_search_bar_set_button_enabled(void *bar, uint32_t command, bool enabled);
void rstpd_search_bar_focus_query(void *bar);
void rstpd_search_bar_select_all_query(void *bar);
void rstpd_search_bar_trigger_button(void *bar, uint32_t command);
int32_t rstpd_search_bar_query_width(void *bar);
bool rstpd_search_bar_controls_do_not_overlap(void *bar);
void rstpd_search_bar_destroy(void *bar);

/* Workspace: search bar, JSON tree, sibling panes, map, results, status. */
void *rstpd_compare_pane_new(void *tab_bar, void *scintilla_view, RstpdCompareScrollFn on_scroll,
                             void *user_data);
void rstpd_compare_pane_set_top_inset(void *pane, int32_t inset);
int32_t rstpd_compare_pane_top_inset(void *pane);
int32_t rstpd_compare_pane_height(void *pane);
void rstpd_compare_pane_set_visible(void *pane, bool visible);
bool rstpd_compare_pane_is_visible(void *pane);
void rstpd_compare_pane_destroy(void *pane);

void *rstpd_map_overlay_new(void *scintilla_view, RstpdMapFn on_click, RstpdMapFn on_scroll,
                            void *user_data);
void rstpd_map_overlay_set_visible(void *map, bool visible);
bool rstpd_map_overlay_is_visible(void *map);
int32_t rstpd_map_overlay_height(void *map);
void rstpd_map_overlay_destroy(void *map);

void *rstpd_result_panel_new(void *scintilla_view, RstpdCmdFn callback, void *user_data);
void rstpd_result_panel_set_visible(void *panel, bool visible);
bool rstpd_result_panel_is_visible(void *panel);
void rstpd_result_panel_set_title(void *panel, const char *title);
void rstpd_result_panel_set_button_enabled(void *panel, uint32_t command, bool enabled);
bool rstpd_result_panel_has_focus(void *panel);
int32_t rstpd_result_panel_height(void *panel);
void rstpd_result_panel_destroy(void *panel);

void *rstpd_json_tree_new(RstpdTreeFn on_select, void *user_data);
void rstpd_json_tree_set_rows(void *tree, const RstpdJsonRow *rows, size_t count,
                              const uint32_t *expanded, size_t expanded_count,
                              int64_t selected);
void rstpd_json_tree_set_visible(void *tree, bool visible);
bool rstpd_json_tree_is_visible(void *tree);
void rstpd_json_tree_set_sensitive(void *tree, bool sensitive);
bool rstpd_json_tree_is_sensitive(void *tree);
int64_t rstpd_json_tree_selected(void *tree);
size_t rstpd_json_tree_expanded(void *tree, uint32_t *out, size_t max);
void rstpd_json_tree_expand_index(void *tree, uint64_t index);
void rstpd_json_tree_destroy(void *tree);

void *rstpd_status_bar_new(void);
void rstpd_status_bar_set_text(void *status, const char *text);
const char *rstpd_status_bar_text(void *status);
void rstpd_status_bar_set_tooltip(void *status, const char *text);
void rstpd_status_bar_destroy(void *status);

void *rstpd_workspace_new(void *window, void *search_bar, void *json_tree, void *pane0,
                          void *pane1, void *map_overlay, void *result_panel,
                          void *status_bar);
void rstpd_workspace_set_search_visible(void *workspace, bool visible);
void rstpd_workspace_set_tree_visible(void *workspace, bool visible);
void rstpd_workspace_set_map_visible(void *workspace, bool visible);
void rstpd_workspace_set_pane_visible(void *workspace, uint32_t pane, bool visible);
void rstpd_workspace_set_results_visible(void *workspace, bool visible);
int32_t rstpd_workspace_results_position(void *workspace);
void rstpd_workspace_set_results_position(void *workspace, int32_t position);
int32_t rstpd_workspace_height(void *workspace);
void rstpd_workspace_destroy(void *workspace);

/* Markdown viewer window. `path` is the document's absolute path, or NULL if unsaved. */
enum {
    RSTPD_VIEWER_COPY = 0,
    RSTPD_VIEWER_SELECT_ALL = 1,
    RSTPD_VIEWER_ZOOM_RESET = 2,
    RSTPD_VIEWER_CLOSE = 3,
};
void *rstpd_markdown_viewer_new(const char *shell, RstpdStrFn on_open, void *user_data);
void rstpd_markdown_viewer_load(void *viewer, const char *path);
void rstpd_markdown_viewer_set_body(void *viewer, const char *html, size_t length);
void rstpd_markdown_viewer_set_title(void *viewer, const char *title);
/* Borrowed: valid until the viewer is destroyed. */
void *rstpd_markdown_viewer_window(void *viewer);
bool rstpd_markdown_viewer_is_closed(void *viewer);
bool rstpd_markdown_viewer_is_key(void *viewer);
void rstpd_markdown_viewer_perform(void *viewer, uint32_t action);
void rstpd_markdown_viewer_destroy(void *viewer);

/* Native dialogs and clipboard. */
int32_t rstpd_alert(void *parent, const char *text, int32_t kind, const char *const *buttons,
                    size_t count);
char *rstpd_file_dialog(void *parent, int32_t mode, const char *title, const char *initial_dir,
                        const char *initial_name);
bool rstpd_font_dialog(void *parent, const RstpdFontC *initial, RstpdFontC *out);
bool rstpd_compare_options_dialog(void *parent, const RstpdCompareOptionsC *initial,
                                  RstpdCompareOptionsC *out);
char *rstpd_clipboard_get_text(void);
bool rstpd_clipboard_set_text(const char *text);
void rstpd_string_free(char *string);

void rstpd_test_markdown_viewer_page_down(void *viewer);
/* Runs a script in the viewer and returns its result; free with rstpd_string_free. */
char *rstpd_test_markdown_viewer_eval(void *viewer, const char *script);
void rstpd_test_push_alert_response(int32_t response);
void rstpd_test_clear_alert_responses(void);
void rstpd_test_set_font_dialog_response(bool accepted, const RstpdFontC *response);
bool rstpd_test_font_dialog_initial(RstpdFontC *out);
bool rstpd_test_take_font_dialog_opened(void);
void rstpd_test_set_compare_dialog_response(bool accepted,
                                            const RstpdCompareOptionsC *response);
bool rstpd_test_compare_dialog_initial(RstpdCompareOptionsC *out);
bool rstpd_test_take_compare_dialog_opened(void);

#ifdef __cplusplus
}
#endif

#endif
