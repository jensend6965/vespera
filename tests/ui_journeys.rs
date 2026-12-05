mod support;

use std::time::Duration;

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery, LayoutKind};
use slint::{ComponentHandle, Model};
use support::TestApp;

/// Sidebar width plus the one-pixel divider: the main column starts here.
const KEYBIND_SHELL_INSET: f32 = 249.0;
/// The centered page column is capped at `Theme.content-max-width`.
const CONTENT_MAX_WIDTH: f32 = 1100.0;
/// `Theme.page-padding`, also the minimum gutter on each side.
const PAGE_PADDING_MIN: f32 = 24.0;
/// `Theme.panel-padding`, used inside the keybind, rule, and raw panels.
const PANEL_PADDING: f32 = 16.0;
/// The keybind panel's inner padding on each side (`Theme.panel-padding`).
const KEYBIND_PANEL_PADDING: f32 = PANEL_PADDING;
/// `Theme.gap-controls`, between the header's section glyph and page title.
const HEADER_GLYPH_GAP: f32 = 8.0;

/// The page column geometry: `(gutter, content)`. Content fills the main column
/// with `PAGE_PADDING_MIN` gutters until the cap plus both gutters fits; beyond
/// that (`main > CONTENT_MAX_WIDTH + 2 * PAGE_PADDING_MIN`, a 1397 px window)
/// the column is capped and the spare space splits evenly:
///
/// `main = window - 249`, `gutter = max(24, (main - 1100) / 2)`,
/// `content = main - 2 * gutter`.
fn content_column(window_width: f32) -> (f32, f32) {
    let main = window_width - KEYBIND_SHELL_INSET;
    let gutter = PAGE_PADDING_MIN.max((main - CONTENT_MAX_WIDTH) / 2.0);
    (gutter, main - gutter * 2.0)
}

/// The x of the centered content column.
fn content_left(window_width: f32) -> f32 {
    KEYBIND_SHELL_INSET + content_column(window_width).0
}

/// The keybind list/detail viewport inside the centered panel.
fn keybind_viewport_width(window_width: f32) -> f32 {
    content_column(window_width).1 - KEYBIND_PANEL_PADDING * 2.0
}

/// The rule editor scroll viewport inside the centered editor panel.
fn rule_scroll_width(window_width: f32) -> f32 {
    content_column(window_width).1 - RULES_LIST_WIDTH - PANEL_GAP - PANEL_PADDING * 2.0
}

fn settle(millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(millis));
}

fn logical_window_size(app: &TestApp) -> (f32, f32) {
    let physical = app.ui.window().size();
    let scale = app.ui.window().scale_factor();
    (
        physical.width as f32 / scale,
        physical.height as f32 / scale,
    )
}

/// The sidebar list viewport in window coordinates: the `sidebar_scroll`
/// `FlatScrollView` element's top and bottom. Rows clipped outside it are
/// absent from the testing backend's accessibility tree, so window bounds alone
/// would accept a row that is inside the window but hidden by the list clip.
fn sidebar_viewport(app: &TestApp) -> (f32, f32) {
    let scroll = ElementHandle::find_by_element_id(&app.ui, "AppWindow::sidebar_scroll")
        .next()
        .expect("the sidebar FlatScrollView id is missing");
    let position = scroll.absolute_position();
    (position.y, position.y + scroll.size().height)
}

/// Whether the sidebar section model has a non-header row with this label.
fn sidebar_has_section(app: &TestApp, label: &str) -> bool {
    app.ui
        .get_sections()
        .iter()
        .any(|section| !section.show_header && section.label.as_str() == label)
}

/// The number of non-header rows in the sidebar section model.
fn sidebar_section_count(app: &TestApp) -> usize {
    app.ui
        .get_sections()
        .iter()
        .filter(|section| !section.show_header)
        .count()
}

/// The Diagnostics sidebar row's accessible name, which carries the badge
/// count while diagnostics exist. Mirrors `diagnostics_accessible_label` in
/// `ui/app.slint`, derived from the counts so the journey tracks the badge.
fn diagnostics_sidebar_label(app: &TestApp) -> String {
    let badge = app.ui.get_diagnostics_badge();
    if badge <= 0 {
        return "Diagnostics".to_owned();
    }
    let blocking = app.ui.get_blocking_count();
    if blocking > 0 {
        let plural = if blocking == 1 { "issue" } else { "issues" };
        return format!("Diagnostics, {blocking} blocking {plural}");
    }
    let warnings = app.ui.get_warning_count();
    if warnings > 0 {
        let plural = if warnings == 1 { "warning" } else { "warnings" };
        return format!("Diagnostics, {warnings} {plural}");
    }
    let plural = if badge == 1 { "issue" } else { "issues" };
    format!("Diagnostics, {badge} {plural}")
}

/// Asserts a sidebar row is fully inside the sidebar viewport and returns its
/// top edge. A fully clipped row cannot be found at all: the accessibility
/// traversal skips items whose clip rectangle does not intersect the viewport.
fn visible_sidebar_row_top(app: &TestApp, label: &str) -> f32 {
    let row = app.find_sidebar(label);
    let position = row.absolute_position();
    let size = row.size();
    let (viewport_top, viewport_bottom) = sidebar_viewport(app);
    assert!(
        position.y >= viewport_top - 0.5,
        "sidebar row {label:?} is clipped above the viewport: {} < {viewport_top}",
        position.y
    );
    assert!(
        position.y + size.height <= viewport_bottom + 0.5,
        "sidebar row {label:?} is clipped below the viewport: {}..{} > {viewport_bottom}",
        position.y,
        position.y + size.height
    );
    position.y
}

/// The keybind and rules page shells are the content-column layouts below the
/// header. Select by position only: a width regression must surface as a width
/// mismatch in the assertion, never as a missing element.
fn content_page_shell(app: &TestApp) -> ElementHandle {
    let (window_width, _) = logical_window_size(app);
    ElementQuery::from_root(&app.ui)
        .match_predicate(|element| element.layout_kind() == Some(LayoutKind::HorizontalLayout))
        .find_all()
        .into_iter()
        .filter(|element| {
            let position = element.absolute_position();
            (position.x - KEYBIND_SHELL_INSET).abs() <= 1.0 && position.y >= 40.0
        })
        .max_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .unwrap_or_else(|| panic!("content page shell not found at window width {window_width}"))
}

fn keybind_page_shell(app: &TestApp) -> ElementHandle {
    content_page_shell(app)
}

/// The File Routing page scroll view is the only content-column scroll view on
/// that page.
fn route_page_shell(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FlatScrollView")
        .find(|element| {
            (element.absolute_position().x - KEYBIND_SHELL_INSET).abs() <= 1.0
                && element.absolute_position().y >= 40.0
        })
        .expect("routing page shell")
}

/// The About page shell: the page's `FlatScrollView`, which fills the main
/// column below the header like the other page shells.
fn about_page_shell(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FlatScrollView")
        .find(|element| {
            (element.absolute_position().x - KEYBIND_SHELL_INSET).abs() <= 1.0
                && element.absolute_position().y >= 40.0
        })
        .expect("about page shell")
}

/// The Dashboard page shell: the overview page's scroll view, which holds the
/// Configuration, Compositor, and Config files cards.
fn dashboard_page_shell(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FlatScrollView")
        .find(|element| {
            (element.absolute_position().x - KEYBIND_SHELL_INSET).abs() <= 1.0
                && element.absolute_position().y >= 40.0
        })
        .expect("dashboard page shell")
}

/// Scrolls the Dashboard to its end, where the Config files inventory sits. The
/// Configuration and Compositor cards put it below the first viewport, so its
/// rows enter the accessibility tree only after this scroll.
fn scroll_dashboard_to_inventory(app: &TestApp) {
    dashboard_page_shell(app).scroll(0.0, -100_000.0);
    settle(300);
}

/// The vertical extent of an element in window coordinates.
fn vertical_band(element: &ElementHandle) -> (f32, f32) {
    let top = element.absolute_position().y;
    (top, top + element.size().height)
}

/// A Dashboard `DetailRow` that draws a divider: its divider band and the
/// bands occupied by its label and value texts.
struct DetailRowBands {
    label: String,
    row_top: f32,
    divider: (f32, f32),
    label_text: (f32, f32),
    value_text: (f32, f32),
}

/// Reads every materialized DetailRow that has a divider. A clipped row is
/// absent from the testing backend's tree, so callers collect at more than one
/// scroll position. The label and value are the first two texts in x order;
/// an optional indicator Badge follows them.
fn dashboard_detail_row_bands(app: &TestApp) -> Vec<DetailRowBands> {
    let mut bands = Vec::new();
    for row in ElementHandle::find_by_element_type_name(&app.ui, "DetailRow") {
        let row_width = row.size().width;
        let divider = row
            .query_descendants()
            .match_type_name("Rectangle")
            .find_all()
            .into_iter()
            .find(|element| {
                let size = element.size();
                size.height <= 1.5 && (size.width - row_width).abs() <= 0.5
            });
        let Some(divider) = divider else { continue };
        let mut texts = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .find_all();
        texts.sort_by(|left, right| {
            left.absolute_position()
                .x
                .total_cmp(&right.absolute_position().x)
        });
        let label = texts.first().expect("a DetailRow renders its label");
        let value = texts.get(1).expect("a DetailRow renders its value");
        bands.push(DetailRowBands {
            label: label
                .accessible_label()
                .expect("the label text has an accessible name")
                .to_string(),
            row_top: row.absolute_position().y,
            divider: vertical_band(&divider),
            label_text: vertical_band(label),
            value_text: vertical_band(value),
        });
    }
    bands
}

/// The rules editor pane, inside the editor card on the right of the list.
fn rule_editor_scroll(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_id(&app.ui, "AppWindow::rule-scroll")
        .next()
        .expect("rule editor scroll view")
}

/// Counts a badge label inside the keybind detail panel. `Default` badges are
/// rendered as plain text, so a count works across the always-present panel.
fn detail_badge_count(app: &TestApp, label: &str) -> usize {
    keybind_detail_scroll(app)
        .map(|detail| {
            detail
                .query_descendants()
                .match_accessible_role(AccessibleRole::Text)
                .match_accessible_label(label)
                .find_all()
                .len()
        })
        .unwrap_or(0)
}

/// Sets an explicit window size. Geometry journeys always step through a real
/// size change before measuring, so a panel that only mis-sizes after a resize
/// is still caught. The intermediate size is the documented minimum, except
/// when the target is 920x600: then the nudge uses 1000x640 so the final
/// `set_size` is still a change instead of a repeat of the construction size.
fn set_window_size(app: &TestApp, width: u32, height: u32) {
    let (nudge_width, nudge_height) = if (width, height) == (920, 600) {
        (1000, 640)
    } else {
        (920, 600)
    };
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(nudge_width, nudge_height));
    settle(100);
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(width, height));
    settle(250);
}

/// The list page's scroll view holds a KeybindRow. The detail page's advanced
/// scroll does not, so this lookup is deliberately page-specific.
fn keybind_list_scroll(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FlatScrollView")
        .find(|element| {
            element
                .id()
                .map(|id| id.as_str() != "AppWindow::keybind-group-scroll")
                .unwrap_or(true)
                && element
                    .query_descendants()
                    .match_type_name("KeybindRow")
                    .find_first()
                    .is_some()
        })
        .expect("keybind list scroll view")
}

fn keybind_detail_scroll(app: &TestApp) -> Option<ElementHandle> {
    ElementHandle::find_by_element_id(&app.ui, "AppWindow::keybind-group-scroll").next()
}

/// The recorder's wheel-capture overlay, enabled only while recording.
fn recorder_wheel_area(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_id(&app.ui, "AppWindow::record_wheel_area")
        .next()
        .expect(
            "the recorder wheel area is missing: expose `record_wheel_area` on AppWindow with \
             this element id",
        )
}

/// The keybind editor's merged Action field: one input is both the catalog
/// search box and the action draft. The editor must not expose a second search
/// input labelled `Find an action`.
fn keybind_action_field(app: &TestApp) -> ElementHandle {
    let fields: Vec<ElementHandle> = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::TextInput)
        .match_accessible_label("Action")
        .find_all();
    assert_eq!(
        fields.len(),
        1,
        "the keybind editor must expose exactly one Action field; found {}",
        fields.len()
    );
    fields.into_iter().next().unwrap()
}

/// Asserts the empty merged Action field shows the catalog-search placeholder.
/// LabeledInput publishes the placeholder as a visible Text, so a screen reader
/// and the accessibility tree see the same string.
fn assert_merged_action_field(app: &TestApp) {
    keybind_action_field(app);
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "the old separate \"Find an action\" catalog search must be gone"
    );
    assert!(
        find_accessible_text(app, "Search action catalog").is_some(),
        "the Action field must show the \"Search action catalog\" placeholder"
    );
}

fn action_names(app: &TestApp) -> Vec<String> {
    app.ui
        .get_actions()
        .iter()
        .map(|action| action.name.to_string())
        .collect()
}

fn catalog_heading(app: &TestApp) -> Option<ElementHandle> {
    find_accessible_text(app, "Action catalog")
}

/// The catalog's own scroll view inside the editor. The editor and the catalog
/// both hold `ActionRow`s; the inner catalog scroll sits lower in the window.
fn action_catalog_scroll(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FlatScrollView")
        .filter(|element| {
            element
                .query_descendants()
                .match_type_name("ActionRow")
                .find_first()
                .is_some()
        })
        .max_by(|left, right| {
            left.absolute_position()
                .y
                .partial_cmp(&right.absolute_position().y)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("action catalog scroll view")
}

/// Dispatches a wheel event at a fixed window position. `ElementHandle::scroll`
/// aims at an element's live center, which moves as the catalog scrolls, so a
/// control/reverse pair needs one stable point over the surface.
fn scroll_at(app: &TestApp, x: f32, y: f32, delta_x: f32, delta_y: f32) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(x, y),
            delta_x,
            delta_y,
        });
    settle(100);
}

fn keybind_row(app: &TestApp, chord: &str) -> ElementHandle {
    let prefix = format!("{chord} · ");
    ElementQuery::from_root(&app.ui)
        .match_type_name("KeybindRow")
        .match_predicate(move |element| {
            element
                .accessible_label()
                .is_some_and(|label| label.starts_with(prefix.as_str()))
        })
        .find_first()
        .unwrap_or_else(|| panic!("keybind row {chord:?} not found"))
}

/// Opens a binding's detail page and verifies the list page is gone.
fn open_keybind(app: &TestApp, chord: &str) {
    keybind_row(app, chord).invoke_accessible_default_action();
    settle(250);
    assert!(
        app.ui.get_keybind_detail_open(),
        "opening {chord:?} did not show the keybind detail page"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        format!("Keybinds / {chord}"),
        "unexpected breadcrumb after opening {chord:?}"
    );
}

/// Returns from the detail page to the list and verifies the list is showing.
fn back_to_keybinds(app: &TestApp) {
    app.find_button("Back to keybinds")
        .invoke_accessible_default_action();
    settle(250);
    assert!(
        !app.ui.get_keybind_detail_open(),
        "Back to keybinds did not close the detail page"
    );
    assert!(
        app.find_button_opt("New keybind").is_some(),
        "the keybind list page is not showing after Back"
    );
}

fn keybind_search(app: &TestApp, text: &str) {
    app.type_into("Search keybinds", text);
    settle(250);
}

/// Changes the query through the app callback, for use while the detail page is
/// mounted and the list's search field is not present.
fn set_keybind_query(app: &TestApp, text: &str) {
    app.ui.invoke_search_keybinds(text.into());
    settle(250);
}

fn find_accessible_text_containing(app: &TestApp, needle: &str) -> Option<ElementHandle> {
    let needle = needle.to_string();
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_predicate(move |element| {
            element
                .accessible_label()
                .is_some_and(|label| label.contains(needle.as_str()))
        })
        .find_first()
}

fn find_accessible_text(app: &TestApp, label: &str) -> Option<ElementHandle> {
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label(label)
        .find_first()
}

/// The panel is centered in the main column: it starts after the page gutter
/// and is as wide as the capped content column, independent of which page
/// (list or detail) is mounted.
fn keybind_panel_metrics(app: &TestApp) -> (f32, f32) {
    let (window_width, _) = logical_window_size(app);
    (content_left(window_width), content_column(window_width).1)
}

fn assert_keybind_page_widths(app: &TestApp, window_width: f32) {
    let page = keybind_page_shell(app);
    let page_position = page.absolute_position();
    let page_size = page.size();
    assert!(
        (page_position.x - KEYBIND_SHELL_INSET).abs() <= 1.0,
        "keybind page starts at {}, expected {KEYBIND_SHELL_INSET}",
        page_position.x
    );
    assert!(
        (page_size.width - (window_width - KEYBIND_SHELL_INSET)).abs() <= 1.0,
        "keybind page width {} != window {window_width} - {KEYBIND_SHELL_INSET}",
        page_size.width
    );
    assert!(
        page_position.x + page_size.width <= window_width + 0.5,
        "keybind page right {} exceeds window {window_width}",
        page_position.x + page_size.width
    );

    let (gutter, content) = content_column(window_width);
    let (panel_x, panel_width) = keybind_panel_metrics(app);
    assert!(
        (panel_x - (KEYBIND_SHELL_INSET + gutter)).abs() <= 1.0,
        "keybind panel starts at {panel_x}, expected {}",
        KEYBIND_SHELL_INSET + gutter
    );
    assert!(
        (panel_width - content).abs() <= 1.0,
        "keybind panel width {panel_width} != centered content {content}",
    );
    assert!(
        (panel_x + panel_width - (window_width - gutter)).abs() <= 1.0,
        "keybind panel right {} != window {window_width} - gutter {gutter}",
        panel_x + panel_width
    );
    assert!(
        panel_x + panel_width <= window_width + 0.5,
        "keybind panel right {} exceeds window {window_width}",
        panel_x + panel_width
    );
}

/// The browse viewport stays inside the window and its first row starts inside
/// it. Only valid on the list page.
fn assert_keybind_browse_geometry(app: &TestApp) {
    assert!(
        !app.ui.get_keybind_detail_open(),
        "browse geometry is only defined on the keybind list page"
    );
    let list = keybind_list_scroll(app);
    let list_position = list.absolute_position();
    let list_size = list.size();
    let (_, window_height) = logical_window_size(app);
    assert!(
        list_position.y >= 0.0 && list_position.y + list_size.height <= window_height + 1.0,
        "keybind list viewport {}..{} exceeds window height {window_height}",
        list_position.y,
        list_position.y + list_size.height
    );

    let first = ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow")
        .next()
        .expect("first keybind row");
    let first_y = first.absolute_position().y;
    assert!(
        first_y >= list_position.y - 1.0 && first_y < list_position.y + list_size.height,
        "first keybind row starts outside the list viewport: row {first_y}, viewport {}..{}",
        list_position.y,
        list_position.y + list_size.height
    );
    assert!(
        keybind_detail_scroll(app).is_none(),
        "the advanced detail scroll must not be mounted on the list page"
    );
}

fn add_keybind(app: &TestApp, chord: &str, action: &str) {
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", chord);
    app.type_into("Action", action);
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    settle(400);
    assert!(
        !app.ui.get_keybind_editor_open(),
        "Add keybind left the editor open"
    );
    assert!(
        app.ui.get_keybind_detail_open(),
        "Add keybind should land on the binding's detail page"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        format!("Keybinds / {chord}")
    );
}

/// A pending add or rename keeps its Advanced group and fills the detail panel.
fn assert_pending_keybind_detail(app: &TestApp, chord: &str) {
    let hint = app.ui.get_keybind_detail_hint();
    let prefix = format!("Pending binding for {chord}.");
    assert!(
        hint.starts_with(&prefix),
        "detail hint {hint:?} does not start with {prefix:?}"
    );
    app.find_group_header(&format!("Advanced · {chord}"));
    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "SettingGroupPanel").count() >= 1,
        "advanced detail group is missing for {chord}"
    );
    assert!(
        app.ui.get_keybind_detail_open(),
        "the pending binding must stay on the detail page"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        format!("Keybinds / {chord}")
    );
    let detail = keybind_detail_scroll(app).expect("advanced detail scroll view");
    assert_keybind_page_widths(app, logical_window_size(app).0);
    let position = detail.absolute_position();
    let width = detail.size().width;
    let (window_width, _) = logical_window_size(app);
    assert!(
        width > 0.0 && position.x + width <= window_width + 0.5,
        "the advanced detail panel overflows the window: {}..{}",
        position.x,
        position.x + width
    );
    assert!(
        app.ui.get_groups().row_count() > 0,
        "the detail page lost its Advanced groups for {chord}"
    );
}

const SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "general.autostart", "type": "string_array", "default": []},
        {"path": "appearance.rounded_corners", "type": "bool", "default": false},
        {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}
    ]
}"#;

#[test]
fn navigate_sections_and_search() {
    let app = TestApp::new(
        "navigate",
        "[appearance]\nrounded_corners = false\ncorner_radius = 8\n",
        SCHEMA,
    );

    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
    assert_eq!(app.ui.get_version_line().as_str(), "umbriel 9.9.9");

    app.click_sidebar("General");
    assert_eq!(app.ui.get_page_title().as_str(), "General");

    app.click_sidebar("Appearance");
    assert_eq!(app.ui.get_page_title().as_str(), "Appearance");
    assert!(app.ui.get_groups().row_count() > 0);

    app.type_into("Search settings", "corner_radius");
    assert_eq!(app.ui.get_page_title().as_str(), "Search results");
    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 1);
    let rows = groups.row_data(0).unwrap().rows;
    assert_eq!(rows.row_count(), 1);
    assert_eq!(
        rows.row_data(0).unwrap().key.as_str(),
        "appearance.corner_radius"
    );

    app.find_button("Clear search")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_page_title().as_str(), "Appearance");
}

/// The sidebar keeps the active section row inside its viewport after a
/// selection, after shrinking the list's layout, on first layout, and when a
/// search ends. While a search is active there is no active row, so the list
/// does not scroll.
///
/// Rows clipped out by the sidebar scroll viewport are not in the testing
/// backend's accessibility tree (`ItemTree::is_visible` is clip-based), so a
/// fully off-screen row cannot be clicked or invoked. This journey drives the
/// same `select-section` callback a `SidebarItem` click invokes for those, and
/// keeps the accessible action for a partially clipped row.
#[test]
fn sidebar_scrolls_the_active_section_into_view() {
    // Enough sections that the sidebar list overflows a 600 px window.
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "general.mod_key", "type": "string", "default": "Super"},
            {"path": "appearance.rounded_corners", "type": "bool", "default": false},
            {"path": "colors.enabled", "type": "bool", "default": true},
            {"path": "animation.enabled", "type": "bool", "default": true},
            {"path": "layout.enabled", "type": "bool", "default": true},
            {"path": "input.enabled", "type": "bool", "default": true},
            {"path": "keybinds.enabled", "type": "bool", "default": true},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "layer_rule[].match.namespace", "type": "string", "default": ""},
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "scratchpad[].name", "type": "string", "default": ""},
            {"path": "hot_corners[].enabled", "type": "bool", "default": false},
            {"path": "overview.enabled", "type": "bool", "default": true}
        ]
    }"#;
    let config = "[general]\nmod_key = \"Super\"\n";
    let app = TestApp::new("sidebar-reveal", config, schema);

    // Tall first: all rows fit, so selecting the last row needs no reveal.
    set_window_size(&app, 920, 1200);
    assert_eq!(logical_window_size(&app).1, 1200.0);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(200);
    let section_rows = sidebar_section_count(&app);
    let materialized = ElementHandle::find_by_element_type_name(&app.ui, "SidebarItem").count();
    assert_eq!(
        materialized, section_rows,
        "all section rows should fit at 920x1200"
    );

    app.find_sidebar("Raw TOML")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    visible_sidebar_row_top(&app, "Raw TOML");

    // Shrinking changes the scroll view's max-scroll, which re-applies the
    // stored reveal: a taller viewport could never hide the still-active last
    // row, so only this direction exercises the re-application.
    set_window_size(&app, 920, 600);
    assert_eq!(logical_window_size(&app).1, 600.0);
    assert!(
        app.ui.get_active_section_offset() > 600.0,
        "Raw TOML should sit below a 600 px viewport: offset {}",
        app.ui.get_active_section_offset()
    );
    visible_sidebar_row_top(&app, "Raw TOML");
    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "SidebarItem").count() < section_rows,
        "the sidebar list should no longer materialize every section row at 600 px"
    );

    // Dashboard is clipped off above; drive the callback a row click uses.
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_type_name("SidebarItem")
            .match_accessible_label("Dashboard")
            .find_first()
            .is_none(),
        "Dashboard should be clipped off above after the list scrolled down"
    );
    app.ui.invoke_select_section("dashboard".into());
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
    let dashboard_offset = app.ui.get_active_section_offset();
    assert!(
        dashboard_offset < 100.0,
        "Dashboard sits at the top of the list: offset {dashboard_offset}"
    );
    visible_sidebar_row_top(&app, "Dashboard");

    // A row straddling a viewport edge is still reachable through its accessible
    // action. Pick it by geometry, not by section name.
    let (viewport_top, viewport_bottom) = sidebar_viewport(&app);
    let straddling = ElementHandle::find_by_element_type_name(&app.ui, "SidebarItem")
        .find(|row| {
            let top = row.absolute_position().y;
            let bottom = top + row.size().height;
            (top < viewport_top && bottom > viewport_top)
                || (top < viewport_bottom && bottom > viewport_bottom)
        })
        .expect("a partially clipped sidebar row");
    let straddling_label = straddling.accessible_label().expect("row label");
    straddling.invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), straddling_label.as_str());
    visible_sidebar_row_top(&app, &straddling_label);

    // Back to the top before probing the fully clipped Diagnostics row.
    app.ui.invoke_select_section("dashboard".into());
    settle(300);
    visible_sidebar_row_top(&app, "Dashboard");

    // Diagnostics is fully clipped below, so the tree omits it; select it and
    // check the reveal.
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_type_name("SidebarItem")
            .match_accessible_label("Diagnostics")
            .find_first()
            .is_none(),
        "Diagnostics should be clipped out of the sidebar viewport"
    );
    app.ui.invoke_select_section("diagnostics".into());
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Diagnostics");
    assert!(app.ui.get_active_section_offset() >= 0.0);
    visible_sidebar_row_top(&app, "Diagnostics");

    // Toggling Advanced off before the search leaves the smaller list; turning
    // it back on during the search grows max-scroll, so the Flickable cannot
    // clamp the list and any movement would come from re-applying a reveal.
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(300);
    let sections_without_advanced = sidebar_section_count(&app);
    assert!(
        sidebar_has_section(&app, "About"),
        "About should be visible without Advanced"
    );
    assert!(
        !sidebar_has_section(&app, "Raw TOML"),
        "Raw TOML should require Advanced"
    );
    assert_eq!(app.ui.get_page_title().as_str(), "Diagnostics");
    visible_sidebar_row_top(&app, "Diagnostics");
    let before_search = app.find_sidebar("Diagnostics").absolute_position().y;

    // A search has no active section, so the list must not move.
    app.type_into("Search settings", "no-such-setting-zzz");
    settle(300);
    assert_eq!(
        app.ui.get_active_section_offset(),
        -1.0,
        "a search query should leave no active sidebar section"
    );
    let during_search = app.find_sidebar("Diagnostics").absolute_position().y;
    assert!(
        (during_search - before_search).abs() <= 0.5,
        "the sidebar list moved during a search: {before_search} -> {during_search}"
    );

    // Growing the list changes the section list and increases max-scroll while
    // the offset is the -1 sentinel. The stored "nothing to reveal" must not
    // re-snap the list to a row.
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(300);
    let sections_with_advanced = sidebar_section_count(&app);
    assert_eq!(
        sections_with_advanced,
        sections_without_advanced + 1,
        "Advanced should add exactly one sidebar row"
    );
    assert!(
        sidebar_has_section(&app, "About"),
        "About should stay visible with Advanced"
    );
    assert!(
        sidebar_has_section(&app, "Raw TOML"),
        "the row Advanced adds should be Raw TOML"
    );
    assert_eq!(
        app.ui.get_active_section_offset(),
        -1.0,
        "a search query should still leave no active sidebar section"
    );
    let after_toggle = app.find_sidebar("Diagnostics").absolute_position().y;
    assert!(
        (after_toggle - during_search).abs() <= 0.5,
        "the stored -1 reveal re-snapped the list: {during_search} -> {after_toggle}"
    );

    app.find_button("Clear search")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_active_section_offset() >= 0.0);
    assert_eq!(app.ui.get_page_title().as_str(), "Diagnostics");
    visible_sidebar_row_top(&app, "Diagnostics");

    // Launch path: opened directly on Raw with Advanced enabled, without any
    // size helper or selection. The reveal request is remembered and re-applied
    // when the content's scrollable range appears (`changed max-scroll`) on the
    // first layout tick.
    drop(app);
    let first = TestApp::new_in_section_advanced("sidebar-first-layout", config, schema, "raw");
    settle(300);
    assert_eq!(first.ui.get_page_title().as_str(), "Raw TOML");
    assert!(first.ui.get_active_section_offset() >= 0.0);
    visible_sidebar_row_top(&first, "Raw TOML");
}

/// The About page is reachable without Advanced, states the version, license,
/// disclaimer, and credits, and keeps its copy inside the centered page column.
#[test]
fn about_page_shows_version_license_and_disclaimer() {
    let app = TestApp::new("about", "[general]\nmod_key = \"Super\"\n", SCHEMA);
    set_window_size(&app, 920, 1200);
    assert_eq!(logical_window_size(&app).1, 1200.0);
    assert!(!app.ui.get_advanced());

    // The System group ends with Diagnostics, About.
    let diagnostics = app.find_sidebar("Diagnostics").absolute_position().y;
    let about = app.find_sidebar("About");
    let about_y = about.absolute_position().y;
    assert!(
        about_y > diagnostics,
        "About should follow Diagnostics: {about_y} <= {diagnostics}"
    );
    about.invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "About");

    // Follow the crate version so a release bump does not need a test edit.
    let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
    for text in [
        "About Vespera",
        "A native settings app for the Umbriel Wayland compositor.",
        version.as_str(),
        "GPL-3.0-or-later",
        "Vespera is an unofficial, community-built project. It is not part of, affiliated with, or endorsed by the Noctalia or Umbriel projects.",
        "Umbriel provides the configuration schema and user documentation that Vespera reads (MIT).",
        "The visual language is inspired by Noctalia v5 (MIT). No Noctalia logo, wordmark, or application artwork is used.",
        "https://github.com/noctalia-dev/umbriel",
        "https://github.com/noctalia-dev/noctalia",
        "Vespera is free software under the GNU General Public License v3.0 or later.",
        "Built with Slint under Slint's GPLv3 option.",
        "https://github.com/slint-ui/slint",
        "The line icons are original Vespera artwork.",
    ] {
        assert!(
            find_accessible_text(&app, text).is_some(),
            "the About page is missing {text:?}"
        );
    }

    // No artwork inside the page; the only main-column image above it is the
    // section glyph in the header.
    let shell = about_page_shell(&app);
    assert!(
        shell
            .query_descendants()
            .match_accessible_role(AccessibleRole::Image)
            .find_all()
            .is_empty(),
        "the About page content should contain no images"
    );
    let shell_top = shell.absolute_position().y;
    let header_images: Vec<ElementHandle> = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Image)
        .find_all()
        .into_iter()
        .filter(|image| {
            let position = image.absolute_position();
            position.x >= KEYBIND_SHELL_INSET - 1.0 && position.y < shell_top
        })
        .collect();
    assert_eq!(
        header_images.len(),
        1,
        "only the section glyph should be an image in the page header"
    );

    // At the minimum window the shell fills the main column and its copy stays
    // inside it; anything below the viewport is clipped by the scroll view.
    set_window_size(&app, 920, 600);
    assert_eq!(logical_window_size(&app).1, 600.0);
    let shell = about_page_shell(&app);
    let position = shell.absolute_position();
    let size = shell.size();
    assert!(
        (position.x - KEYBIND_SHELL_INSET).abs() <= 1.0,
        "the About shell starts at x={}, expected {KEYBIND_SHELL_INSET}",
        position.x
    );
    assert!(
        (size.width - (920.0 - KEYBIND_SHELL_INSET)).abs() <= 1.0,
        "the About shell width {} does not fill the main column",
        size.width
    );
    assert!(
        position.y + size.height <= 600.5,
        "the About shell overflows the window: {}..{}",
        position.y,
        position.y + size.height
    );

    let copy = shell
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .find_all();
    assert!(!copy.is_empty(), "the About page rendered no copy");
    let mut clipped_below = 0;
    let mut max_bottom: f32 = 0.0;
    for text in &copy {
        let text_position = text.absolute_position();
        let text_size = text.size();
        assert!(
            text_position.x >= position.x - 0.5
                && text_position.x + text_size.width <= position.x + size.width + 0.5,
            "About copy overflows the shell horizontally: {}..{}",
            text_position.x,
            text_position.x + text_size.width
        );
        let bottom = text_position.y + text_size.height;
        max_bottom = max_bottom.max(bottom);
        if bottom > position.y + size.height + 0.5 {
            clipped_below += 1;
        }
    }
    assert_eq!(
        shell.type_name().as_deref(),
        Some("FlatScrollView"),
        "the About page must be a scroll view, not an overflowing layout"
    );

    // Whether the copy is taller than the viewport depends on the font's metrics,
    // so assert the invariant instead of a height: at 920x600 the page is usable
    // when the copy either fits the shell or is reachable by scrolling it.
    let shell_bottom = position.y + size.height;
    if max_bottom <= shell_bottom + 0.5 {
        // All copy is visible; any remaining scroll range is padding, not copy.
        assert_eq!(
            clipped_below, 0,
            "About copy fits the shell bottom {shell_bottom} but is clipped \
             (tallest bottom {max_bottom})"
        );
    } else {
        assert!(
            clipped_below >= 1,
            "the About copy exceeds the shell bottom {shell_bottom} but no copy \
             reports being clipped (tallest bottom {max_bottom})"
        );
        let bottom_most = copy
            .iter()
            .max_by(|left, right| {
                let left = left.absolute_position().y + left.size().height;
                let right = right.absolute_position().y + right.size().height;
                left.total_cmp(&right)
            })
            .expect("the About page rendered no copy");
        let bottom_most_before = bottom_most.absolute_position().y;
        shell.scroll(0.0, -100_000.0);
        settle(150);
        let bottom_most_after = bottom_most.absolute_position().y;
        assert!(
            bottom_most_after < bottom_most_before - 1.0,
            "the About page did not scroll to reach copy clipped below the \
             viewport ({bottom_most_before} -> {bottom_most_after})"
        );
        assert!(
            bottom_most_after + bottom_most.size().height <= shell_bottom + 0.5,
            "the last About line stays unreachable at the 600 px viewport: \
             {}..{} > {shell_bottom}",
            bottom_most_after,
            bottom_most_after + bottom_most.size().height
        );
        assert!(
            bottom_most_after >= position.y - 0.5,
            "scrolling the About page pushed the last line above the viewport: \
             {bottom_most_after} < {}",
            position.y
        );
        shell.scroll(0.0, 100_000.0);
        settle(150);
        let restored = bottom_most.absolute_position().y;
        assert!(
            (restored - bottom_most_before).abs() <= 1.0,
            "scrolling the About page back did not restore the copy position \
             ({bottom_most_before} -> {restored})"
        );
    }

    // `--section about` opens the page without a selection, with Advanced off.
    drop(app);
    let launched = TestApp::new_in_section(
        "about-launch",
        "[general]\nmod_key = \"Super\"\n",
        SCHEMA,
        "about",
    );
    settle(300);
    assert!(!launched.ui.get_advanced());
    assert_eq!(launched.ui.get_page_title().as_str(), "About");
    assert!(find_accessible_text(&launched, "About Vespera").is_some());
}

/// The journey harness attaches `vespera::update::attach_update_check` with a
/// fake fetcher, so this journey exercises the production startup lines and
/// settings write offline: the version and initial latest lines, the settings
/// write behind the toggle, and the card's policy guard. The switch's own state
/// flip is covered by `update_toggle_updates_its_own_state`.
#[test]
fn update_card_shows_its_initial_state_and_persists_the_toggle() {
    // Discovery installs a temporary XDG_CONFIG_HOME, so the setting lands next
    // to a fixture config and never in the real user configuration.
    let app = TestApp::new_discovered(
        "update-card",
        Some("[appearance]\nrounded_corners = false\ncorner_radius = 8\n"),
        None,
        SCHEMA,
        false,
    );
    set_window_size(&app, 920, 1400);

    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .expect("the discovery harness must install XDG_CONFIG_HOME");
    let settings_path = vespera::update::settings_path()
        .expect("a temporary XDG_CONFIG_HOME must resolve the settings path");
    assert_eq!(
        settings_path,
        config_home.join("vespera").join("settings.toml"),
        "the update setting must live at $XDG_CONFIG_HOME/vespera/settings.toml"
    );
    assert!(
        !settings_path.exists(),
        "the journey must start without an update setting: {}",
        settings_path.display()
    );

    // The harness wiring fills the startup lines with the fake fetcher, so the
    // card contract is exercised offline without a local mirror.
    settle(100);

    assert_eq!(
        app.ui.get_update_version_line().as_str(),
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(app.ui.get_update_latest_line().as_str(), "Not checked yet");
    assert_eq!(app.ui.get_update_url().as_str(), "");
    assert!(!app.ui.get_update_available());
    assert!(app.ui.get_check_for_updates());
    assert!(!app.ui.get_checking_updates());

    // The production callback persists the preference and sets the property;
    // only the file is asserted here, because the switch state has its own
    // journey below.
    app.ui.invoke_set_check_for_updates(false);
    settle(100);
    assert!(
        settings_path.exists(),
        "toggling the check off must write {}",
        settings_path.display()
    );
    assert!(
        !vespera::update::Settings::load(&settings_path).check_for_updates,
        "false must round-trip through the settings file"
    );

    app.ui.invoke_set_check_for_updates(true);
    settle(100);
    assert!(
        vespera::update::Settings::load(&settings_path).check_for_updates,
        "true must round-trip through the settings file"
    );

    // Policy guard: the card offers only Check now and Release page. No control
    // in the rendered tree may carry an install or download action.
    let forbidden: Vec<String> = ElementQuery::from_root(&app.ui)
        .match_predicate(|element| {
            let control = matches!(
                element.accessible_role(),
                Some(
                    AccessibleRole::Button
                        | AccessibleRole::Checkbox
                        | AccessibleRole::Combobox
                        | AccessibleRole::RadioButton
                        | AccessibleRole::Slider
                        | AccessibleRole::Spinbox
                        | AccessibleRole::Switch
                        | AccessibleRole::Tab
                        | AccessibleRole::TextInput
                )
            );
            control
                && element.accessible_label().is_some_and(|label| {
                    let label = label.to_lowercase();
                    label.contains("install") || label.contains("download")
                })
        })
        .find_all()
        .into_iter()
        .filter_map(|element| {
            let label = element.accessible_label()?;
            Some(format!("{:?} {label:?}", element.type_name()))
        })
        .collect();
    assert!(
        forbidden.is_empty(),
        "the update card must not offer an install or download control: {forbidden:?}"
    );

    // The visible "Release page" button is reachable as this accessible label
    // and stays disabled until a release URL arrives.
    let release = app.find_button("Open the latest release page in a browser");
    assert_eq!(release.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(
        release.accessible_enabled(),
        Some(false),
        "the release action must be disabled while update_url is empty"
    );
}

/// Drives the real switch in the accessibility tree, not the UI property. The
/// harness attaches the production `set_check_for_updates` callback, which
/// saves the preference and then sets `check_for_updates`; this journey fails
/// if that callback stops setting the property, because the rendered switch
/// would stay inert.
#[test]
fn update_toggle_updates_its_own_state() {
    let app = TestApp::new_discovered(
        "update-toggle",
        Some("[appearance]\nrounded_corners = false\ncorner_radius = 8\n"),
        None,
        SCHEMA,
        false,
    );
    set_window_size(&app, 920, 1400);

    let settings_path = vespera::update::settings_path()
        .expect("a temporary XDG_CONFIG_HOME must resolve the settings path");
    settle(100);

    let toggle = app.find_switch("Check for updates on startup");
    assert_eq!(
        toggle.accessible_checked(),
        Some(true),
        "the check starts on: no settings file exists yet"
    );
    toggle.invoke_accessible_default_action();
    settle(100);

    assert!(
        !app.ui.get_check_for_updates(),
        "invoking the switch must flip check_for_updates; the toggle reads that property"
    );
    assert_eq!(
        app.find_switch("Check for updates on startup")
            .accessible_checked(),
        Some(false),
        "the rendered switch must show the new state"
    );
    assert!(
        !vespera::update::Settings::load(&settings_path).check_for_updates,
        "turning the check off must persist false to {}",
        settings_path.display()
    );

    app.find_switch("Check for updates on startup")
        .invoke_accessible_default_action();
    settle(100);

    assert!(
        app.ui.get_check_for_updates(),
        "invoking the switch again must re-enable the check without a restart"
    );
    assert_eq!(
        app.find_switch("Check for updates on startup")
            .accessible_checked(),
        Some(true),
        "the rendered switch must show the restored state"
    );
    assert!(
        vespera::update::Settings::load(&settings_path).check_for_updates,
        "turning the check on must persist true to {}",
        settings_path.display()
    );
}

/// `PLAN.md` and `SECURITY.md` promise that opting out means no outbound
/// request at all, so the manual check must follow the setting: enabled only
/// while the check is on and no request is in flight.
#[test]
fn check_now_is_disabled_when_the_check_is_off() {
    let app = TestApp::new_discovered(
        "update-check-now",
        Some("[appearance]\nrounded_corners = false\ncorner_radius = 8\n"),
        None,
        SCHEMA,
        false,
    );
    set_window_size(&app, 920, 1400);

    assert!(app.ui.get_check_for_updates());
    assert!(!app.ui.get_checking_updates());
    assert_eq!(
        app.find_button("Check for updates now")
            .accessible_enabled(),
        Some(true),
        "with the check on and no request in flight, Check now must be usable"
    );

    // Set the property directly: this journey pins the gate on the setting, not
    // the switch, whose save-and-flip path is pinned above.
    app.ui.set_check_for_updates(false);
    settle(100);

    assert!(!app.ui.get_check_for_updates());
    assert!(!app.ui.get_checking_updates());
    assert_eq!(
        app.find_button("Check for updates now")
            .accessible_enabled(),
        Some(false),
        "with the check opted out, Check now must stay disabled: no request at all"
    );
}

/// A `ToolButton` must join the tab order and activate on Return, like
/// `PrimaryButton`. The testing backend exposes no focused-element query, so this
/// journey proves keyboard reach by behaviour: with the search field focused, one
/// Tab must move focus to the first `ToolButton` after it in item order (the
/// Dashboard header's "Advanced" toggle) and Return must flip `advanced`. Before
/// the fix no element after the search box is a `FocusScope`, so Tab clears the
/// focus and Return is inert.
///
/// The update check is turned off first: the "Check now" `PrimaryButton` is the
/// only other focusable element on the Dashboard, and a stray Return must not
/// start an outbound request.
#[test]
fn tool_button_joins_the_tab_order_and_activates_with_return() {
    // Discovery installs a temporary XDG_CONFIG_HOME, so the persisted setting
    // never reaches the real user configuration.
    let app = TestApp::new_discovered(
        "tool-button-tab",
        Some("[appearance]\ncorner_radius = 8\n"),
        None,
        SCHEMA,
        false,
    );
    set_window_size(&app, 920, 1400);
    app.ui.invoke_set_check_for_updates(false);
    settle(100);
    app.click_sidebar("Dashboard");
    settle(200);
    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
    assert!(!app.ui.get_advanced());

    // Positive control: a typed key reaches the focused text input. Without it a
    // red assertion below could just mean key dispatch is broken in the harness.
    app.find_text_input("Search settings")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    settle(50);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "z".into() });
    settle(50);
    assert_eq!(
        app.ui.get_query().as_str(),
        "z",
        "the clicked search field must be focused and receive key events"
    );
    // Reset through the accessibility value, so the pointer focus stays put and
    // the Dashboard returns without rebuilding the header.
    app.type_into("Search settings", "");
    settle(200);
    assert_eq!(app.ui.get_query().as_str(), "");

    dispatch_tab(&app);
    settle(50);
    dispatch_enter(&app);
    settle(100);

    assert!(
        app.ui.get_advanced(),
        "Tab from the focused search field must focus the header's Advanced ToolButton, \
         and Return must activate it; a ToolButton that is not a FocusScope never joins \
         the tab order"
    );
}

#[test]
fn toggle_undo_redo_discard_and_save() {
    let app = TestApp::new("edit", "[appearance]\nrounded_corners = false\n", SCHEMA);
    app.click_sidebar("Appearance");

    let toggle = app.find_switch("Rounded Corners");
    assert_eq!(toggle.accessible_checked(), Some(false));

    toggle.invoke_accessible_default_action();
    assert!(app.ui.get_dirty());
    assert!(app.ui.get_can_undo());
    assert!(
        app.ui
            .get_pending_label()
            .contains("Previewing 1 unsaved change")
    );
    assert!(
        app.preview_calls()
            .contains("set appearance.rounded_corners true")
    );

    app.find_button("Undo").invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    assert!(app.ui.get_can_redo());

    app.find_button("Redo").invoke_accessible_default_action();
    assert!(app.ui.get_dirty());

    app.find_button("Reset Rounded Corners")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(false)
    );

    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    app.find_button("Discard")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("appearance")
            .and_then(|table| table.get("rounded_corners"))
            .and_then(toml::Value::as_bool),
        Some(true)
    );
}

#[test]
fn external_atomic_replace_waits_for_an_explicit_refresh() {
    let app = TestApp::new(
        "watch-clean",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    app.find_button("Undo").invoke_accessible_default_action();
    assert!(app.ui.get_can_redo());
    let replacement = app.config.with_file_name("replacement.toml");
    std::fs::write(&replacement, "[appearance]\nrounded_corners = true\n").unwrap();
    std::fs::rename(&replacement, &app.config).unwrap();

    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1100));
    assert!(app.ui.get_external_change_message().contains("config.toml"));
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(false)
    );
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    assert!(app.ui.get_external_change_message().is_empty());
    assert!(!app.ui.get_can_redo());
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(true)
    );
}

#[test]
fn external_edit_keeps_a_draft_and_requires_discard_to_refresh() {
    let app = TestApp::new(
        "watch-pending",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    std::fs::write(
        &app.config,
        "[appearance]\nrounded_corners = false\n# external\n",
    )
    .unwrap();

    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().contains("config.toml"));
    assert!(app.ui.get_dirty());
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(true)
    );
    let refresh = app.find_button("Discard changes & Refresh");
    assert!(refresh.absolute_position().y + refresh.size().height <= 600.0);
    app.ui.invoke_apply_changes();
    assert!(
        std::fs::read_to_string(&app.config)
            .unwrap()
            .contains("# external")
    );
    assert!(app.ui.get_dirty());

    app.find_button("Discard changes & Refresh")
        .invoke_accessible_default_action();
    assert!(app.ui.get_external_change_message().is_empty());
    assert!(!app.ui.get_dirty());
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(false)
    );
    assert!(
        app.preview_calls()
            .contains("unset appearance.rounded_corners")
    );
}

#[test]
fn external_include_and_route_edits_trigger_the_same_conflict() {
    let app = TestApp::new(
        "watch-dependencies",
        "[include]\nfiles = [\"appearance.toml\"]\n",
        SCHEMA,
    );
    let included = app.config.parent().unwrap().join("appearance.toml");
    std::fs::write(&included, "[appearance]\nrounded_corners = false\n").unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    std::fs::write(&included, "[appearance]\nrounded_corners = true\n").unwrap();
    app.ui.invoke_check_files();
    assert!(
        app.ui
            .get_external_change_message()
            .contains("appearance.toml")
    );
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    assert!(app.ui.get_external_change_message().is_empty());

    let sidecar = app
        .config
        .parent()
        .unwrap()
        .join(".config.toml.vespera-routes.toml");
    std::fs::write(
        &sidecar,
        "[routes]\nappearance = \"sections/appearance.toml\"\n",
    )
    .unwrap();
    app.ui.invoke_check_files();
    assert!(
        app.ui
            .get_external_change_message()
            .contains("vespera-routes.toml")
    );
    app.click_sidebar("File Routing");
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_text_input("File for Appearance")
            .accessible_value()
            .as_deref(),
        Some("sections/appearance.toml")
    );
}

#[test]
fn external_change_preserves_raw_draft_until_explicit_discard() {
    let app = TestApp::new("watch-raw", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    app.find_editor("Raw TOML")
        .set_accessible_value("[appearance]\ncorner_radius = 12\n");
    assert!(app.ui.get_raw_dirty());
    std::fs::write(&app.config, "[appearance]\ncorner_radius = 9\n").unwrap();
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().contains("config.toml"));
    assert!(app.ui.get_raw_content().contains("corner_radius = 12"));
    app.ui.invoke_save_raw();
    assert!(
        std::fs::read_to_string(&app.config)
            .unwrap()
            .contains("corner_radius = 9")
    );

    app.find_button("Discard changes & Refresh")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_raw_dirty());
    assert!(app.ui.get_external_change_message().is_empty());
    assert!(app.ui.get_raw_content().contains("corner_radius = 9"));
}

#[test]
fn external_change_preserves_an_unsubmitted_route_path() {
    let app = TestApp::new(
        "watch-route-draft",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("File Routing");
    settle(300);
    assert_eq!(
        route_page_shell(&app).size().width,
        920.0 - KEYBIND_SHELL_INSET,
        "the routing page should fill the main column"
    );
    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("sections/appearance.toml");
    assert!(app.ui.get_route_dirty());
    std::fs::write(
        &app.config,
        "[appearance]\nrounded_corners = false\n# external\n",
    )
    .unwrap();
    app.ui.invoke_check_files();
    settle(300);
    assert!(app.ui.get_external_change_message().contains("config.toml"));
    assert_eq!(
        route_page_shell(&app).size().width,
        920.0 - KEYBIND_SHELL_INSET,
        "the routing page width must survive the external-change rebuild"
    );
    assert_eq!(
        app.find_text_input("File for Appearance")
            .accessible_value()
            .as_deref(),
        Some("sections/appearance.toml")
    );

    app.find_button("Discard changes & Refresh")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_route_dirty());
    assert!(app.ui.get_external_change_message().is_empty());
    assert_eq!(
        app.find_text_input("File for Appearance")
            .accessible_value()
            .as_deref(),
        Some("")
    );
}

#[test]
fn route_draft_requires_explicit_discard_before_manual_refresh() {
    let app = TestApp::new(
        "watch-route-refresh",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    app.click_sidebar("File Routing");
    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("settings.toml");
    assert!(app.ui.get_route_dirty());
    let close = app
        .ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert_eq!(close, slint::platform::WindowEventDispatchResult::Rejected);
    app.ui.invoke_refresh();
    assert!(app.ui.get_error_message().contains("route paths"));
    assert!(app.ui.get_route_dirty());
    app.find_button("Discard route edits")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_route_dirty());
    assert_eq!(
        app.find_text_input("File for Appearance")
            .accessible_value()
            .as_deref(),
        Some("")
    );
    app.ui.invoke_refresh();
    assert!(app.ui.get_error_message().is_empty());
}

#[test]
fn refresh_drops_a_raw_file_selection_that_is_no_longer_included() {
    let app = TestApp::new(
        "watch-removed-include",
        "[include]\nfiles = [\"appearance.toml\"]\n",
        SCHEMA,
    );
    let included = app.config.parent().unwrap().join("appearance.toml");
    std::fs::write(&included, "[appearance]\ncorner_radius = 12\n").unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    app.find_button("appearance.toml")
        .invoke_accessible_default_action();
    assert!(app.ui.get_raw_content().contains("corner_radius = 12"));

    std::fs::write(&app.config, "[appearance]\ncorner_radius = 8\n").unwrap();
    app.ui.invoke_check_files();
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    assert!(app.ui.get_raw_path_label().contains("config.toml"));
    assert!(app.ui.get_raw_content().contains("corner_radius = 8"));
    assert_eq!(app.ui.get_raw_files().row_count(), 1);
}

#[test]
fn refreshing_an_include_list_updates_the_watched_files() {
    let app = TestApp::new(
        "watch-include-list",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    let included = app.config.parent().unwrap().join("appearance.toml");
    std::fs::write(&included, "[appearance]\ncorner_radius = 10\n").unwrap();
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());

    std::fs::write(&app.config, "[include]\nfiles = [\"appearance.toml\"]\n").unwrap();
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().contains("config.toml"));
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    std::fs::write(&included, "[appearance]\ncorner_radius = 12\n").unwrap();
    app.ui.invoke_check_files();
    assert!(
        app.ui
            .get_external_change_message()
            .contains("appearance.toml")
    );

    std::fs::write(&app.config, "[appearance]\ncorner_radius = 8\n").unwrap();
    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    std::fs::write(&included, "[appearance]\ncorner_radius = 16\n").unwrap();
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
}

const EDIT_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "appearance.mode", "type": "enum", "values": ["auto", "dark", "light"], "default": "auto"},
        {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8},
        {"path": "appearance.font", "type": "string", "default": "Inter 10"}
    ]
}"#;

#[test]
fn enum_slider_and_text_controls_edit() {
    let app = TestApp::new(
        "controls",
        "[appearance]\nmode = \"auto\"\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        EDIT_SCHEMA,
    );
    app.click_sidebar("Appearance");

    let mode = app.find_combobox("Mode");
    assert_eq!(mode.accessible_value().as_deref(), Some("auto"));
    mode.invoke_accessible_increment_action();
    assert!(app.ui.get_dirty());
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("dark")
    );

    app.find_slider("Corner Radius")
        .invoke_accessible_increment_action();
    assert!(app.ui.get_dirty());
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("9")
    );

    let font = app.find_text_input("Font");
    font.mock_single_click(slint::platform::PointerEventButton::Left);
    font.set_accessible_value("Inter 12");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let appearance = saved.get("appearance").unwrap();
    assert_eq!(
        appearance.get("mode").and_then(toml::Value::as_str),
        Some("dark")
    );
    assert_eq!(
        appearance
            .get("corner_radius")
            .and_then(toml::Value::as_integer),
        Some(9)
    );
    assert_eq!(
        appearance.get("font").and_then(toml::Value::as_str),
        Some("Inter 12")
    );
}

#[test]
fn single_value_schema_enum_does_not_create_a_draft() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.mode", "type": "enum", "values": ["auto"], "default": "auto"}
        ]
    }"#;
    let app = TestApp::new(
        "single-value-enum",
        "[appearance]\nmode = \"auto\"\n",
        schema,
    );
    app.click_sidebar("Appearance");

    let mode = app.find_combobox("Mode");
    assert_eq!(mode.accessible_value().as_deref(), Some("auto"));
    mode.invoke_accessible_increment_action();

    assert!(!app.ui.get_dirty());
    assert!(!app.ui.get_can_undo());
    assert!(app.preview_calls().is_empty());
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("auto")
    );
}

const RULE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "window_rule[].match.app_id", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].match.title", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].blur", "type": "bool", "default": false}
    ]
}"#;

#[test]
fn add_a_window_rule_and_save() {
    let app = TestApp::new(
        "rules",
        "[[window_rule]]\nmatch.app_id = \"^kitty$\"\nblur = false\n",
        RULE_SCHEMA,
    );
    app.click_sidebar("Window Rules");
    assert!(app.ui.get_rules_visible());
    assert_eq!(app.ui.get_rules().row_count(), 1);

    app.find_button("Add").invoke_accessible_default_action();
    assert!(app.ui.get_dirty());
    assert_eq!(app.ui.get_rules().row_count(), 2);
    assert!(app.ui.get_rule_summary().contains("1 pending"));

    app.find_rule("Any window")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_rule_selected_title().as_str(), "Any window");

    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^new$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let rules = saved.get("window_rule").unwrap().as_array().unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(
        rules[1]
            .get("match")
            .and_then(|matcher| matcher.get("app_id"))
            .and_then(toml::Value::as_str),
        Some("^new$")
    );
}

/// The live match count follows `match.is_maximized`: `true` counts windows
/// maximized to the edges too, and `false` excludes every maximized window.
#[test]
fn window_rule_live_match_count_covers_is_maximized() {
    let app = TestApp::new(
        "rule-match-maximized",
        "[[window_rule]]\nmatch.app_id = \"^max$\"\nmatch.is_maximized = true\n\n\
         [[window_rule]]\nmatch.app_id = \"^plain$\"\nmatch.is_maximized = false\n",
        RULE_SCHEMA,
    );
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[
            {"id":"win-max","app_id":"max","title":"Max","maximized":true},
            {"id":"win-edges","app_id":"max","title":"Edges","maximized":true,"maximized_to_edges":true},
            {"id":"win-tile","app_id":"max","title":"Tile","maximized":false},
            {"id":"win-plain","app_id":"plain","title":"Plain","maximized":false},
            {"id":"win-plain-max","app_id":"plain","title":"Plain max","maximized":true,"maximized_to_edges":true}
        ]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);

    app.click_sidebar("Window Rules");
    settle(300);
    let detail = app.ui.get_rule_selected_detail();
    assert!(
        detail.contains("2 windows"),
        "is_maximized = true should match both maximized windows and skip the tiled one: {detail}"
    );

    app.find_rule("^plain$").invoke_accessible_default_action();
    settle(200);
    let detail = app.ui.get_rule_selected_detail();
    assert!(
        detail.contains("1 window"),
        "is_maximized = false should match only the unmaximized window: {detail}"
    );
    assert!(
        !detail.contains("2 windows"),
        "is_maximized = false counted maximized windows: {detail}"
    );
}

const RULE_FULLSCREEN_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "window_rule[].match.app_id", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].match.is_fullscreen", "type": "bool", "default": false}
    ]
}"#;

/// The live match count follows `match.is_fullscreen`: `true` counts only the
/// fullscreen window, and `false` matches only the windowed one. Both windows sit
/// on the same output and workspace, so no other selector can separate them.
#[test]
fn window_rule_live_match_count_is_fullscreen() {
    let app = TestApp::new(
        "rule-match-fullscreen",
        "[[window_rule]]\nmatch.is_fullscreen = true\n\n\
         [[window_rule]]\nmatch.is_fullscreen = false\n\n\
         [[window_rule]]\nmatch.app_id = \"^full$\"\nmatch.is_fullscreen = false\n\n\
         [[window_rule]]\nmatch.app_id = \"^windowed$\"\nmatch.is_fullscreen = true\n",
        RULE_FULLSCREEN_SCHEMA,
    );
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-full","app_id":"full","title":"Game","output":"DP-1","workspace":"DP-1:1","fullscreen":true},
            {"id":"win-windowed","app_id":"windowed","title":"Editor","output":"DP-1","workspace":"DP-1:1","fullscreen":false}
        ]"#,
        r#"[
            {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"dwindle"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 4);
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "is_fullscreen = true should match only the fullscreen window"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 window",
        "is_fullscreen = false should match only the windowed window"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "0 windows",
        "is_fullscreen = false must not match the fullscreen window"
    );
    assert_eq!(
        rules.row_data(3).unwrap().match_text.as_str(),
        "0 windows",
        "is_fullscreen = true must not match the windowed window"
    );
}

const RULE_WORKSPACE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "window_rule[].match.app_id", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].match.layout", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].match.output", "type": "string_or_string_array", "default": ""},
        {"path": "window_rule[].match.is_alone", "type": "bool", "default": false},
        {"path": "window_rule[].match.is_only_window", "type": "bool", "default": false},
        {"path": "window_rule[].match.is_cast_target", "type": "bool", "default": false},
        {"path": "window_rule[].match.at_startup", "type": "bool", "default": false}
    ]
}"#;

/// Reseeds the fake live state and re-queries it before opening the rules page.
fn refresh_live_rule_state(app: &TestApp, windows: &str, workspaces: &str) {
    app.seed_live_windows_and_workspaces(windows, workspaces);
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);
}

/// The live match count covers the workspace selectors: `match.layout` reads the
/// workspace's layout, `is_alone` counts only tiled peers, and `is_only_window`
/// counts floating peers too.
#[test]
fn window_rule_live_match_count_covers_layout_and_alone_selectors() {
    let app = TestApp::new(
        "rule-match-workspace",
        "[[window_rule]]\nmatch.layout = \"master\"\n\n\
         [[window_rule]]\nmatch.layout = [\"dwindle\", \"scrolling\"]\n\n\
         [[window_rule]]\nmatch.is_alone = true\n\n\
         [[window_rule]]\nmatch.is_only_window = true\n",
        RULE_WORKSPACE_SCHEMA,
    );
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-solo","app_id":"solo","workspace":"DP-1:1","floating":false},
            {"id":"win-pair-a","app_id":"pair","workspace":"DP-1:2","floating":false},
            {"id":"win-pair-b","app_id":"pair","workspace":"DP-1:2","floating":false},
            {"id":"win-float","app_id":"float","workspace":"DP-1:2","floating":true},
            {"id":"win-scroll","app_id":"scroll","workspace":"DP-1:3","floating":false}
        ]"#,
        r#"[
            {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"master"},
            {"id":"DP-1:2","name":"web","index":2,"active":false,"layout":"dwindle"},
            {"id":"DP-1:3","name":"game","index":3,"active":false,"layout":"scrolling"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 4);
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "match.layout = \"master\" should match only the master workspace"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "4 windows",
        "an array layout should match every window on dwindle or scrolling"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "2 windows",
        "is_alone should match the two lone tiled windows only"
    );
    assert_eq!(
        rules.row_data(3).unwrap().match_text.as_str(),
        "2 windows",
        "is_only_window should match the two single-window workspaces"
    );

    // The selected detail carries the same live count.
    assert!(
        app.ui.get_rule_selected_detail().contains("· 1 window"),
        "unexpected selected detail: {}",
        app.ui.get_rule_selected_detail()
    );
}

/// A window without a workspace, or with one the live workspace list does not
/// know, never matches a layout selector. An empty array selector places no
/// constraint even for those windows.
#[test]
fn window_rule_live_match_count_skips_unknown_workspace_for_layout() {
    let app = TestApp::new(
        "rule-match-unknown-workspace",
        "[[window_rule]]\nmatch.layout = \"master\"\n\n\
         [[window_rule]]\nmatch.app_id = \"\"\n\n\
         [[window_rule]]\nmatch.app_id = []\n",
        RULE_WORKSPACE_SCHEMA,
    );
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-known","app_id":"known","workspace":"DP-1:1"},
            {"id":"win-empty","app_id":"empty","workspace":""},
            {"id":"win-unknown","app_id":"unknown","workspace":"DP-9:9"}
        ]"#,
        r#"[
            {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"master"},
            {"id":"DP-1:2","name":"web","index":2,"active":false,"layout":"dwindle"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 3);
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "only the window on the known master workspace should match"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "3 windows",
        "the unconstrained rule should still see every live window"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "3 windows",
        "an empty app_id array must not constrain the match"
    );
}

/// In a scrolling layout every tiled window of the only occupied column is alone,
/// even with peers in that column; a second occupied column ends that.
#[test]
fn window_rule_live_match_count_is_alone_in_a_scrolling_column() {
    let app = TestApp::new(
        "rule-match-alone-scrolling",
        "[[window_rule]]\nmatch.is_alone = true\n",
        RULE_WORKSPACE_SCHEMA,
    );
    let workspaces = r#"[
        {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"scrolling"}
    ]"#;
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-a","app_id":"a","workspace":"DP-1:1","column":0},
            {"id":"win-b","app_id":"b","workspace":"DP-1:1","column":0}
        ]"#,
        workspaces,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    assert_eq!(
        app.ui.get_rules().row_data(0).unwrap().match_text.as_str(),
        "2 windows",
        "both windows of the sole scrolling column are alone together"
    );
    assert!(
        app.ui.get_rule_selected_detail().contains("2 windows"),
        "unexpected selected detail: {}",
        app.ui.get_rule_selected_detail()
    );

    app.seed_live_windows_and_workspaces(
        r#"[
            {"id":"win-a","app_id":"a","workspace":"DP-1:1","column":0},
            {"id":"win-b","app_id":"b","workspace":"DP-1:1","column":1}
        ]"#,
        workspaces,
    );
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.ui.get_rules().row_data(0).unwrap().match_text.as_str(),
        "0 windows",
        "two occupied columns mean neither window is alone"
    );
}

/// `is_only_window` ignores pinned peers, and a pinned window is never the only
/// window of its workspace.
#[test]
fn window_rule_live_match_count_is_only_window_ignores_pinned_peers() {
    let app = TestApp::new(
        "rule-match-only-pinned",
        "[[window_rule]]\nmatch.app_id = \"tiled\"\nmatch.is_only_window = true\n\n\
         [[window_rule]]\nmatch.app_id = \"pinned\"\nmatch.is_only_window = true\n",
        RULE_WORKSPACE_SCHEMA,
    );
    let workspaces = r#"[
        {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"dwindle"}
    ]"#;
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-tiled","app_id":"tiled","workspace":"DP-1:1"},
            {"id":"win-pinned","app_id":"pinned","workspace":"DP-1:1","pinned":true}
        ]"#,
        workspaces,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "the pinned peer does not stop the tiled window from being the only one"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "0 windows",
        "a pinned window floats above the workspace and is not the only window"
    );

    app.seed_live_windows_and_workspaces(
        r#"[
            {"id":"win-pinned","app_id":"pinned","workspace":"DP-1:1","pinned":true}
        ]"#,
        workspaces,
    );
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_data(0).unwrap().match_text.as_str(), "0 windows");
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "0 windows",
        "a lone pinned window is still not the only window"
    );
}

/// Minimized windows stay mapped and floating, so `is_only_window` counts them as
/// company. A tiled window with a minimized peer is not alone, and a lone
/// minimized float is the only window on its workspace.
#[test]
fn window_rule_live_match_count_is_only_window_counts_minimized_peers() {
    let app = TestApp::new(
        "rule-match-only-minimized",
        "[[window_rule]]\nmatch.app_id = \"tiled\"\nmatch.is_only_window = true\n\n\
         [[window_rule]]\nmatch.app_id = \"minimized\"\nmatch.is_only_window = true\n",
        RULE_WORKSPACE_SCHEMA,
    );
    let workspaces = r#"[
        {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"dwindle"}
    ]"#;
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-tiled","app_id":"tiled","workspace":"DP-1:1"},
            {"id":"win-min","app_id":"minimized","workspace":"DP-1:1","floating":true,"minimized":true}
        ]"#,
        workspaces,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "0 windows",
        "a minimized peer still shares the workspace, so the tiled window is not alone"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "0 windows",
        "the minimized window has the tiled window as company"
    );

    app.seed_live_windows_and_workspaces(
        r#"[
            {"id":"win-min","app_id":"minimized","workspace":"DP-1:1","floating":true,"minimized":true}
        ]"#,
        workspaces,
    );
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "0 windows",
        "the absent tiled window cannot match"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 window",
        "a lone minimized float is the only window on its workspace"
    );
}

/// `match.output` searches the connector name; other outputs never match, and an
/// empty array places no constraint.
#[test]
fn window_rule_live_match_count_honors_output_selector() {
    let app = TestApp::new(
        "rule-match-output",
        "[[window_rule]]\nmatch.output = \"DP-2\"\n\n\
         [[window_rule]]\nmatch.output = [\"DP-2\", \"DP-3\"]\n\n\
         [[window_rule]]\nmatch.output = []\n",
        RULE_WORKSPACE_SCHEMA,
    );
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-dp2","app_id":"dp2","output":"DP-2","workspace":"DP-2:1"},
            {"id":"win-dp1","app_id":"dp1","output":"DP-1","workspace":"DP-1:1"},
            {"id":"win-hdmi","app_id":"hdmi","output":"HDMI-A-1","workspace":"HDMI-A-1:1"},
            {"id":"win-none","app_id":"none","output":"","workspace":"DP-2:1"}
        ]"#,
        r#"[
            {"id":"DP-2:1","name":"main","index":1,"active":true,"layout":"dwindle"},
            {"id":"DP-1:1","name":"one","index":1,"active":false,"layout":"dwindle"},
            {"id":"HDMI-A-1:1","name":"tv","index":1,"active":false,"layout":"dwindle"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "only the DP-2 window should match the string selector"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 window",
        "the array form should still exclude DP-1 and HDMI-A-1"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "4 windows",
        "an empty output array must not constrain the match"
    );
}

/// `match.output` searches the monitor descriptor as well as the connector, so a
/// model or make selects an output without naming its connector. An array matches
/// across both, and a display without EDID identity remains connector-only.
#[test]
fn window_rule_live_match_count_honors_output_descriptor() {
    let app = TestApp::new(
        "rule-match-output-descriptor",
        "[[window_rule]]\nmatch.output = \"VG30VQL1A\"\n\n\
         [[window_rule]]\nmatch.output = \"ASUSTek\"\n\n\
         [[window_rule]]\nmatch.output = [\"VG30VQL1A\", \"HDMI-A-1\"]\n\n\
         [[window_rule]]\nmatch.output = \"HDMI-A-1\"\n",
        RULE_WORKSPACE_SCHEMA,
    );
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[
            {"name":"DP-2","make":"ASUSTek COMPUTER INC","model":"VG30VQL1A","serial":"MBLMDW017927","config_name":"ASUSTek COMPUTER INC VG30VQL1A MBLMDW017927"},
            {"name":"DP-1","make":"Dell Inc.","model":"DELL U2720Q","serial":"ABC123","config_name":"Dell Inc. DELL U2720Q ABC123"},
            {"name":"HDMI-A-1"}
        ]"#,
    )
    .unwrap();
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-dp2","app_id":"dp2","output":"DP-2","workspace":"DP-2:1"},
            {"id":"win-dp1","app_id":"dp1","output":"DP-1","workspace":"DP-1:1"},
            {"id":"win-hdmi","app_id":"hdmi","output":"HDMI-A-1","workspace":"HDMI-A-1:1"}
        ]"#,
        r#"[
            {"id":"DP-2:1","name":"main","index":1,"active":true,"layout":"dwindle"},
            {"id":"DP-1:1","name":"one","index":1,"active":false,"layout":"dwindle"},
            {"id":"HDMI-A-1:1","name":"tv","index":1,"active":false,"layout":"dwindle"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "the model name should select the DP-2 window through its descriptor"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 window",
        "the make name should select the DP-2 window through its descriptor"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "2 windows",
        "the array should match the descriptor on DP-2 and the connector on HDMI-A-1"
    );
    assert_eq!(
        rules.row_data(3).unwrap().match_text.as_str(),
        "1 window",
        "a display without EDID identity should still match by connector"
    );
}

/// A display that reports only some EDID fields still yields a descriptor with
/// the missing fields rendered as `Unknown`, so a make or the full descriptor
/// selects it. A display with no identity field at all stays connector-only and
/// never matches an `Unknown` descriptor.
#[test]
fn window_rule_live_match_count_uses_a_partial_edid_descriptor() {
    let app = TestApp::new(
        "rule-match-output-partial-edid",
        "[[window_rule]]\nmatch.output = \"AU Optronics\"\n\n\
         [[window_rule]]\nmatch.output = \"^AU Optronics 0x6693 Unknown$\"\n\n\
         [[window_rule]]\nmatch.output = \"^Unknown Unknown Unknown$\"\n\n\
         [[window_rule]]\nmatch.output = \"HDMI-A-1\"\n",
        RULE_WORKSPACE_SCHEMA,
    );
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[
            {"name":"DP-2","make":"AU Optronics","model":"0x6693","serial":"","config_name":"AU Optronics 0x6693 Unknown"},
            {"name":"HDMI-A-1"}
        ]"#,
    )
    .unwrap();
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-dp2","app_id":"dp2","output":"DP-2","workspace":"DP-2:1"},
            {"id":"win-hdmi","app_id":"hdmi","output":"HDMI-A-1","workspace":"HDMI-A-1:1"}
        ]"#,
        r#"[
            {"id":"DP-2:1","name":"main","index":1,"active":true,"layout":"dwindle"},
            {"id":"HDMI-A-1:1","name":"tv","index":1,"active":false,"layout":"dwindle"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 window",
        "the make alone should select the partially-identified DP-2 window"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 window",
        "the descriptor should fill the empty serial with `Unknown`"
    );
    assert_eq!(
        rules.row_data(2).unwrap().match_text.as_str(),
        "0 windows",
        "a no-identity display must not match an all-Unknown descriptor"
    );
    assert_eq!(
        rules.row_data(3).unwrap().match_text.as_str(),
        "1 window",
        "a no-identity display should still match by connector"
    );
}

/// `match.at_startup` has no Umbriel 0.1.0 data source, so a layer rule using it
/// carries a not-evaluated note; other layer rules stay unflagged.
#[test]
fn layer_rule_startup_selector_is_flagged() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "layer_rule[].match.namespace", "type": "string", "default": ""},
            {"path": "layer_rule[].match.at_startup", "type": "bool", "default": false}
        ]
    }"#;
    let app = TestApp::new(
        "layer-rule-startup-note",
        "[[layer_rule]]\nmatch.namespace = \"bar\"\n\n\
         [[layer_rule]]\nmatch.namespace = \"panel\"\nmatch.at_startup = true\n",
        schema,
    );
    std::fs::write(
        app.config.parent().unwrap().join("layers.json"),
        r#"[
            {"namespace":"bar","layer":"top","mapped":true},
            {"namespace":"panel","layer":"top","mapped":true}
        ]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);

    app.click_sidebar("Layer Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 2);
    assert_eq!(
        rules.row_data(0).unwrap().match_text.as_str(),
        "1 layer",
        "a layer rule without at_startup must not be flagged"
    );
    assert_eq!(
        rules.row_data(1).unwrap().match_text.as_str(),
        "1 layer · startup selector is not evaluated",
        "a layer rule using at_startup must name the unevaluated selector"
    );

    app.find_rule("bar").invoke_accessible_default_action();
    settle(200);
    assert!(
        !app.ui.get_rule_selected_detail().contains("not evaluated"),
        "the unflagged rule's detail gained a note: {}",
        app.ui.get_rule_selected_detail()
    );

    app.find_rule("panel").invoke_accessible_default_action();
    settle(200);
    assert!(
        app.ui
            .get_rule_selected_detail()
            .contains("startup selector is not evaluated"),
        "the flagged rule's detail lost its note: {}",
        app.ui.get_rule_selected_detail()
    );
}

/// `match.is_cast_target` and `match.at_startup` cannot be evaluated from
/// Umbriel 0.1.0 data, so the rule's match text flags them; rules without them
/// stay unflagged.
#[test]
fn window_rule_unevaluated_selectors_are_flagged() {
    let app = TestApp::new(
        "rule-match-unevaluated",
        "[[window_rule]]\nmatch.app_id = \"plain\"\n\n\
         [[window_rule]]\nmatch.app_id = \"cast\"\nmatch.is_cast_target = true\n\n\
         [[window_rule]]\nmatch.app_id = \"start\"\nmatch.at_startup = true\n\n\
         [[window_rule]]\nmatch.app_id = \"both\"\nmatch.is_cast_target = true\nmatch.at_startup = false\n",
        RULE_WORKSPACE_SCHEMA,
    );
    refresh_live_rule_state(
        &app,
        r#"[
            {"id":"win-plain","app_id":"plain","workspace":"DP-1:1"},
            {"id":"win-cast","app_id":"cast","workspace":"DP-1:1"},
            {"id":"win-start","app_id":"start","workspace":"DP-1:1"},
            {"id":"win-both","app_id":"both","workspace":"DP-1:1"}
        ]"#,
        r#"[
            {"id":"DP-1:1","name":"main","index":1,"active":true,"layout":"master"}
        ]"#,
    );

    app.click_sidebar("Window Rules");
    settle(300);
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 4);
    let texts: Vec<String> = (0..rules.row_count())
        .map(|index| rules.row_data(index).unwrap().match_text.to_string())
        .collect();
    assert_eq!(texts[0], "1 window");
    assert!(
        !texts[0].contains("not evaluated"),
        "a rule without the unevaluated selectors must not be flagged: {texts:?}"
    );
    assert_eq!(texts[1], "1 window · cast-target selector is not evaluated");
    assert_eq!(texts[2], "1 window · startup selector is not evaluated");
    assert_eq!(
        texts[3],
        "1 window · cast-target and startup selectors are not evaluated"
    );
}

#[test]
fn window_rule_draft_saves_match_and_position_as_one_rule() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].match.title", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.anchor", "type": "enum", "values": ["top_left", "center"], "default": "center"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000},
            {"path": "window_rule[].default_position.y", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let original = "[[workspace]]\nname = \"main\"\n\n[output.DP-2.layout]\nmode = \"scrolling\"\n";
    let app = TestApp::new("window-rule-format", original, schema);
    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    for (label, value) in [("Application ID", "discord"), ("Title", "optinen's Stream")] {
        let field = app.find_text_input(label);
        field.mock_single_click(slint::platform::PointerEventButton::Left);
        field.set_accessible_value(value);
        app.ui
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    }
    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    app.find_switch("Default Floating")
        .invoke_accessible_default_action();
    app.find_group_header("Default Position")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    app.find_combobox("Anchor")
        .invoke_accessible_increment_action();
    for label in ["X offset", "Y offset"] {
        let field = app.find_text_input(label);
        field.mock_single_click(slint::platform::PointerEventButton::Left);
        field.set_accessible_value("10");
        app.ui
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    }
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(text.starts_with(original));
    assert!(text.contains("match.app_id = \"discord\""));
    assert!(text.contains("match.title = \"optinen's Stream\""));
    assert!(text.contains("default_position = {"));
    assert!(!text.contains("[window_rule.match]"));
    let parsed: toml::Value = toml::from_str(&text).unwrap();
    let rules = parsed["window_rule"].as_array().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0]["match"].as_table().unwrap().len(), 2);
    assert_eq!(rules[0]["default_floating"].as_bool(), Some(true));
    assert_eq!(
        rules[0]["default_position"]["anchor"].as_str(),
        Some("top_left")
    );
    assert_eq!(rules[0]["default_position"]["x"].as_integer(), Some(10));
    assert_eq!(rules[0]["default_position"]["y"].as_integer(), Some(10));
}

#[test]
fn file_routing_page_sends_new_rules_to_an_automatic_include() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "file-route",
        "[output.DP-2.layout]\nmode = \"scrolling\"\n",
        schema,
    );
    app.click_sidebar("File Routing");
    let route = app.find_text_input("File for Window Rules");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("rules/window-rules.toml");
    app.find_button("Save route for Window Rules")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
    let sidecar = app
        .config
        .parent()
        .unwrap()
        .join(".config.toml.vespera-routes.toml");
    assert!(
        std::fs::read_to_string(sidecar)
            .unwrap()
            .contains("rules/window-rules.toml")
    );
    assert!(!app.config.parent().unwrap().join("rules").exists());
    assert!(
        !std::fs::read_to_string(&app.config)
            .unwrap()
            .contains("rules/window-rules.toml")
    );

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^discord$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
    let main = std::fs::read_to_string(&app.config).unwrap();
    assert!(main.contains("rules/window-rules.toml"));
    assert!(!main.contains("match.app_id"));
    let rule_file = app.config.parent().unwrap().join("rules/window-rules.toml");
    let rules = std::fs::read_to_string(&rule_file).unwrap();
    assert!(rules.contains("# Vespera: wrote new window_rule entry"));
    assert!(rules.contains("match.app_id = \"^discord$\""));

    app.click_sidebar("File Routing");
    app.find_button("Use default for Window Rules")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
    assert!(
        !std::fs::read_to_string(
            app.config
                .parent()
                .unwrap()
                .join(".config.toml.vespera-routes.toml")
        )
        .unwrap()
        .contains("rules/window-rules.toml")
    );
    assert_eq!(std::fs::read_to_string(&rule_file).unwrap(), rules);
    assert!(
        std::fs::read_to_string(&app.config)
            .unwrap()
            .contains("rules/window-rules.toml")
    );
}

#[test]
fn saving_an_existing_route_adds_it_to_the_main_include_immediately() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].layout.mode","type":"enum","values":["scrolling","tiled"]}]}"#;
    let original =
        "[include]\n# hand-written note\nfiles = [\n]\n\n[appearance]\ncorner_radius = 8\n";
    let app = TestApp::new("route-existing", original, schema);
    let selected = app.config.parent().unwrap().join("workspace-rules.toml");
    std::fs::write(&selected, "[[workspace]]\nname = \"main\"\n").unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    app.click_sidebar("File Routing");
    let field = app.find_text_input("File for Workspace Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("workspace-rules.toml");
    app.find_button("Save route for Workspace Rules")
        .invoke_accessible_default_action();

    assert!(app.ui.get_error_message().is_empty());
    assert!(!app.ui.get_route_dirty());
    let saved = std::fs::read_to_string(&app.config).unwrap();
    assert!(saved.contains("# hand-written note"));
    assert_eq!(
        toml::from_str::<toml::Value>(&saved).unwrap()["include"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry.as_str() == Some("workspace-rules.toml"))
            .count(),
        1
    );
    assert!(app.ui.get_raw_content().contains("workspace-rules.toml"));
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
    assert_eq!(
        std::fs::read_to_string(&selected).unwrap(),
        "[[workspace]]\nname = \"main\"\n"
    );
    app.find_button("Save route for Workspace Rules")
        .invoke_accessible_default_action();
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), saved);
}

#[test]
fn rejected_include_restores_the_main_file_and_keeps_the_route_draft() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].layout.mode","type":"enum","values":["scrolling","tiled"]}]}"#;
    let original = "[appearance]\ncorner_radius = 8\n";
    let app = TestApp::new("route-invalid-include", original, schema);
    std::fs::write(
        app.config.parent().unwrap().join("workspace-rules.toml"),
        "[[workspace]]\nname = \"main\"\n",
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    app.click_sidebar("File Routing");
    let field = app.find_text_input("File for Workspace Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("workspace-rules.toml");
    std::fs::write(
        app.config.parent().unwrap().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"invalid included rule","file":"workspace-rules.toml","line":2,"column":1}]}"#,
    )
    .unwrap();
    app.find_button("Save route for Workspace Rules")
        .invoke_accessible_default_action();
    assert!(
        app.ui
            .get_error_message()
            .contains("workspace-rules.toml:2:1")
    );
    assert!(app.ui.get_route_dirty());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    assert!(
        !app.config
            .parent()
            .unwrap()
            .join(".config.toml.vespera-routes.toml")
            .exists()
    );
}

#[test]
fn saving_a_route_does_not_duplicate_an_existing_optional_include() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string","default":""}]}"#;
    let original = "[include.optional]\nfiles = [\"workspace-rules.toml\"]\n";
    let app = TestApp::new("route-optional", original, schema);
    std::fs::write(
        app.config.parent().unwrap().join("workspace-rules.toml"),
        "[[workspace]]\nname = \"main\"\n",
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("File Routing");
    let field = app.find_text_input("File for Workspace Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("workspace-rules.toml");
    app.find_button("Save route for Workspace Rules")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

const MAIN_ROUTE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
        {"path": "window_rule[].match.is_scratchpad", "type": "bool"},
        {"path": "window_rule[].border_color_focused", "type": "color"},
        {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "stacking"], "default": "scrolling"}
    ]
}"#;

const MAIN_ROUTE_CONFIG: &str = "\
[include]
files = [\"window-rules.toml\"]

[include.optional]
files = [\"noctalia.toml\"]
";

const MAIN_ROUTE_CONFIG_NO_OPTIONAL: &str = "\
[include]
files = [\"window-rules.toml\"]
";

const MAIN_ROUTE_WINDOW_RULES: &str = "[[window_rule]]\nmatch.app_id = \"kitty\"\n";

const MAIN_ROUTE_NOCTALIA: &str = "\
[[window_rule]]
match.is_scratchpad = true
border_color_focused = \"#ff0000ff\"
";

const MAIN_ROUTE_SIDECAR: &str = ".config.toml.vespera-routes.toml";

fn main_route_app(name: &str, route: Option<&str>, optional_noctalia: bool) -> TestApp {
    let sidecar = route.map(|route| format!("[routes]\nwindow_rule = \"{route}\"\n"));
    let mut files: Vec<(&str, &str)> = vec![("window-rules.toml", MAIN_ROUTE_WINDOW_RULES)];
    if optional_noctalia {
        files.push(("noctalia.toml", MAIN_ROUTE_NOCTALIA));
    }
    if let Some(sidecar) = sidecar.as_deref() {
        files.push((MAIN_ROUTE_SIDECAR, sidecar));
    }
    TestApp::with_files(
        name,
        if optional_noctalia {
            MAIN_ROUTE_CONFIG
        } else {
            MAIN_ROUTE_CONFIG_NO_OPTIONAL
        },
        MAIN_ROUTE_SCHEMA,
        &files,
    )
}

fn file_route_row(app: &TestApp, label: &str) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "FileRouteRow")
        .find(|row| {
            row.query_descendants()
                .match_accessible_role(AccessibleRole::Text)
                .match_accessible_label(label)
                .find_first()
                .is_some()
        })
        .unwrap_or_else(|| panic!("route row {label:?} not found"))
}

/// The Appearance row's path field and its three always-present actions share
/// one enabled state; the hint, the routing error line, and the external-change
/// banner explain the different reasons the row can be disabled.
fn assert_route_controls(app: &TestApp, enabled: bool) {
    assert_eq!(
        app.find_text_input("File for Appearance")
            .accessible_enabled(),
        Some(enabled),
        "the route path enabled state should be {enabled}"
    );
    for label in [
        "Browse file for Appearance",
        "Save route for Appearance",
        "Use default for Appearance",
    ] {
        assert_eq!(
            app.find_button(label).accessible_enabled(),
            Some(enabled),
            "route action {label:?} enabled state should be {enabled}"
        );
    }
}

const ROUTE_HINT_PENDING: &str = "Save or discard pending changes to change file routes.";
const ROUTE_HINT_ROUTE: &str =
    "Discard route edits, then save or discard pending changes to change file routes.";
const ROUTE_HINT_RAW: &str = "Save or discard the raw TOML edits to change file routes.";
const ROUTE_HINT_ROUTE_RAW: &str =
    "Discard route edits, then save or discard the raw TOML edits to change file routes.";

fn assert_route_hint(app: &TestApp, text: &str) {
    for candidate in [
        ROUTE_HINT_PENDING,
        ROUTE_HINT_ROUTE,
        ROUTE_HINT_RAW,
        ROUTE_HINT_ROUTE_RAW,
    ] {
        assert_eq!(
            find_accessible_text(app, candidate).is_some(),
            candidate == text,
            "route hint {candidate:?} should be {}",
            if candidate == text {
                "present"
            } else {
                "absent"
            }
        );
    }
}

fn assert_no_route_hint(app: &TestApp) {
    for text in [
        ROUTE_HINT_PENDING,
        ROUTE_HINT_ROUTE,
        ROUTE_HINT_RAW,
        ROUTE_HINT_ROUTE_RAW,
    ] {
        assert!(
            find_accessible_text(app, text).is_none(),
            "unexpected route hint {text:?}"
        );
    }
}

fn assert_route_row_inside_page(app: &TestApp) {
    let row = file_route_row(app, "Window Rules");
    let row_position = row.absolute_position();
    let row_size = row.size();
    let (window_width, _) = logical_window_size(app);
    let shell = route_page_shell(app);
    let shell_position = shell.absolute_position();
    let shell_size = shell.size();
    assert!(
        row_position.x >= shell_position.x - 1.0
            && row_position.x + row_size.width <= shell_position.x + shell_size.width + 1.0,
        "the route row overflows the page: {}..{} in {}..{}",
        row_position.x,
        row_position.x + row_size.width,
        shell_position.x,
        shell_position.x + shell_size.width
    );
    assert!(
        row_position.x >= 0.0 && row_position.x + row_size.width <= window_width + 0.5,
        "the route row overflows the {window_width} px window: {}..{}",
        row_position.x,
        row_position.x + row_size.width
    );
}

#[test]
fn file_routing_warns_that_later_noctalia_rules_win() {
    let app = main_route_app("route-main-notice", Some("window-rules.toml"), true);
    app.click_sidebar("File Routing");
    settle(250);

    let routes = app.ui.get_routes();
    let window_route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route");
    assert_eq!(window_route.destination.as_str(), "window-rules.toml");
    assert!(!window_route.is_main);
    assert!(window_route.notice.contains("noctalia.toml"));
    assert!(
        window_route.notice.contains("ordered before"),
        "the notice must explain the rule order: {:?}",
        window_route.notice
    );
    assert!(
        window_route.notice.contains("same keys"),
        "the notice must say later rules win for the same keys: {:?}",
        window_route.notice
    );
    assert!(
        window_route.notice.to_lowercase().contains("win"),
        "the notice must say later rules win: {:?}",
        window_route.notice
    );
    assert!(
        !window_route.notice.contains("use the main config"),
        "the old imperative wording must be gone: {:?}",
        window_route.notice
    );
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_some()
    );

    let workspace_route = routes
        .iter()
        .find(|route| route.section.as_str() == "workspace")
        .expect("Workspace Rules route");
    assert!(workspace_route.notice.is_empty());
    assert!(!workspace_route.is_main);
    assert!(
        app.find_button_opt("Use main config for Workspace Rules")
            .is_none()
    );
    assert!(find_accessible_text(&app, "Main config").is_none());

    set_window_size(&app, 1180, 780);
    assert_route_row_inside_page(&app);
    set_window_size(&app, 920, 600);
    assert_route_row_inside_page(&app);
}

#[test]
fn use_main_config_routes_window_rules_to_the_main_file() {
    let app = main_route_app("route-main-use", Some("window-rules.toml"), true);
    let original = std::fs::read_to_string(&app.config).unwrap();

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    app.click_sidebar("File Routing");
    settle(250);
    let use_main = app.find_button("Use main config for Window Rules");
    assert_eq!(
        use_main.accessible_enabled(),
        Some(false),
        "route actions stay disabled while a rule draft is pending"
    );
    assert_eq!(
        app.find_text_input("File for Window Rules")
            .accessible_enabled(),
        Some(false),
        "the route path stays read-only while a rule draft is pending"
    );
    assert_eq!(
        app.find_button("Browse file for Window Rules")
            .accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        app.find_button("Save route for Window Rules")
            .accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        app.find_button("Use default for Window Rules")
            .accessible_enabled(),
        Some(false)
    );
    assert_route_hint(&app, ROUTE_HINT_PENDING);

    // A disabled route control is inert through the accessibility tree too.
    use_main.invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_error_message().is_empty());
    assert!(!app.ui.get_route_dirty());
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route");
    assert_eq!(route.destination.as_str(), "window-rules.toml");
    assert!(!route.is_main);

    // The UI gate now keeps users out of this branch, so call the callback
    // directly to pin that the backend still refuses pending edits.
    app.ui
        .invoke_set_route("window_rule".into(), "config.toml".into());
    settle(250);
    assert!(
        app.ui
            .get_error_message()
            .contains("Save or discard pending changes before changing file routes."),
        "the backend pending-edit guard is missing: {:?}",
        app.ui.get_error_message()
    );
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route");
    assert_eq!(route.destination.as_str(), "window-rules.toml");
    assert!(!route.is_main);
    assert!(!app.ui.get_route_dirty());

    app.find_button("Discard")
        .invoke_accessible_default_action();
    settle(250);
    assert!(!app.ui.get_dirty(), "Discard did not clear the rule draft");
    assert_eq!(
        app.find_button("Use main config for Window Rules")
            .accessible_enabled(),
        Some(true),
        "discarding the rule draft should re-enable the route actions"
    );
    assert_no_route_hint(&app);

    let field = app.find_text_input("File for Window Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("config.toml");
    assert!(app.ui.get_route_dirty());
    // Route drafts update the dirty flag immediately but the row model is only
    // rebuilt on the next render.
    app.click_sidebar("File Routing");
    settle(250);
    let routes = app.ui.get_routes();
    let draft = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route draft");
    assert_eq!(draft.destination.as_str(), "config.toml");
    assert!(!draft.is_main);
    assert!(find_accessible_text(&app, "Main config").is_none());

    app.find_button("Discard route edits")
        .invoke_accessible_default_action();
    settle(250);
    app.find_button("Use main config for Window Rules")
        .invoke_accessible_default_action();
    settle(250);

    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules main route");
    assert_eq!(route.destination.as_str(), "config.toml");
    assert!(route.is_main);
    assert!(route.notice.is_empty());
    assert_eq!(
        app.find_text_input("File for Window Rules")
            .accessible_value()
            .as_deref(),
        Some("config.toml")
    );
    assert!(find_accessible_text(&app, "Main config").is_some());
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_none()
    );
    assert!(find_accessible_text_containing(&app, "same keys").is_none());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    let parsed: toml::Value = toml::from_str(&original).unwrap();
    assert_eq!(
        parsed["include"]["files"].as_array().unwrap(),
        &[toml::Value::String("window-rules.toml".to_string())]
    );
    assert_eq!(
        parsed["include"]["optional"]["files"].as_array().unwrap(),
        &[toml::Value::String("noctalia.toml".to_string())]
    );
    let sidecar =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();
    assert!(sidecar.contains("window_rule = \"config.toml\""));
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
}

/// With a pending field edit the route row is disabled and the combined hint
/// names a reachable action in its prescribed order: discard the route edits,
/// then save or discard pending changes. This journey discards the field edit
/// first, which leaves the draft alive, enabled, and savable.
#[test]
fn file_route_controls_disable_for_a_pending_field_edit() {
    let app = TestApp::new(
        "route-gate-field",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("File Routing");
    settle(300);
    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("sections/appearance.toml");
    settle(250);
    assert!(app.ui.get_route_dirty(), "the route draft was not pending");
    assert!(!app.ui.get_dirty());
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);

    app.click_sidebar("Appearance");
    settle(250);
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(200);
    assert!(app.ui.get_dirty(), "the field edit was not pending");

    app.click_sidebar("File Routing");
    settle(300);
    assert!(
        app.ui.get_route_dirty(),
        "route draft lost after the field edit"
    );
    assert_route_controls(&app, false);
    // `route_dirty` ranks above `dirty`, so the kept draft selects the
    // combined hint rather than the plain pending-changes text.
    assert_route_hint(&app, ROUTE_HINT_ROUTE);

    // Disabled route actions are inert through the accessibility tree too.
    app.find_button("Save route for Appearance")
        .invoke_accessible_default_action();
    app.find_button("Use default for Appearance")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_error_message().is_empty());
    assert!(
        app.ui.get_route_dirty(),
        "a disabled route action saved or discarded the draft"
    );
    assert_eq!(
        app.ui
            .get_routes()
            .iter()
            .find(|route| route.section.as_str() == "appearance")
            .expect("Appearance route draft")
            .destination
            .as_str(),
        "sections/appearance.toml",
        "a disabled route action changed the draft"
    );

    app.find_button("Discard")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_dirty());
    assert!(
        app.ui.get_route_dirty(),
        "discarding the field edit also discarded the route draft"
    );
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);

    // The surviving draft is still savable, so the exclusion of `route_dirty`
    // from the gate keeps drafts usable.
    app.find_button("Save route for Appearance")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_error_message().is_empty());
    assert!(!app.ui.get_route_dirty());
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);
}

/// A dirty raw buffer gates the route rows like a pending field edit does.
#[test]
fn file_route_controls_disable_for_a_dirty_raw_buffer() {
    let app = TestApp::new(
        "route-gate-raw",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(250);
    app.find_editor("Raw TOML")
        .set_accessible_value("[appearance]\nrounded_corners = true\n");
    settle(200);
    assert!(app.ui.get_raw_dirty());

    app.click_sidebar("File Routing");
    settle(300);
    assert_route_controls(&app, false);
    assert_route_hint(&app, ROUTE_HINT_RAW);

    // The UI gate hides the backend guard, so call the callback directly to
    // pin that `set_route` still refuses while the raw buffer is dirty.
    app.ui
        .invoke_set_route("appearance".into(), "config.toml".into());
    settle(250);
    assert!(
        app.ui
            .get_error_message()
            .contains("Save or discard pending changes before changing file routes."),
        "the backend dirty-raw guard is missing: {:?}",
        app.ui.get_error_message()
    );
    assert!(
        app.ui
            .get_routes()
            .iter()
            .find(|route| route.section.as_str() == "appearance")
            .expect("Appearance route")
            .destination
            .is_empty(),
        "the backend guard changed the Appearance route"
    );
    assert!(!app.ui.get_route_dirty());

    app.show_section("raw");
    settle(250);
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(250);
    assert!(!app.ui.get_raw_dirty());
    assert!(
        app.ui.get_error_message().is_empty(),
        "Reload did not clear the guard error"
    );

    app.click_sidebar("File Routing");
    settle(300);
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);
}

/// A kept route draft plus a dirty raw buffer show the combined hint. Once the
/// raw buffer is clean again the draft alone keeps the rows usable.
#[test]
fn route_and_raw_drafts_show_the_combined_hint() {
    let app = TestApp::new(
        "route-gate-route-raw",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("File Routing");
    settle(300);
    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("sections/appearance.toml");
    settle(250);
    assert!(app.ui.get_route_dirty(), "the route draft was not pending");

    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(200);
    app.show_section("raw");
    settle(250);
    app.find_editor("Raw TOML")
        .set_accessible_value("[appearance]\nrounded_corners = true\n");
    settle(200);
    assert!(app.ui.get_raw_dirty());
    assert!(
        app.ui.get_route_dirty(),
        "opening Raw TOML dropped the route draft"
    );

    app.click_sidebar("File Routing");
    settle(300);
    assert_route_controls(&app, false);
    assert_route_hint(&app, ROUTE_HINT_ROUTE_RAW);

    app.show_section("raw");
    settle(250);
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(250);
    assert!(!app.ui.get_raw_dirty());
    assert!(app.ui.get_route_dirty(), "Reload dropped the route draft");

    app.click_sidebar("File Routing");
    settle(300);
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);
}

/// A route draft alone keeps the row usable so the draft can be saved or
/// discarded, and it never shows the pending-edit hint.
#[test]
fn route_draft_keeps_route_controls_enabled_without_the_hint() {
    let app = TestApp::new(
        "route-gate-draft",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("File Routing");
    settle(300);

    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("sections/appearance.toml");
    settle(250);
    assert!(app.ui.get_route_dirty());
    assert!(!app.ui.get_dirty());
    assert!(
        app.find_button_opt("Discard route edits").is_some(),
        "the route draft should be discardable"
    );
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);

    app.find_button("Save route for Appearance")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_error_message().is_empty());
    assert!(!app.ui.get_route_dirty());
    assert_route_controls(&app, true);
    assert_no_route_hint(&app);
}

/// A routing sidecar that fails to parse leaves the rows disabled and shows the
/// routing error line instead of the pending-edit hint.
#[test]
fn file_route_controls_disable_when_the_routing_load_fails() {
    let app = TestApp::new(
        "route-load-error",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    set_window_size(&app, 920, 600);
    std::fs::write(
        app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR),
        "[routes\n",
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(300);
    let routing_error = app.ui.get_routing_error();
    assert!(
        !routing_error.is_empty(),
        "the routing sidecar error was not reported"
    );
    assert!(app.ui.get_external_change_message().is_empty());

    app.click_sidebar("File Routing");
    settle(300);
    assert!(
        find_accessible_text(&app, routing_error.as_str()).is_some(),
        "the routing error line is not rendered"
    );
    assert_route_controls(&app, false);
    assert_no_route_hint(&app);

    // A routing error suppresses the hint even while a field edit is pending:
    // this is the only state where `routing_error` and `dirty` coexist.
    app.click_sidebar("Appearance");
    settle(250);
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(200);
    assert!(app.ui.get_dirty(), "the field edit was not pending");

    app.click_sidebar("File Routing");
    settle(300);
    assert!(
        !app.ui.get_routing_error().is_empty(),
        "the routing error did not survive the field edit"
    );
    assert_route_controls(&app, false);
    assert_no_route_hint(&app);
}

#[test]
fn new_window_rule_saves_into_the_main_config_after_noctalia() {
    let app = main_route_app("route-main-add", Some("config.toml"), true);
    let original_main = std::fs::read_to_string(&app.config).unwrap();
    let original_rules =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    let original_noctalia =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^new$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(app.ui.get_error_message().is_empty());
    assert!(
        !app.ui
            .get_error_message()
            .contains("Could not make that change")
    );
    let main = std::fs::read_to_string(&app.config).unwrap();
    let parsed: toml::Value = toml::from_str(&main).unwrap();
    assert_eq!(
        parsed["include"]["files"].as_array().unwrap(),
        &[toml::Value::String("window-rules.toml".to_string())]
    );
    assert_eq!(
        parsed["include"]["optional"]["files"].as_array().unwrap(),
        &[toml::Value::String("noctalia.toml".to_string())]
    );
    assert!(!main.contains("config.toml\""));
    assert!(main.contains("match.app_id = \"^new$\""));
    assert!(
        main.find("[[window_rule]]").unwrap() > main.find("[include.optional]").unwrap(),
        "the new rule should be appended after the include section"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap(),
        original_rules
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        original_noctalia
    );
    assert_ne!(main, original_main);

    app.click_sidebar("Window Rules");
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 3);
    assert_eq!(rules.row_data(2).unwrap().title.as_str(), "^new$");
}

#[test]
fn add_rule_with_unsafe_route_saves_with_a_rule_order_warning() {
    let app = main_route_app("route-add-order-warning", Some("window-rules.toml"), true);
    let main_before = std::fs::read_to_string(&app.config).unwrap();
    let rules_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    let noctalia_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^new$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        app.ui.get_error_message().is_empty(),
        "a rule routed before a later rule must save, not show the error banner: {:?}",
        app.ui.get_error_message()
    );
    let status = app.ui.get_status_left().to_string();
    assert!(
        status.starts_with("Saved"),
        "the status line must report the save: {status:?}"
    );
    assert!(status.contains("noctalia.toml"), "{status:?}");
    assert!(status.contains("window-rules.toml"), "{status:?}");
    assert!(
        status.contains("override"),
        "the status line must warn that later rules override the routed ones: {status:?}"
    );
    assert!(
        status.contains("same keys"),
        "the status line must limit the warning to the same keys: {status:?}"
    );

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        main_before,
        "the main config must stay byte-identical"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        noctalia_before,
        "the later rule file must stay byte-identical"
    );
    let rules_after =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    assert_ne!(
        rules_after, rules_before,
        "the routed file must gain the new rule"
    );
    assert!(
        rules_after.contains("match.app_id = \"kitty\""),
        "{rules_after}"
    );
    let rules: toml::Value = toml::from_str(&rules_after).unwrap();
    let added = rules["window_rule"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rule| rule["match"]["app_id"].as_str() == Some("^new$"))
        .unwrap_or_else(|| panic!("the routed file must gain the new rule: {rules_after}"));
    assert!(added.is_table(), "{rules_after}");
    let sidecar =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();
    assert!(
        sidecar.contains("window_rule = \"window-rules.toml\""),
        "the route must be unchanged: {sidecar}"
    );
}

#[test]
fn add_rule_with_unsafe_route_reports_the_note_with_a_validation_warning() {
    let app = main_route_app(
        "route-add-order-warning-mixed",
        Some("window-rules.toml"),
        true,
    );
    std::fs::write(
        app.fixture_dir().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"warning","message":"include not found: later.toml"}]}"#,
    )
    .unwrap();

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^mixed$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        app.ui.get_error_message().is_empty(),
        "a warning-only validation plus a rule-order note is a success: {:?}",
        app.ui.get_error_message()
    );
    let status = app.ui.get_status_left().to_string();
    assert!(
        status.contains("1 warning"),
        "the status line must keep the validation warning count: {status:?}"
    );
    assert!(status.contains("noctalia.toml"), "{status:?}");
    assert!(
        status.contains("override"),
        "the status line must keep the rule-order note: {status:?}"
    );
    assert!(
        status.contains("same keys"),
        "the status line must keep the rule-order note: {status:?}"
    );
}

#[test]
fn main_config_route_clear_restores_the_old_destination() {
    let app = main_route_app("route-main-clear", Some("config.toml"), true);
    app.click_sidebar("File Routing");
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules main route");
    assert!(route.is_main);

    app.find_button("Use default for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("cleared Window Rules route");
    assert!(route.destination.is_empty());
    assert!(!route.is_main);
    assert!(route.notice.is_empty());
    assert!(find_accessible_text(&app, "Main config").is_none());
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_none()
    );
    let sidecar =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();
    assert!(!sidecar.contains("window_rule"));

    let field = app.find_text_input("File for Window Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("window-rules.toml");
    app.find_button("Save route for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules non-main route");
    assert_eq!(route.destination.as_str(), "window-rules.toml");
    assert!(!route.is_main);
    assert!(route.notice.contains("noctalia.toml"), "{:?}", route.notice);
    assert!(
        route.notice.contains("ordered before"),
        "the notice must explain the rule order: {:?}",
        route.notice
    );
    assert!(
        route.notice.contains("same keys"),
        "the notice must say later rules win for the same keys: {:?}",
        route.notice
    );
    assert!(
        route.notice.to_lowercase().contains("win"),
        "the notice must say later rules win: {:?}",
        route.notice
    );
    assert!(
        !route.notice.contains("use the main config"),
        "the old imperative wording must be gone: {:?}",
        route.notice
    );
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_some()
    );

    let main_before = std::fs::read_to_string(&app.config).unwrap();
    let rules_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    let noctalia_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();
    let sidecar_before =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();
    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    assert!(
        app.ui.get_error_message().is_empty(),
        "a rule routed before a later rule must save with a warning, not refuse: {:?}",
        app.ui.get_error_message()
    );
    let status = app.ui.get_status_left().to_string();
    assert!(status.contains("noctalia.toml"), "{status:?}");
    assert!(
        status.contains("override"),
        "the status line must warn that later rules override the routed ones: {status:?}"
    );
    assert!(
        status.contains("same keys"),
        "the status line must limit the warning to the same keys: {status:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        main_before,
        "the main config must stay byte-identical"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        noctalia_before,
        "the later rule file must stay byte-identical"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap(),
        sidecar_before,
        "the route sidecar must stay unchanged"
    );
    let rules_after =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    assert_ne!(
        rules_after, rules_before,
        "the routed file must gain the new rule"
    );
    let rules: toml::Value = toml::from_str(&rules_after).unwrap();
    assert_eq!(
        rules["window_rule"].as_array().unwrap().len(),
        2,
        "the routed file must keep its rule and gain the new one: {rules_after}"
    );
}

#[test]
fn non_main_route_before_a_later_rule_saves_with_a_rule_order_warning() {
    let app = main_route_app("route-later-warn", Some("window-rules.toml"), true);
    let main_before = std::fs::read_to_string(&app.config).unwrap();
    let rules_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    let noctalia_before =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();
    let sidecar_before =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        app.ui.get_error_message().is_empty(),
        "a rule routed before a later rule must save with a warning, not show the error banner: {:?}",
        app.ui.get_error_message()
    );
    let status = app.ui.get_status_left().to_string();
    assert!(status.contains("noctalia.toml"), "{status:?}");
    assert!(status.contains("window-rules.toml"), "{status:?}");
    assert!(
        status.contains("override"),
        "the status line must warn that later rules override the routed ones: {status:?}"
    );
    assert!(
        status.contains("same keys"),
        "the status line must limit the warning to the same keys: {status:?}"
    );

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        main_before,
        "the main config must stay byte-identical"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        noctalia_before,
        "the later rule file must stay byte-identical"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap(),
        sidecar_before,
        "the route sidecar must stay unchanged"
    );
    let rules_after =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    assert_ne!(
        rules_after, rules_before,
        "the routed file must gain the new rule"
    );
}

#[test]
fn main_config_route_survives_refresh_and_a_successful_save_clears_history() {
    let app = main_route_app("route-main-refresh", Some("config.toml"), true);
    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^saved$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_error_message().is_empty());
    assert!(
        !app.ui.get_can_undo(),
        "a successful save clears the edit history"
    );

    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules main route after refresh");
    assert!(route.is_main);
    assert_eq!(route.destination.as_str(), "config.toml");
    let main = std::fs::read_to_string(&app.config).unwrap();
    assert!(main.contains("match.app_id = \"^saved$\""));
    let sidecar =
        std::fs::read_to_string(app.config.parent().unwrap().join(MAIN_ROUTE_SIDECAR)).unwrap();
    assert!(sidecar.contains("window_rule = \"config.toml\""));
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 3);
    assert_eq!(rules.row_data(2).unwrap().title.as_str(), "^saved$");
}

#[test]
fn main_config_route_has_no_notice_when_no_later_rule_exists() {
    let app = main_route_app("route-no-later", Some("window-rules.toml"), false);
    let original = std::fs::read_to_string(&app.config).unwrap();
    app.click_sidebar("File Routing");
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route");
    assert!(route.notice.is_empty());
    assert!(!route.is_main);
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_none()
    );

    let field = app.find_text_input("File for Window Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("config.toml");
    app.find_button("Save route for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules main route");
    assert!(route.is_main);
    assert_eq!(route.destination.as_str(), "config.toml");
    assert!(find_accessible_text(&app, "Main config").is_some());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

#[test]
fn clearing_the_route_adds_new_window_rules_to_the_main_config() {
    let app = main_route_app("route-clear-fallback", Some("window-rules.toml"), true);
    let original_rules =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    let original_noctalia =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();

    app.click_sidebar("File Routing");
    settle(250);
    app.find_button("Use default for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("cleared Window Rules route");
    assert!(route.destination.is_empty());
    assert!(route.notice.is_empty());

    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^fallback$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(app.ui.get_error_message().is_empty());
    let main = std::fs::read_to_string(&app.config).unwrap();
    let parsed: toml::Value = toml::from_str(&main).unwrap();
    assert_eq!(
        parsed["include"]["files"].as_array().unwrap(),
        &[toml::Value::String("window-rules.toml".to_string())]
    );
    assert_eq!(
        parsed["include"]["optional"]["files"].as_array().unwrap(),
        &[toml::Value::String("noctalia.toml".to_string())]
    );
    assert!(main.contains("match.app_id = \"^fallback$\""));
    assert!(
        main.find("[[window_rule]]").unwrap() > main.find("[include.optional]").unwrap(),
        "the new rule should be appended to the main config after the includes"
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap(),
        original_rules
    );
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        original_noctalia
    );
    app.click_sidebar("Window Rules");
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 3);
    assert_eq!(rules.row_data(2).unwrap().title.as_str(), "^fallback$");
}

#[test]
fn drafting_a_non_main_destination_from_a_main_route_shows_the_notice() {
    let app = main_route_app("route-main-draft", Some("config.toml"), true);
    app.click_sidebar("File Routing");
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules main route");
    assert!(route.is_main);
    assert!(find_accessible_text(&app, "Main config").is_some());

    let field = app.find_text_input("File for Window Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("window-rules.toml");
    assert!(app.ui.get_route_dirty());
    // Drafts update the dirty flag immediately but rebuild the row model on render.
    app.click_sidebar("File Routing");
    settle(250);

    let routes = app.ui.get_routes();
    let draft = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("Window Rules route draft");
    assert_eq!(draft.destination.as_str(), "window-rules.toml");
    assert!(draft.is_main, "the persisted route is still main");
    assert!(
        draft.notice.contains("ordered before"),
        "the draft notice must explain the rule order: {:?}",
        draft.notice
    );
    assert!(
        draft.notice.contains("same keys"),
        "the draft notice must say later rules win for the same keys: {:?}",
        draft.notice
    );
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_some()
    );
    assert!(find_accessible_text(&app, "Main config").is_some());

    app.find_button("Save route for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let committed = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("committed non-main route");
    assert_eq!(committed.destination.as_str(), "window-rules.toml");
    assert!(!committed.is_main);
    assert!(
        committed.notice.contains("ordered before"),
        "the committed notice must explain the rule order: {:?}",
        committed.notice
    );
    assert!(
        committed.notice.contains("same keys"),
        "the committed notice must say later rules win for the same keys: {:?}",
        committed.notice
    );
    assert!(find_accessible_text(&app, "Main config").is_none());

    app.find_button("Use main config for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let restored = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("restored main route");
    assert!(restored.is_main);
    assert_eq!(restored.destination.as_str(), "config.toml");
    assert!(restored.notice.is_empty());
    assert!(find_accessible_text(&app, "Main config").is_some());
}

#[test]
fn main_badge_and_notice_row_fit_at_minimum_window() {
    let app = main_route_app("route-main-badge-notice", Some("config.toml"), true);
    app.click_sidebar("File Routing");
    settle(250);

    let mut base_heights = Vec::new();
    for (width, height) in [(920, 600), (1180, 780)] {
        set_window_size(&app, width, height);
        base_heights.push(file_route_row(&app, "Window Rules").size().height);
    }

    let field = app.find_text_input("File for Window Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("window-rules.toml");
    assert!(app.ui.get_route_dirty());
    // Route drafts rebuild the row model on render, not on the dirty flag.
    app.click_sidebar("File Routing");
    settle(250);

    for (index, (width, height)) in [(920, 600), (1180, 780)].into_iter().enumerate() {
        set_window_size(&app, width, height);
        let row = file_route_row(&app, "Window Rules");
        let row_position = row.absolute_position();
        let row_size = row.size();
        assert!(
            row_size.height > base_heights[index],
            "the notice row did not grow at {width}x{height}: {} <= {}",
            row_size.height,
            base_heights[index]
        );

        let label = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("Window Rules")
            .find_first()
            .expect("Window Rules label");
        let badge = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("Main config")
            .find_first()
            .expect("Main config badge");
        let notice = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_predicate(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label.contains("ordered before"))
            })
            .find_first()
            .expect("rule-order notice");
        let use_main = app.find_button("Use main config for Window Rules");
        let field = app.find_text_input("File for Window Rules");
        let browse = app.find_button("Browse file for Window Rules");
        let save = app.find_button("Save route for Window Rules");

        assert!(label.size().width > 0.0, "row label collapsed");
        assert!(field.size().width > 0.0, "destination field collapsed");
        for (name, element) in [
            ("label", label),
            ("Main config badge", badge),
            ("notice", notice),
            ("Use main config", use_main),
            ("destination field", field),
            ("Browse", browse),
            ("Save", save),
        ] {
            let position = element.absolute_position();
            let size = element.size();
            assert!(
                position.x >= row_position.x - 1.0
                    && position.x + size.width <= row_position.x + row_size.width + 1.0,
                "{name} overflows the row horizontally at {width}x{height}: {}..{} in {}..{}",
                position.x,
                position.x + size.width,
                row_position.x,
                row_position.x + row_size.width
            );
            assert!(
                position.y >= row_position.y - 1.0
                    && position.y + size.height <= row_position.y + row_size.height + 1.0,
                "{name} overflows the row vertically at {width}x{height}: {}..{} in {}..{}",
                position.y,
                position.y + size.height,
                row_position.y,
                row_position.y + row_size.height
            );
        }
        assert!(
            row_position.x >= 0.0 && row_position.x + row_size.width <= width as f32 + 0.5,
            "the route row overflows the {width} px window"
        );
        assert_route_row_inside_page(&app);
    }

    app.find_button("Use main config for Window Rules")
        .invoke_accessible_default_action();
    settle(250);
    let routes = app.ui.get_routes();
    let route = routes
        .iter()
        .find(|route| route.section.as_str() == "window_rule")
        .expect("restored main route");
    assert!(route.is_main);
    assert_eq!(route.destination.as_str(), "config.toml");
    assert!(route.notice.is_empty());
    assert!(
        app.find_button_opt("Use main config for Window Rules")
            .is_none()
    );
    let row = file_route_row(&app, "Window Rules");
    assert!(find_accessible_text(&app, "Main config").is_some());
    assert!(
        (row.size().height - base_heights[1]).abs() <= 0.5,
        "the row did not return to the plain main layout height: {} != {}",
        row.size().height,
        base_heights[1]
    );
}

#[test]
fn main_config_route_row_fits_at_minimum_window() {
    let app = main_route_app("route-main-fit", Some("config.toml"), true);
    app.click_sidebar("File Routing");
    settle(250);

    for (width, height) in [(920, 600), (1180, 780)] {
        set_window_size(&app, width, height);
        let row = file_route_row(&app, "Window Rules");
        let row_position = row.absolute_position();
        let row_size = row.size();
        let field = app.find_text_input("File for Window Rules");
        let browse = app.find_button("Browse file for Window Rules");
        let save = app.find_button("Save route for Window Rules");
        let badge = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("Main config")
            .find_first()
            .expect("Main config badge");
        let label = row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("Window Rules")
            .find_first()
            .expect("Window Rules label");

        assert!(label.size().width > 0.0, "row label collapsed");
        assert!(field.size().width > 0.0, "destination field collapsed");
        assert!(
            field.absolute_position().x + field.size().width
                <= row_position.x + row_size.width + 1.0,
            "destination field overflows the row at {width}x{height}"
        );
        for (name, element) in [("badge", badge), ("Browse", browse), ("Save", save)] {
            let position = element.absolute_position();
            let size = element.size();
            assert!(
                position.x >= row_position.x - 1.0
                    && position.x + size.width <= row_position.x + row_size.width + 1.0,
                "{name} overflows the row at {width}x{height}: {}..{} in {}..{}",
                position.x,
                position.x + size.width,
                row_position.x,
                row_position.x + row_size.width
            );
        }
        assert!(
            row_position.x >= 0.0 && row_position.x + row_size.width <= width as f32 + 0.5,
            "the route row overflows the {width} px window"
        );
        assert_route_row_inside_page(&app);
    }
}

#[test]
fn main_route_add_survives_a_pending_rule_delete() {
    let app = main_route_app("route-main-delete-add", Some("config.toml"), true);
    let original_noctalia =
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap();

    app.click_sidebar("Window Rules");
    app.find_rule("kitty").invoke_accessible_default_action();
    settle(250);
    app.find_button("Delete").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 1);

    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    let app_id = app.find_text_input("Application ID");
    app_id.mock_single_click(slint::platform::PointerEventButton::Left);
    app_id.set_accessible_value("^added$");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(app.ui.get_error_message().is_empty());
    assert_eq!(app.ui.get_diagnostics().row_count(), 0);
    let rules_file =
        std::fs::read_to_string(app.config.parent().unwrap().join("window-rules.toml")).unwrap();
    assert!(!rules_file.contains("match.app_id = \"kitty\""));
    assert_eq!(
        std::fs::read_to_string(app.config.parent().unwrap().join("noctalia.toml")).unwrap(),
        original_noctalia
    );
    let main = std::fs::read_to_string(&app.config).unwrap();
    assert!(main.contains("match.app_id = \"^added$\""));
    let rules = app.ui.get_rules();
    assert_eq!(rules.row_count(), 2);
    assert_eq!(rules.row_data(1).unwrap().title.as_str(), "^added$");
}

#[test]
fn startup_rule_discovery_can_ignore_backup_and_load_without_moving_originals() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let original = "[include]\n# keep this note\nfiles = [\"window-rules.toml\"]\n";
    let orphan = "# a hand-written rule\n[[workspace]]\nname = \"main\"\n";
    let app = TestApp::with_files(
        "discovery-startup",
        original,
        schema,
        &[
            ("window-rules.toml", "[[window_rule]]\nblur = true\n"),
            ("rules/workspace-rules.toml", orphan),
            ("layer-rules.toml", "\n"),
            ("other.toml", "[appearance]\nblur = true\n"),
        ],
    );
    assert!(app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 2);
    // other.toml is settings-only; it is listed before the orphaned rule file.
    let other = app.ui.get_discovered_rules().row_data(0).unwrap();
    assert_eq!(other.path.as_str(), "other.toml");
    assert!(other.summary.contains("section"));
    assert_eq!(
        app.ui
            .get_discovered_rules()
            .row_data(1)
            .unwrap()
            .path
            .as_str(),
        "rules/workspace-rules.toml"
    );
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_discovery_open());
    assert!(app.ui.get_discovery_ignored());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    app.find_button("Back up ignored files")
        .invoke_accessible_default_action();
    let status = app.ui.get_status_left().to_string();
    let saved = status
        .strip_prefix("Copied rule files to ")
        .unwrap_or_else(|| panic!("backup status must name the destination: {status:?}"))
        .strip_suffix('.')
        .unwrap_or_else(|| panic!("backup status must end with a period: {status:?}"));
    assert!(!saved.is_empty(), "backup status has no path: {status:?}");
    assert_eq!(
        std::fs::read_to_string(std::path::Path::new(saved).join("rules/workspace-rules.toml"))
            .unwrap(),
        orphan
    );
    assert_eq!(
        std::fs::read_to_string(
            app.config
                .parent()
                .unwrap()
                .join("rules/workspace-rules.toml")
        )
        .unwrap(),
        orphan
    );
    app.find_button("Review rule files")
        .invoke_accessible_default_action();
    app.find_button("Load rules/workspace-rules.toml")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_discovery_open());
    assert!(!app.ui.get_discovery_ignored());
    let saved = std::fs::read_to_string(&app.config).unwrap();
    assert!(saved.contains("# keep this note"));
    assert!(saved.contains("rules/workspace-rules.toml"));
    assert!(
        app.ui
            .get_raw_content()
            .contains("rules/workspace-rules.toml")
    );
    assert_eq!(
        std::fs::read_to_string(
            app.config
                .parent()
                .unwrap()
                .join("rules/workspace-rules.toml")
        )
        .unwrap(),
        orphan
    );
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
}

#[test]
fn rejected_discovered_rule_include_rolls_back_and_stays_reviewable() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let original = "# keep\n[appearance]\ncorner_radius = 8\n";
    let app = TestApp::with_files(
        "discovery-invalid",
        original,
        schema,
        &[("workspace-rules.toml", "[[workspace]]\nname = \"main\"\n")],
    );
    std::fs::write(
        app.config.parent().unwrap().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"bad workspace","file":"workspace-rules.toml","line":2,"column":1}]}"#,
    )
    .unwrap();
    app.find_button("Load workspace-rules.toml")
        .invoke_accessible_default_action();
    assert!(app.ui.get_discovery_open());
    assert!(
        app.ui
            .get_discovery_error()
            .contains("workspace-rules.toml:2:1")
    );
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_discovery_open());
}

#[test]
fn discovered_rule_load_refuses_stale_files_and_unsaved_edits() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let original = "[include]\nfiles = []\n";
    let app = TestApp::with_files(
        "discovery-stale",
        original,
        schema,
        &[("workspace-rules.toml", "[[workspace]]\nname = \"main\"\n")],
    );
    std::fs::write(
        app.config.parent().unwrap().join("workspace-rules.toml"),
        "[[workspace]]\nname = \"changed\"\n",
    )
    .unwrap();
    app.ui
        .invoke_load_discovered_rules("workspace-rules.toml".into());
    assert!(
        app.ui
            .get_discovery_error()
            .contains("changed since discovery")
    );
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    app.click_sidebar("File Routing");
    let field = app.find_text_input("File for Workspace Rules");
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value("pending.toml");
    assert!(app.ui.get_route_dirty());
    app.find_button("Review rule files")
        .invoke_accessible_default_action();
    app.ui
        .invoke_load_discovered_rules("workspace-rules.toml".into());
    assert!(app.ui.get_discovery_error().contains("pending changes"));
    assert!(app.ui.get_route_dirty());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

#[test]
fn settings_only_discovered_file_loads_and_validates() {
    let schema = r#"{"version":"test","options":[{"path":"appearance.corner_radius","type":"int","min":0,"max":24,"default":8}]}"#;
    let original = "[include]\nfiles = []\n";
    let app = TestApp::with_files(
        "discovery-settings-only",
        original,
        schema,
        &[("other.toml", "[appearance]\ncorner_radius = 4\n")],
    );
    assert!(app.ui.get_discovery_open());
    let discovered = app.ui.get_discovered_rules();
    assert_eq!(discovered.row_count(), 1);
    let row = discovered.row_data(0).unwrap();
    assert_eq!(row.path.as_str(), "other.toml");
    assert!(row.summary.contains("section"));
    assert!(row.loadable);

    app.find_button("Load other.toml")
        .invoke_accessible_default_action();
    assert!(app.ui.get_error_message().is_empty());
    assert!(app.ui.get_discovery_error().is_empty());
    let saved = std::fs::read_to_string(&app.config).unwrap();
    assert!(saved.contains("other.toml"), "{saved}");
    let value: toml::Value = toml::from_str(&saved).unwrap();
    assert!(
        value["include"]["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry.as_str() == Some("other.toml"))
    );
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 0);
}

#[test]
fn discovery_ignore_persists_across_apps() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let original = "[include]\nfiles = []\n";
    let rules_a = "[[workspace]]\nname = \"main\"\n";
    let rules_b = "[[workspace]]\nname = \"main\"\nsmooth = true\n";
    // The three Apps below share the "discovery-persist" state directory, so
    // this journey's ignore decisions are the only ones they can read.
    let rules_file = "discovery-persist-rules.toml";
    let app = TestApp::with_persisted_ignores(
        "discovery-persist",
        original,
        schema,
        &[(rules_file, rules_a)],
    );
    assert!(app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 1);
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    assert!(app.ui.get_discovery_ignored());
    drop(app);

    // Same state manifest and same file content: nothing is listed again.
    let app = TestApp::with_persisted_ignores(
        "discovery-persist",
        original,
        schema,
        &[(rules_file, rules_a)],
    );
    assert!(!app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 0);
    drop(app);

    // Edited content no longer matches the stored hash: it is listed again.
    let app = TestApp::with_persisted_ignores(
        "discovery-persist",
        original,
        schema,
        &[(rules_file, rules_b)],
    );
    assert!(app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 1);
    assert_eq!(
        app.ui
            .get_discovered_rules()
            .row_data(0)
            .unwrap()
            .path
            .as_str(),
        rules_file
    );
}

#[test]
fn state_isolation_survives_an_unrelated_test_app() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let original = "[include]\nfiles = []\n";
    let rules = "[[workspace]]\nname = \"main\"\n";
    let rules_file = "state-isolation-rules.toml";
    let app = TestApp::with_persisted_ignores(
        "state-isolation",
        original,
        schema,
        &[(rules_file, rules)],
    );
    assert!(app.ui.get_discovery_open());
    app.find_button("Ignore for now")
        .invoke_accessible_default_action();
    assert!(app.ui.get_discovery_ignored());
    drop(app);

    // Every other journey building an App here must not clear the persisted
    // ignore state that the next App of this name will read.
    let unrelated = TestApp::new(
        "state-isolation-unrelated",
        "[appearance]\nblur = true\n",
        r#"{"version":"test","options":[]}"#,
    );
    drop(unrelated);

    let app = TestApp::with_persisted_ignores(
        "state-isolation",
        original,
        schema,
        &[(rules_file, rules)],
    );
    assert!(!app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 0);
}

#[test]
fn a_preview_journal_left_by_a_crash_is_recovered_on_the_next_start() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.rounded_corners", "type": "bool", "default": false}
        ]
    }"#;
    let state = TestApp::reserve_state("preview-journal-recovery");
    let app = TestApp::with_seeded_state(
        state,
        "[appearance]\nrounded_corners = false\n",
        schema,
        r#"{"valid":true,"diagnostics":[]}"#,
        &[],
        |state_root, _config| {
            // A forced kill leaves this behind; the next start must put the
            // compositor back rather than treat the file as stale state.
            let dir = state_root.join("vespera");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("preview-journal.json"),
                r#"{"appearance.rounded_corners":{"value":false,"had_override":false}}"#,
            )
            .unwrap();
        },
    );

    assert!(
        app.preview_calls()
            .contains("unset appearance.rounded_corners"),
        "startup must replay the leftover journal: {}",
        app.preview_calls()
    );
    assert!(
        app.ui
            .get_status_left()
            .starts_with("Recovered 1 preview override"),
        "startup must report the recovered override: {:?}",
        app.ui.get_status_left()
    );
    assert!(
        !preview_journal_path(&app).exists(),
        "a successful recovery must clear the journal"
    );
}

#[test]
fn stale_ignore_state_from_a_previous_run_is_not_read() {
    let schema = r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let rules = "[[workspace]]\nname = \"main\"\n";
    let rules_file = "stale-run-rules.toml";
    // A previous run wrote an ignore entry for this relative path. Its state
    // directory differs by process id and run nonce, so it must not be read.
    let stale = support::state_root_for_run(
        "stale-ignore",
        std::process::id().wrapping_add(1),
        0x5a17_0000_0000_0001,
    );
    std::fs::create_dir_all(stale.join("vespera")).unwrap();
    std::fs::write(
        stale.join("vespera").join("discovered.json"),
        format!(
            r#"{{"version":1,"ignored":{{"{rules_file}":"{}"}}}}"#,
            discovery_hash(rules.as_bytes())
        ),
    )
    .unwrap();

    let app = TestApp::with_persisted_ignores(
        "stale-ignore",
        "[include]\nfiles = []\n",
        schema,
        &[(rules_file, rules)],
    );
    assert!(app.ui.get_discovery_open());
    assert_eq!(app.ui.get_discovered_rules().row_count(), 1);
}

#[test]
fn stale_shared_state_roots_are_swept_but_a_fresh_one_is_kept() {
    use std::time::{Duration, SystemTime};

    // The shared roots that persist between Apps are keyed by pid and nonce, so
    // a later run can never reuse them. The suite sweeps old ones at start.
    // Resolve the real cache root under `SERIAL`, never another test's
    // temporary `HOME`.
    let base = support::real_test_root()
        .parent()
        .expect("the fixture root sits under the cache root")
        .join(format!("vespera-ui-sweep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let stale = base.join("stale-run");
    let fresh = base.join("fresh-run");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::create_dir_all(&fresh).unwrap();
    let two_days_ago = SystemTime::now() - Duration::from_secs(2 * 24 * 60 * 60);
    std::fs::File::open(&stale)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(two_days_ago))
        .unwrap();

    support::sweep_stale_state_roots(&base, Duration::from_secs(24 * 60 * 60), SystemTime::now());

    assert!(
        !stale.exists(),
        "a shared state root left by an older run must be swept"
    );
    assert!(
        fresh.exists(),
        "a fresh shared state root, including another run's, must be kept"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// The FNV-1a hash of a file's text, as the discovery ignore manifest stores it.
fn discovery_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[test]
fn comment_only_empty_and_hidden_files_are_not_discovered() {
    let schema = r#"{"version":"test","options":[]}"#;
    let app = TestApp::with_files(
        "discovery-skipped",
        "[include]\nfiles = []\n",
        schema,
        &[
            ("comments.toml", "# a comment\n\n   # indented comment\n"),
            ("empty.toml", ""),
            ("whitespace.toml", "   \n\t\n"),
            (".hidden.toml", "blur = true\n"),
        ],
    );
    assert_eq!(app.ui.get_discovered_rules().row_count(), 0);
    assert!(!app.ui.get_discovery_open());
}

#[test]
fn file_routing_controls_fit_the_minimum_window() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string"}
        ]
    }"#;
    let app = TestApp::new(
        "file-route-width",
        "[general]\nmod_key = \"Super\"\n",
        schema,
    );
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    app.click_sidebar("File Routing");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    let field = app.find_text_input("File for Window Rules");
    assert!(field.size().width >= 120.0);
    assert!(field.absolute_position().x + field.size().width <= 920.0);
    let button = app.find_button("Use default for Window Rules");
    assert!(button.absolute_position().x + button.size().width <= 920.0);
    let browse = app.find_button("Browse file for Window Rules");
    assert!(browse.absolute_position().x + browse.size().width <= 920.0);
}

const WORKSPACE_RULE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "window_rule[].default_workspace", "type": "int_or_string", "min": 1, "max": 64}
    ]
}"#;

#[test]
fn window_rule_default_workspace_edits_as_position_or_name() {
    let app = TestApp::new(
        "rule-workspace",
        "[[window_rule]]\ndefault_workspace = 2\n",
        WORKSPACE_RULE_SCHEMA,
    );
    app.click_sidebar("Window Rules");
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let workspace = app.find_text_input("Default workspace");
    workspace.mock_single_click(slint::platform::PointerEventButton::Left);
    workspace.set_accessible_value("3");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("window_rule")
            .and_then(|rules| rules.get(0))
            .and_then(|rule| rule.get("default_workspace"))
            .and_then(toml::Value::as_integer),
        Some(3)
    );

    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    let workspace = app.find_text_input("Default workspace");
    workspace.mock_single_click(slint::platform::PointerEventButton::Left);
    workspace.set_accessible_value("web");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("window_rule")
            .and_then(|rules| rules.get(0))
            .and_then(|rule| rule.get("default_workspace"))
            .and_then(toml::Value::as_str),
        Some("web")
    );
}

const KEYBIND_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "keybinds.<name>", "type": "string", "default": ""},
        {"path": "general.mod_key", "type": "enum", "values": ["Super", "Alt"], "default": "Super"}
    ]
}"#;

const KEYBIND_DETAIL_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "keybinds.<name>", "type": "string_or_table", "default": ""},
        {"path": "keybinds.<name>.action", "type": "string", "default": ""},
        {"path": "keybinds.<name>.repeat", "type": "bool", "default": false},
        {"path": "keybinds.<name>.cooldown_ms", "type": "int", "min": 0, "max": 10000, "default": 0},
        {"path": "general.mod_key", "type": "enum", "values": ["Super", "Alt"], "default": "Super"}
    ]
}"#;

const KEYBIND_DETAIL_CONFIG: &str = "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Return\" = \"spawn kitty\"\n\"Super+Q\" = \"close-window\"\n";

/// The submap is the `submap[name],` chord prefix; the table `submap` field is
/// a transition and is deliberately left as `reset` so a journey would catch a
/// regression that reads the layer from it.
const KEYBIND_SEARCH_CONFIG: &str = "[general]\nmod_key = \"Super\"\n\n[include]\nfiles = [\"extra-keys.toml\"]\n\n[keybinds]\n\"Mod+Shift+Q\" = \"spawn kitty\"\n\"Super+X\" = \"close-window\"\n\n[keybinds.\"submap[resize],Super+R\"]\naction = \"focus-next\"\nsubmap = \"reset\"\n";

const KEYBIND_SEARCH_INCLUDE: &str = "[keybinds]\n\"Super+E\" = \"spawn editor\"\n";

const KEYBIND_ONE_CONFIG: &str =
    "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+S\" = \"spawn solo\"\n";

fn many_keybind_config(count: usize) -> String {
    let mut config = String::from("[general]\nmod_key = \"Super\"\n\n[keybinds]\n");
    for index in 0..count {
        config.push_str(&format!("\"Mod+F{index}\" = \"spawn app{index}\"\n"));
    }
    config
}

#[test]
fn add_conflicting_keybind_delete_and_save() {
    let app = TestApp::new(
        "keybinds",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Return\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    assert!(app.ui.get_keybinds_visible());
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert!(!app.ui.get_keybind_editor_open());

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_new());
    app.type_into("Chord", "Super+T");
    app.type_into("Action", "spawn foot");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_keybinds().row_count(), 2);
    assert!(!app.ui.get_keybind_editor_open());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "");
    assert!(app.ui.get_dirty());
    assert!(
        app.ui.get_keybind_detail_open(),
        "Add keybind should land on Super+T's detail page"
    );

    back_to_keybinds(&app);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Mod+Return");
    app.type_into("Action", "spawn kitty");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 3);
    assert!(keybinds.iter().any(|binding| binding.conflict));

    back_to_keybinds(&app);
    open_keybind(&app, "Super+Return");
    app.find_button("Delete Super+Return")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_keybinds().row_count(), 2);
    assert!(
        !app.ui.get_keybind_detail_open(),
        "deleting a binding should return to the list"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+T").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert_eq!(
        bindings.get("Mod+Return").and_then(toml::Value::as_str),
        Some("spawn kitty")
    );
    assert!(!bindings.contains_key("Super+Return"));
}

#[test]
fn keybind_view_keeps_full_width_after_add() {
    for (width, height) in [(920, 600), (1180, 780)] {
        let app = TestApp::new(
            &format!("keybind-width-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&app, width, height);
        app.click_sidebar("Keybinds");
        settle(300);
        assert!(!app.ui.get_keybind_detail_open(), "expected the list page");
        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
        let list_width = keybind_list_scroll(&app).size().width;
        assert!(
            (list_width - keybind_viewport_width(width as f32)).abs() <= 1.0,
            "keybind list width {list_width} != centered viewport {}",
            keybind_viewport_width(width as f32)
        );

        add_keybind(&app, "Super+T", "spawn foot");
        assert!(app.ui.get_dirty());
        assert!(
            app.ui.get_keybind_detail_open(),
            "the added binding should open on the detail page"
        );
        assert_eq!(
            app.ui.get_keybind_breadcrumb().as_str(),
            "Keybinds / Super+T"
        );
        assert_keybind_page_widths(&app, width as f32);
        assert!(
            ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow")
                .next()
                .is_none(),
            "the list rows must not be mounted on the detail page"
        );
        let detail = keybind_detail_scroll(&app).expect("detail advanced scroll view");
        let detail_width = detail.size().width;
        assert!(
            (detail_width - keybind_viewport_width(width as f32)).abs() <= 1.0,
            "detail panel width {detail_width} != centered viewport {}",
            keybind_viewport_width(width as f32)
        );
        let detail_right = detail.absolute_position().x + detail_width;
        assert!(
            detail_right <= width as f32 + 0.5,
            "detail panel right edge {detail_right} exceeds window {width}"
        );

        back_to_keybinds(&app);
        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
        let after = keybind_list_scroll(&app).size().width;
        assert_eq!(
            list_width, after,
            "the keybind list width must not change when the dirty header appears"
        );
    }
}

#[test]
fn keybind_page_shell_and_panel_fill_the_window_at_every_size() {
    for (width, height) in [
        (920, 600),
        (1007, 941),
        (1180, 780),
        (1310, 766),
        (1373, 900),
        (1600, 900),
    ] {
        let app = TestApp::new(
            &format!("keybind-shell-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&app, width, height);
        app.click_sidebar("Keybinds");
        settle(300);
        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
        open_keybind(&app, "Super+Return");
        assert_keybind_page_widths(&app, width as f32);
        back_to_keybinds(&app);

        add_keybind(&app, "Mod+F5", "spawn --single-instance galculator");
        assert!(
            app.ui.get_dirty(),
            "add did not dirty the header at {width}"
        );
        assert!(
            app.ui.get_keybind_detail_open(),
            "the added binding should open on the detail page at {width}"
        );
        assert_keybind_page_widths(&app, width as f32);
        let detail_width = keybind_detail_scroll(&app)
            .expect("detail advanced scroll view")
            .size()
            .width;
        assert!(
            (detail_width - keybind_viewport_width(width as f32)).abs() <= 1.0,
            "detail panel width {detail_width} != centered viewport {}",
            keybind_viewport_width(width as f32)
        );

        // `main_width` follows `changed width`; a resize while the dirty header
        // is showing must not leave the page at its old width.
        app.ui
            .window()
            .set_size(slint::PhysicalSize::new(width + 1, height));
        settle(150);
        app.ui
            .window()
            .set_size(slint::PhysicalSize::new(width, height));
        settle(250);
        assert_keybind_page_widths(&app, width as f32);
        let resized_detail_width = keybind_detail_scroll(&app)
            .expect("detail advanced scroll view")
            .size()
            .width;
        assert_eq!(
            resized_detail_width, detail_width,
            "the detail width changed after a resize at {width}x{height}"
        );

        // An external change rebuilds the page under the conflict banner. The
        // width binding must keep the list viewport at its full width.
        back_to_keybinds(&app);
        assert_keybind_browse_geometry(&app);
        let list_width = keybind_list_scroll(&app).size().width;
        assert!(
            (list_width - keybind_viewport_width(width as f32)).abs() <= 1.0,
            "keybind list width {list_width} != centered viewport {}",
            keybind_viewport_width(width as f32)
        );
        std::fs::write(
            &app.config,
            format!("{KEYBIND_DETAIL_CONFIG}# external change\n"),
        )
        .unwrap();
        app.ui.invoke_check_files();
        settle(300);
        assert!(
            app.ui.get_external_change_message().contains("config.toml"),
            "the external edit was not detected at {width}x{height}"
        );
        let rebuilt_width = keybind_list_scroll(&app).size().width;
        assert_eq!(
            rebuilt_width, list_width,
            "the keybind list width changed after the external-change rebuild at {width}x{height}"
        );
        assert!(
            (rebuilt_width - keybind_viewport_width(width as f32)).abs() <= 1.0,
            "rebuilt keybind list width {rebuilt_width} != centered viewport {}",
            keybind_viewport_width(width as f32)
        );
        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
    }
}

/// Theme values for the two list panes and the panel gap, mirroring
/// `Theme.rules-list-width`, `Theme.raw-list-width`, and `Theme.gap-panels`.
const RULES_LIST_WIDTH: f32 = 320.0;
const RAW_LIST_WIDTH: f32 = 250.0;
const PANEL_GAP: f32 = 12.0;
/// `Theme.raw-gutter-width`, reserved for the raw editor line numbers.
const RAW_GUTTER_WIDTH: f32 = 48.0;

/// The laid-out width of a named panel element.
fn panel_width(app: &TestApp, element_id: &str) -> f32 {
    let handle = ElementHandle::find_by_element_id(&app.ui, element_id)
        .next()
        .unwrap_or_else(|| panic!("panel {element_id} not found"));
    handle.size().width
}

fn assert_panel_width(app: &TestApp, element_id: &str, expected: f32, context: &str) {
    let measured = panel_width(app, element_id);
    assert!(
        (measured - expected).abs() <= 1.0,
        "{element_id} width {measured} != {expected} ({context})"
    );
}

fn assert_panel_right(app: &TestApp, element_id: &str, expected: f32, context: &str) {
    let handle = ElementHandle::find_by_element_id(&app.ui, element_id)
        .next()
        .unwrap_or_else(|| panic!("panel {element_id} not found"));
    let right = handle.absolute_position().x + handle.size().width;
    assert!(
        (right - expected).abs() <= 1.0,
        "{element_id} right edge {right} != {expected} ({context})"
    );
}

/// The settings page's scroll view: the whole main-column shell.
fn settings_page_shell(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_id(&app.ui, "AppWindow::settings_scroll")
        .next()
        .expect("settings page shell")
}

/// The first settings group panel on the page, measured by its header row,
/// which spans the panel's full width.
fn first_settings_group(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_id(&app.ui, "SettingGroupPanel::group_header")
        .filter(|element| element.absolute_position().x >= KEYBIND_SHELL_INSET)
        .min_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .expect("first settings group panel")
}

/// The page title in the header, not a sidebar or content label with the same
/// text.
fn header_page_title(app: &TestApp, title: &str) -> ElementHandle {
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label(title)
        .find_all()
        .into_iter()
        .filter(|element| element.absolute_position().x >= KEYBIND_SHELL_INSET)
        .min_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .unwrap_or_else(|| panic!("header page title {title:?} not found"))
}

/// The leading section glyph of the page header, inside the main column.
fn header_section_glyph(app: &TestApp) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "SectionGlyph")
        .find(|element| element.absolute_position().x >= KEYBIND_SHELL_INSET)
        .expect("header section glyph")
}

/// Asserts the settings shell fills the main column, the content column is
/// centered at the capped width, and the header starts that same column.
fn assert_settings_column(app: &TestApp, window_width: f32, title: &str) {
    let (gutter, content) = content_column(window_width);
    let column_left = content_left(window_width);
    let shell = settings_page_shell(app);
    let shell_position = shell.absolute_position();
    assert!(
        (shell_position.x - KEYBIND_SHELL_INSET).abs() <= 1.0,
        "settings shell x {} != {KEYBIND_SHELL_INSET}",
        shell_position.x
    );
    assert!(
        (shell.size().width - (window_width - KEYBIND_SHELL_INSET)).abs() <= 1.0,
        "settings shell width {} != window {window_width} - {KEYBIND_SHELL_INSET}",
        shell.size().width
    );

    let group = first_settings_group(app);
    let group_position = group.absolute_position();
    assert!(
        (group_position.x - column_left).abs() <= 1.0,
        "content column x {} != {column_left}",
        group_position.x
    );
    assert!(
        (group.size().width - content).abs() <= 1.0,
        "content column width {} != {content}",
        group.size().width
    );
    assert!(
        (group_position.x + group.size().width - (window_width - gutter)).abs() <= 1.0,
        "content column right {} != window {window_width} - gutter {gutter}",
        group_position.x + group.size().width
    );

    // The header's section glyph starts the same centered column; the page
    // title follows it by the glyph width and `Theme.gap-controls`.
    let glyph = header_section_glyph(app);
    let glyph_position = glyph.absolute_position();
    assert!(
        (glyph_position.x - column_left).abs() <= 1.0,
        "header title column x {} != {column_left}",
        glyph_position.x
    );
    let title_x = header_page_title(app, title).absolute_position().x;
    assert!(
        (title_x - (glyph_position.x + glyph.size().width + HEADER_GLYPH_GAP)).abs() <= 1.0,
        "page title x {title_x} != header glyph right {} + {HEADER_GLYPH_GAP}",
        glyph_position.x + glyph.size().width
    );
}

/// A panel wraps a nested layout whose maximum width is its content width, so a
/// stretch binding clamps the cell and the panel shrinks to short content. The
/// panels take `root.content-inner-width` instead.
#[test]
fn keybind_panel_fills_the_page_with_short_content() {
    for (width, height) in [(920, 600), (1180, 780), (1600, 900)] {
        let app = TestApp::new(
            &format!("keybind-panel-width-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&app, width, height);
        app.click_sidebar("Keybinds");
        settle(300);

        let expected = content_column(width as f32).1;
        assert!(
            app.ui.get_keybinds().row_count() > 0,
            "the populated state needs rows at {width}x{height}"
        );
        assert_panel_width(&app, "AppWindow::keybind-panel", expected, "populated");

        keybind_search(&app, "zzzz");
        assert!(
            app.ui.get_keybind_no_matches(),
            "the query should empty the list at {width}x{height}"
        );
        assert_panel_width(&app, "AppWindow::keybind-panel", expected, "no-match");
    }

    let rules_schema =
        r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#;
    let rules = TestApp::new("rule-panel-width", "", rules_schema);
    set_window_size(&rules, 1180, 780);
    rules.click_sidebar("Workspace Rules");
    settle(300);
    assert_panel_width(
        &rules,
        "AppWindow::rule-editor-panel",
        content_column(1180.0).1 - RULES_LIST_WIDTH - PANEL_GAP,
        "empty rule list",
    );
    // `TestApp` holds the suite's serial lock for its lifetime, so two apps
    // built in one test would deadlock.
    drop(rules);

    let raw = TestApp::new("raw-panel-width", "[appearance]\n", SCHEMA);
    set_window_size(&raw, 1180, 780);
    raw.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(200);
    raw.click_sidebar("Raw TOML");
    settle(300);
    assert_panel_width(
        &raw,
        "AppWindow::raw-editor-panel",
        content_column(1180.0).1 - RAW_LIST_WIDTH - PANEL_GAP,
        "empty raw editor",
    );
}

/// An Outputs settings page with two configured groups so the first
/// `SettingGroupPanel` is unambiguous and wide content is present.
const OUTPUT_GEOMETRY_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
        {"path": "output.<name>.scale", "type": "float", "min": 0.5, "max": 3.0, "default": 1.0},
        {"path": "output.<name>.mode", "type": "string", "format": "output_mode", "default": "1920x1080"},
        {"path": "output.<name>.workspaces", "type": "int_or_string_array", "values": ["dynamic"], "min": 1, "max": 64, "default": "dynamic"},
        {"path": "output.<name>.position", "type": "int_array", "min": -100000, "max": 100000}
    ]
}"#;

const OUTPUT_GEOMETRY_CONFIG: &str = "[output.DP-1]\nhdr = \"on\"\nscale = 1.0\nmode = \"1920x1080\"\nworkspaces = [2, \"web\"]\nposition = [0, 0]\n";

fn outputs_geometry_app(name: &str) -> TestApp {
    let app = TestApp::new(name, OUTPUT_GEOMETRY_CONFIG, OUTPUT_GEOMETRY_SCHEMA);
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name": "DP-1"}, {"name": "HDMI-A-1"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(200);
    app
}

/// The reported defect: an external change banner rebuilt the Outputs page and
/// collapsed its content to a ~340 px strip. The shell fills the main column and
/// the content column stays centered at the cap, before and after the banner.
#[test]
fn settings_page_fills_the_window_with_and_without_an_external_change_banner() {
    let app = outputs_geometry_app("settings-banner-geometry");
    for (width, height) in [(920, 600), (1180, 780), (1600, 900), (2000, 900)] {
        set_window_size(&app, width, height);
        app.click_sidebar("Outputs");
        settle(300);
        if !app.ui.get_external_change_message().is_empty() {
            app.find_button("Refresh files")
                .invoke_accessible_default_action();
            settle(300);
        }
        assert!(
            app.ui.get_external_change_message().is_empty(),
            "the page should start without a banner at {width}x{height}"
        );
        assert_settings_column(&app, width as f32, "Outputs");

        std::fs::write(
            &app.config,
            format!("{OUTPUT_GEOMETRY_CONFIG}# external change at {width}x{height}\n"),
        )
        .unwrap();
        app.ui.invoke_check_files();
        settle(300);
        assert!(
            app.ui.get_external_change_message().contains("config.toml"),
            "the external edit was not detected at {width}x{height}"
        );
        assert_settings_column(&app, width as f32, "Outputs");
    }
}

/// Adaptivity, not a one-time layout: the centered column follows the window
/// through a narrow-wide-narrow resize.
#[test]
fn settings_page_content_stays_centered_while_the_window_resizes() {
    let app = outputs_geometry_app("settings-resize");
    app.click_sidebar("Outputs");
    settle(300);
    for (width, height) in [(920, 600), (2000, 900), (1180, 780)] {
        set_window_size(&app, width, height);
        settle(300);
        assert_settings_column(&app, width as f32, "Outputs");
    }
}

/// Five Appearance groups so the category strip renders one row of tabs.
const TAB_STRIP_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8},
        {"path": "appearance.blur.enabled", "type": "bool", "default": false},
        {"path": "appearance.shadow.radius", "type": "int", "min": 0, "max": 64, "default": 12},
        {"path": "appearance.tab_bar.enabled", "type": "bool", "default": true},
        {"path": "appearance.title_bar.enabled", "type": "bool", "default": true}
    ]
}"#;

fn group_tab_titles(app: &TestApp) -> Vec<String> {
    app.ui
        .get_groups()
        .iter()
        .map(|group| group.title.to_string())
        .collect()
}

/// The bottom edge of the header divider: the header body plus the one-pixel
/// stroke below it. The category strip's top inset starts here.
fn header_divider_bottom(app: &TestApp) -> f32 {
    let header = ElementHandle::find_by_element_id(&app.ui, "AppWindow::header_body")
        .next()
        .expect("header body");
    header.absolute_position().y + header.size().height + 1.0
}

/// The visible banner panel: the smallest `Rectangle` that contains the banner
/// title text. The banner has no element id, and the title's x/y includes the
/// panel padding, so the panel is measured instead of the text.
fn banner_panel(app: &TestApp, title: &str) -> ElementHandle {
    let label = find_accessible_text(app, title).expect("banner title");
    let label_position = label.absolute_position();
    let label_size = label.size();
    ElementHandle::find_by_element_type_name(&app.ui, "Rectangle")
        .filter(|rect| {
            let position = rect.absolute_position();
            let size = rect.size();
            position.x <= label_position.x + 0.5
                && position.x + size.width >= label_position.x + label_size.width - 0.5
                && position.y <= label_position.y + 0.5
                && position.y + size.height >= label_position.y + label_size.height - 0.5
        })
        .min_by(|a, b| {
            let area = |element: &ElementHandle| element.size().width * element.size().height;
            area(a).total_cmp(&area(b))
        })
        .expect("banner panel")
}

/// The strip owns the top inset and the settings content owns the bottom one, so
/// both sides of a tab row read as `page-padding`.
#[test]
fn category_tabs_have_symmetric_vertical_insets() {
    let app = TestApp::new(
        "tab-strip-insets",
        "[appearance]\ncorner_radius = 8\n",
        TAB_STRIP_SCHEMA,
    );
    for (width, height) in [(920, 600), (1180, 780), (1600, 900)] {
        set_window_size(&app, width, height);
        app.click_sidebar("Appearance");
        settle(300);

        let titles = group_tab_titles(&app);
        assert!(
            titles.len() >= 5,
            "expected five Appearance groups at {width}x{height}: {titles:?}"
        );
        let first = app.find_group_tab(&titles[0]);
        let first_position = first.absolute_position();
        let first_size = first.size();
        let first_panel_y = first_settings_group(&app).absolute_position().y;
        let gap_above = first_position.y - header_divider_bottom(&app);
        let gap_below = first_panel_y - (first_position.y + first_size.height);

        assert!(
            (gap_above - PAGE_PADDING_MIN).abs() <= 1.0,
            "tab strip top inset {gap_above} != {PAGE_PADDING_MIN} at {width}x{height}"
        );
        assert!(
            (gap_below - PAGE_PADDING_MIN).abs() <= 1.0,
            "tab strip bottom inset {gap_below} != {PAGE_PADDING_MIN} at {width}x{height}"
        );
        assert!(
            (gap_above - gap_below).abs() <= 1.0,
            "tab strip insets are asymmetric at {width}x{height}: {gap_above} / {gap_below}"
        );

        let expected_left = content_left(width as f32);
        assert!(
            (first_position.x - expected_left).abs() <= 1.0,
            "first tab x {} != centered column {expected_left} at {width}x{height}",
            first_position.x
        );
    }

    // A banner replaces the content's lower inset with a small strip inset so the
    // tab row never touches it.
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Appearance");
    settle(300);
    std::fs::write(
        &app.config,
        "[appearance]\ncorner_radius = 8\n# external change\n",
    )
    .unwrap();
    app.ui.invoke_check_files();
    settle(300);
    assert!(
        app.ui.get_external_change_message().contains("config.toml"),
        "the external edit was not detected"
    );

    let titles = group_tab_titles(&app);
    let first = app.find_group_tab(&titles[0]);
    let first_position = first.absolute_position();
    let first_size = first.size();
    let banner = banner_panel(&app, "Config files changed outside Vespera");
    let banner_position = banner.absolute_position();
    let banner_size = banner.size();
    let first_panel_y = first_settings_group(&app).absolute_position().y;
    let gap_above = first_position.y - header_divider_bottom(&app);
    let gap_to_banner = banner_position.y - (first_position.y + first_size.height);
    let gap_below_banner = first_panel_y - (banner_position.y + banner_size.height);

    assert!(
        (gap_above - PAGE_PADDING_MIN).abs() <= 1.0,
        "banner state: tab strip top inset {gap_above} != {PAGE_PADDING_MIN}"
    );
    assert!(
        (gap_to_banner - 4.0).abs() <= 1.0 && gap_to_banner > 0.0,
        "banner state: tab row to banner gap {gap_to_banner} != 4 px"
    );
    assert!(
        (gap_below_banner - PAGE_PADDING_MIN).abs() <= 1.0,
        "banner state: banner to first panel gap {gap_below_banner} != {PAGE_PADDING_MIN}"
    );

    let (gutter, content) = content_column(1180.0);
    assert!(
        (banner_position.x - content_left(1180.0)).abs() <= 1.0,
        "banner left {} != centered column {}",
        banner_position.x,
        content_left(1180.0)
    );
    assert!(
        ((banner_position.x + banner_size.width) - (1180.0 - gutter)).abs() <= 1.0,
        "banner right {} != window - gutter {}",
        banner_position.x + banner_size.width,
        1180.0 - gutter
    );
    assert!(
        (banner_size.width - content).abs() <= 1.0
            && banner_size.height > 0.0
            && banner_position.y >= first_position.y + first_size.height
            && first_panel_y >= banner_position.y + banner_size.height
            && banner_position.x + banner_size.width <= 1180.0 + 0.5,
        "banner overlaps or clips: position {banner_position:?} size {banner_size:?}, panel y {first_panel_y}"
    );

    app.find_button("Refresh files")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        app.ui.get_external_change_message().is_empty(),
        "the refresh did not clear the banner"
    );
    assert!(
        find_accessible_text(&app, "Config files changed outside Vespera").is_none(),
        "the banner stayed mounted after a clean reload"
    );
    let titles = group_tab_titles(&app);
    let first = app.find_group_tab(&titles[0]);
    let first_position = first.absolute_position();
    let first_size = first.size();
    let first_panel_y = first_settings_group(&app).absolute_position().y;
    let gap_above = first_position.y - header_divider_bottom(&app);
    let gap_below = first_panel_y - (first_position.y + first_size.height);
    assert!(
        (gap_above - PAGE_PADDING_MIN).abs() <= 1.0
            && (gap_below - PAGE_PADDING_MIN).abs() <= 1.0
            && (gap_above - gap_below).abs() <= 1.0,
        "the banner-free insets did not reset: {gap_above} / {gap_below}"
    );
    drop(app);

    // A wrapped strip keeps the same insets and stays inside the centered column.
    let mut options = vec![
        r#"{"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}"#
            .to_string(),
    ];
    for group in [
        "blur",
        "shadow",
        "tab_bar",
        "title_bar",
        "border",
        "gaps",
        "layout",
        "animation",
        "effects",
        "input",
        "misc",
        "extra",
    ] {
        options.push(format!(
            r#"{{"path": "appearance.{group}.enabled", "type": "bool", "default": true}}"#
        ));
    }
    let schema = format!(
        r#"{{"version": "test", "options": [{}]}}"#,
        options.join(",")
    );
    let app = TestApp::new("tab-strip-wrap", "[appearance]\n", &schema);
    set_window_size(&app, 920, 600);
    app.click_sidebar("Appearance");
    settle(300);

    let titles = group_tab_titles(&app);
    assert!(
        titles.len() >= 12,
        "expected a wrapping strip at 920x600: {titles:?}"
    );
    let tabs: Vec<ElementHandle> = titles
        .iter()
        .map(|title| app.find_group_tab(title))
        .collect();
    let row_top = tabs
        .iter()
        .map(|tab| tab.absolute_position().y)
        .fold(f32::MAX, f32::min);
    let last_row_top = tabs
        .iter()
        .map(|tab| tab.absolute_position().y)
        .fold(f32::MIN, f32::max);
    assert!(
        last_row_top > row_top,
        "the tab strip did not wrap at 920x600"
    );

    let row_height = tabs[0].size().height;
    let first_panel_y = first_settings_group(&app).absolute_position().y;
    let gap_above = row_top - header_divider_bottom(&app);
    let gap_below = first_panel_y - (last_row_top + row_height);
    assert!(
        (gap_above - PAGE_PADDING_MIN).abs() <= 1.0,
        "wrapped strip top inset {gap_above} != {PAGE_PADDING_MIN}"
    );
    assert!(
        (gap_below - PAGE_PADDING_MIN).abs() <= 1.0,
        "wrapped strip bottom inset {gap_below} != {PAGE_PADDING_MIN}"
    );
    assert!(
        (gap_above - gap_below).abs() <= 1.0,
        "wrapped strip insets are asymmetric: {gap_above} / {gap_below}"
    );

    let left = content_left(920.0);
    let right = left + content_column(920.0).1;
    for tab in tabs
        .iter()
        .filter(|tab| (tab.absolute_position().y - last_row_top).abs() <= 0.5)
    {
        let position = tab.absolute_position();
        assert!(
            position.x >= left - 1.0 && position.x + tab.size().width <= right + 1.0,
            "last-row tab at {}..{} escaped the content column {left}..{right}",
            position.x,
            position.x + tab.size().width
        );
    }
}

/// Guard for the reported regression class: under the external-change banner
/// the first Outputs group must keep the full centered width instead of
/// clamping to its own content.
#[test]
fn outputs_group_does_not_clamp_to_content_under_the_external_banner() {
    let app = outputs_geometry_app("settings-banner-outputs-group");
    set_window_size(&app, 1600, 900);
    app.click_sidebar("Outputs");
    settle(300);
    std::fs::write(
        &app.config,
        format!("{OUTPUT_GEOMETRY_CONFIG}# external change\n"),
    )
    .unwrap();
    app.ui.invoke_check_files();
    settle(300);
    assert!(
        app.ui.get_external_change_message().contains("config.toml"),
        "the external edit was not detected"
    );

    let (gutter, content) = content_column(1600.0);
    let group = first_settings_group(&app);
    let group_width = group.size().width;
    assert!(
        group_width >= 1000.0,
        "the first setting group clamped to {group_width} px, expected at least 1000"
    );
    assert!(
        (group_width - content).abs() <= 1.0,
        "the first setting group width {group_width} != centered content {content}"
    );
    let right = group.absolute_position().x + group_width;
    assert!(
        (right - (1600.0 - gutter)).abs() <= 1.0,
        "the first setting group right edge {right} != window 1600 - gutter {gutter}"
    );
}

/// Keybind, rule editor, and raw editor panels also live in the centered
/// column: capped at the content width and right-aligned at `window - gutter`.
#[test]
fn keybinds_and_rules_panels_stay_inside_the_centered_column() {
    for (width, height) in [(920, 600), (1600, 900), (2000, 900)] {
        let (gutter, content) = content_column(width as f32);
        let right = width as f32 - gutter;

        let keybinds = TestApp::new(
            &format!("centered-keybind-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&keybinds, width, height);
        keybinds.click_sidebar("Keybinds");
        settle(300);
        assert_panel_width(
            &keybinds,
            "AppWindow::keybind-panel",
            content,
            "keybind panel",
        );
        assert_panel_right(
            &keybinds,
            "AppWindow::keybind-panel",
            right,
            "keybind panel",
        );
        drop(keybinds);

        let rules = TestApp::new(
            &format!("centered-rules-{width}x{height}"),
            "",
            r#"{"version":"test","options":[{"path":"workspace[].name","type":"string"}]}"#,
        );
        set_window_size(&rules, width, height);
        rules.click_sidebar("Workspace Rules");
        settle(300);
        assert_panel_width(
            &rules,
            "AppWindow::rule-editor-panel",
            content - RULES_LIST_WIDTH - PANEL_GAP,
            "rule editor panel",
        );
        assert_panel_right(
            &rules,
            "AppWindow::rule-editor-panel",
            right,
            "rule editor panel",
        );
        drop(rules);

        let raw = TestApp::new(
            &format!("centered-raw-{width}x{height}"),
            "[appearance]\n",
            SCHEMA,
        );
        set_window_size(&raw, width, height);
        raw.find_button("Advanced")
            .invoke_accessible_default_action();
        settle(200);
        raw.show_section("raw");
        settle(300);
        assert_panel_width(
            &raw,
            "AppWindow::raw-editor-panel",
            content - RAW_LIST_WIDTH - PANEL_GAP,
            "raw editor panel",
        );
        assert_panel_right(
            &raw,
            "AppWindow::raw-editor-panel",
            right,
            "raw editor panel",
        );
    }
}

#[test]
fn dirty_header_controls_fit_and_save_at_the_minimum_window() {
    let app = TestApp::new(
        "keybind-header-minimum",
        KEYBIND_DETAIL_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
    );
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    settle(300);
    app.click_sidebar("Keybinds");
    settle(300);
    add_keybind(&app, "Super+T", "spawn foot");
    assert!(app.ui.get_dirty());

    let page_top = keybind_page_shell(&app).absolute_position().y;
    for label in ["Undo", "Redo", "Discard", "Save config", "Advanced"] {
        let button = app.find_button(label);
        let right = button.absolute_position().x + button.size().width;
        let bottom = button.absolute_position().y + button.size().height;
        assert!(
            right <= 920.0,
            "{label} overflows the minimum window: right edge {right}"
        );
        assert!(
            bottom <= page_top + 0.5,
            "{label} is clipped or overlaps the page: bottom {bottom}, page top {page_top}"
        );
    }

    let save = app.find_button("Save config");
    assert_eq!(save.accessible_label().as_deref(), Some("Save config"));
    let visible_save = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("Save")
        .find_first()
        .expect("the compact header should show Save instead of Save config");
    let visible_right = visible_save.absolute_position().x + visible_save.size().width;
    assert!(
        visible_right <= 920.0,
        "compact Save label overflows the minimum window: right edge {visible_right}"
    );

    save.invoke_accessible_default_action();
    assert!(!app.ui.get_dirty(), "Save did not clear the pending edits");
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|keybinds| keybinds.get("Super+T"))
            .and_then(toml::Value::as_str),
        Some("spawn foot")
    );
}

/// Restart-required, a route draft, and a field draft together: six action
/// buttons plus the restart badge (seven header controls) must still fit in one
/// wrapped action row without clipping or overlapping the page.
#[test]
fn combined_header_state_fits_at_the_minimum_window() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "general.xwayland", "type": "bool", "default": true},
            {"path": "appearance.rounded_corners", "type": "bool", "default": false},
            {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}
        ]
    }"#;
    let app = TestApp::new(
        "header-combined",
        "[general]\nxwayland = true\n\n[appearance]\nrounded_corners = false\n",
        schema,
    );
    set_window_size(&app, 920, 600);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(200);
    // Draft the route while nothing is pending: route drafts stay editable, so
    // drafting first is the reachable order for this combined dirty state.
    app.click_sidebar("File Routing");
    settle(250);
    let route = app.find_text_input("File for Appearance");
    route.mock_single_click(slint::platform::PointerEventButton::Left);
    route.set_accessible_value("sections/appearance.toml");
    settle(300);
    assert!(app.ui.get_route_dirty(), "the route draft was not pending");
    assert!(!app.ui.get_dirty());

    app.click_sidebar("General");
    settle(250);
    app.find_switch("XWayland")
        .invoke_accessible_default_action();
    settle(200);
    assert!(
        app.ui.get_restart_needed(),
        "the restart-required badge did not appear"
    );

    app.click_sidebar("Appearance");
    settle(250);
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(200);
    assert!(app.ui.get_dirty(), "the field edit was not pending");

    app.click_sidebar("File Routing");
    settle(300);
    assert!(app.ui.get_route_dirty(), "the route draft was lost");
    assert!(app.ui.get_dirty(), "the field edit was lost");
    assert!(app.ui.get_restart_needed());

    let page_top = route_page_shell(&app).absolute_position().y;
    let buttons: Vec<ElementHandle> =
        ElementHandle::find_by_element_type_name(&app.ui, "ToolButton")
            .filter(|button| button.absolute_position().y < page_top)
            .collect();
    assert_eq!(buttons.len(), 6, "expected six header action buttons");
    let restart = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("Restart required")
        .find_first()
        .expect("the restart-required badge should be in the header");
    let restart_position = restart.absolute_position();
    let restart_right = restart_position.x + restart.size().width;
    assert!(
        restart_right <= 920.0,
        "the restart-required badge overflows the minimum window: right edge {restart_right}"
    );
    let title = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label(app.ui.get_page_title().as_str())
        .match_predicate(|element| element.absolute_position().x >= KEYBIND_SHELL_INSET)
        .find_first()
        .expect("the page title should be in the header");
    let title_top = title.absolute_position().y;
    let title_bottom = title_top + title.size().height;
    assert!(
        restart_position.y >= title_top - 0.5
            && restart_position.y + restart.size().height <= title_bottom + 0.5,
        "the restart-required badge ({:?}) does not share the title row ({title_top}..{title_bottom})",
        (
            restart_position.y,
            restart_position.y + restart.size().height
        )
    );

    for element in buttons.iter().chain(std::iter::once(&restart)) {
        let right = element.absolute_position().x + element.size().width;
        assert!(
            right <= 920.0,
            "header control {:?} overflows the minimum window: right edge {right}",
            element.accessible_label()
        );
    }

    let row = buttons[0].absolute_position().y;
    for button in &buttons {
        assert!(
            (button.absolute_position().y - row).abs() <= 0.5,
            "{:?} sits on a different action row",
            button.accessible_label()
        );
        let bottom = button.absolute_position().y + button.size().height;
        assert!(
            bottom <= page_top + 0.5,
            "{:?} is clipped by the page: bottom {bottom}, page top {page_top}",
            button.accessible_label()
        );
    }
    assert!(
        restart.absolute_position().y < row,
        "the restart badge should sit in the title row above the wrapped action row"
    );

    let shell = route_page_shell(&app);
    let shell_bottom = shell.absolute_position().y + shell.size().height;
    assert!(
        shell_bottom <= 600.5,
        "the routing page extends below the window: {shell_bottom}"
    );
    let input = app.find_text_input("File for Appearance");
    let input_bottom = input.absolute_position().y + input.size().height;
    assert!(
        input_bottom <= 600.5,
        "the route input was pushed below the window: {input_bottom}"
    );
    assert!(
        input.absolute_position().x + input.size().width <= 920.0,
        "the route input overflows the minimum window"
    );
}

#[test]
fn pending_add_and_rename_keep_the_advanced_detail_panel() {
    for (width, height) in [(1180, 780), (920, 600)] {
        let app = TestApp::new(
            &format!("keybind-detail-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&app, width, height);
        assert_eq!(
            logical_window_size(&app),
            (width as f32, height as f32),
            "the geometry journey needs the component laid out at {width}x{height}"
        );
        app.click_sidebar("Keybinds");
        settle(300);
        open_keybind(&app, "Super+Return");
        back_to_keybinds(&app);

        add_keybind(&app, "Mod+F5", "spawn --single-instance galculator");
        assert_pending_keybind_detail(&app, "Mod+F5");

        app.find_button("Change chord")
            .invoke_accessible_default_action();
        settle(200);
        app.type_into("Chord", "Mod+F6");
        app.find_button("Rename binding")
            .invoke_accessible_default_action();
        settle(400);
        assert_pending_keybind_detail(&app, "Mod+F6");
    }
}

#[test]
fn saved_keybind_keeps_advanced_fields_and_clears_the_pending_hint() {
    let app = TestApp::new(
        "keybind-saved-detail",
        KEYBIND_DETAIL_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1180, 780));
    settle(300);
    app.click_sidebar("Keybinds");
    settle(300);
    add_keybind(&app, "Super+T", "spawn foot");
    assert!(
        app.ui
            .get_keybind_detail_hint()
            .as_str()
            .starts_with("Pending binding for Super+T.")
    );

    app.find_switch("Repeat").invoke_accessible_default_action();
    let cooldown = app.find_text_input("Cooldown");
    cooldown.mock_single_click(slint::platform::PointerEventButton::Left);
    cooldown.set_accessible_value("250");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    settle(300);
    assert!(
        app.ui
            .get_keybind_detail_hint()
            .as_str()
            .starts_with("Pending binding for Super+T.")
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_dirty());

    let hint = app.ui.get_keybind_detail_hint();
    assert!(
        !hint.contains("Pending binding"),
        "saved binding still reports a pending hint: {hint:?}"
    );
    assert!(!hint.is_empty());
    app.find_group_header("Advanced · Super+T");
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the saved Repeat value was not shown"
    );
    assert_eq!(
        app.find_text_input("Cooldown")
            .accessible_value()
            .as_deref(),
        Some("250"),
        "the saved Cooldown value was not shown"
    );

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let keybind = saved
        .get("keybinds")
        .and_then(|keybinds| keybinds.get("Super+T"))
        .unwrap();
    assert_eq!(
        keybind.get("repeat").and_then(toml::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        keybind.get("cooldown_ms").and_then(toml::Value::as_integer),
        Some(250)
    );
}

#[test]
fn keybinds_list_shows_every_row_and_detail_shows_the_binding_summary() {
    let app = TestApp::new(
        "keybind-no-selection",
        &many_keybind_config(12),
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    assert_eq!(
        logical_window_size(&app),
        (1180.0, 780.0),
        "the geometry journey needs the component laid out at 1180x780"
    );
    app.click_sidebar("Keybinds");
    settle(300);

    // List page: every binding is listed, no detail pane and no placeholder.
    assert!(!app.ui.get_keybind_detail_open());
    assert_eq!(app.ui.get_groups().row_count(), 0);
    assert!(app.ui.get_keybind_detail_hint().is_empty());
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert!(app.find_button_opt("Back to keybinds").is_none());
    assert!(app.find_button_opt("New keybind").is_some());
    assert!(app.find_text_input_opt("Search keybinds").is_some());
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("This binding has no advanced options.")
            .find_first()
            .is_none(),
        "the detail placeholder must not be mounted on the list page"
    );
    assert_eq!(app.ui.get_keybinds().row_count(), 12);
    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow").count() > 0,
        "the list page should render binding rows"
    );
    let list = keybind_list_scroll(&app);
    let (_, window_height) = logical_window_size(&app);
    assert!(list.size().height > 0.0);
    assert!(
        list.absolute_position().y + list.size().height <= window_height + 0.5,
        "the browse list extends below the window"
    );
    assert_keybind_browse_geometry(&app);

    let first = ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow")
        .next()
        .expect("first keybind row");
    let before = first.absolute_position().y;
    list.scroll(0.0, -120.0);
    settle(100);
    let after = first.absolute_position().y;
    assert!(
        after < before - 1.0,
        "the browse list did not scroll ({before} -> {after})"
    );
    list.scroll(0.0, -10_000.0);
    settle(150);
    keybind_row(&app, "Mod+F11");
    list.scroll(0.0, 10_000.0);
    settle(150);
    keybind_row(&app, "Mod+F0");

    // Detail page: opening one row shows its summary and advanced fields.
    open_keybind(&app, "Mod+F0");
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Mod+F0"
    );
    assert!(app.ui.get_keybind_detail_hint().contains("Mod+F0"));
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("spawn app0")
            .find_first()
            .is_some(),
        "the detail page should show the binding's action summary"
    );
    assert!(
        app.ui.get_groups().row_count() > 0,
        "the detail page should show the advanced fields"
    );
    assert!(
        keybind_detail_scroll(&app).is_some(),
        "the detail page should show its advanced scroll"
    );
    assert!(app.find_button_opt("Back to keybinds").is_some());
    assert!(app.find_button_opt("New keybind").is_none());
    assert!(app.find_text_input_opt("Search keybinds").is_none());

    back_to_keybinds(&app);
    keybind_search(&app, "app9");
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 12 bindings"
    );
    app.find_button("Clear keybind search")
        .invoke_accessible_default_action();
    settle(150);
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
}

#[test]
fn keybind_search_matches_chord_action_source_and_submap_case_insensitively() {
    let app = TestApp::with_files(
        "keybind-search-fields",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert_eq!(app.ui.get_keybinds().row_count(), 4);
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert_eq!(app.ui.get_keybind_query().as_str(), "");

    keybind_search(&app, "MOD+SHIFT");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 4 bindings"
    );
    assert_eq!(
        app.ui.get_keybinds().row_data(0).unwrap().chord.as_str(),
        "Mod+Shift+Q"
    );

    keybind_search(&app, "kitty");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert_eq!(
        app.ui.get_keybinds().row_data(0).unwrap().action.as_str(),
        "spawn kitty"
    );

    keybind_search(&app, "extra-keys");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    let included = app.ui.get_keybinds().row_data(0).unwrap();
    assert_eq!(included.chord.as_str(), "Super+E");
    assert!(
        included.source.contains("extra-keys.toml"),
        "unexpected include source: {}",
        included.source
    );

    keybind_search(&app, "RESIZE");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    let submap = app.ui.get_keybinds().row_data(0).unwrap();
    assert_eq!(submap.chord.as_str(), "submap[resize],Super+R");
    assert_eq!(submap.submap.as_str(), "resize");

    keybind_search(&app, "spawn");
    assert_eq!(app.ui.get_keybinds().row_count(), 2);
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "2 of 4 bindings"
    );
    app.find_button("Clear keybind search")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_keybind_query().as_str(), "");
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert_eq!(app.ui.get_keybinds().row_count(), 4);
}

#[test]
fn keybind_search_summary_uses_the_singular_for_one_binding() {
    let app = TestApp::new(
        "keybind-search-singular",
        KEYBIND_ONE_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    keybind_search(&app, "solo");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 1 binding"
    );
}

#[test]
fn keybind_search_no_matches_shows_the_empty_state_and_clears() {
    let app = TestApp::with_files(
        "keybind-search-no-match",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    keybind_search(&app, "no-such-binding");
    assert!(app.ui.get_keybind_no_matches());
    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert_eq!(
        ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow").count(),
        0,
        "no rows should render for a missing query"
    );
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "0 of 4 bindings"
    );
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("No keybinds match this search.")
            .find_first()
            .is_some(),
        "the no-match empty state should be shown"
    );

    let clear = app.find_button("Clear keybind search");
    let (window_width, window_height) = logical_window_size(&app);
    assert!(
        clear.absolute_position().x + clear.size().width <= window_width + 0.5
            && clear.absolute_position().y + clear.size().height <= window_height + 0.5,
        "the Clear keybind search control is outside the window"
    );
    clear.invoke_accessible_default_action();
    settle(250);

    assert!(!app.ui.get_keybind_no_matches());
    assert_eq!(app.ui.get_keybind_query().as_str(), "");
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert_eq!(app.ui.get_keybinds().row_count(), 4);
    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow").count() > 0,
        "clearing the query should restore the rows"
    );
}

#[test]
fn keybind_query_with_zero_bindings_shows_the_empty_configuration_state() {
    let app = TestApp::new(
        "keybind-zero-query",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert!(
        find_accessible_text(&app, "No keybinds in the merged configuration.").is_some(),
        "the empty configuration message should be shown"
    );

    keybind_search(&app, "anything");
    assert!(
        !app.ui.get_keybind_no_matches(),
        "an empty configuration must not enter the search no-match state"
    );
    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert!(
        find_accessible_text(&app, "No keybinds in the merged configuration.").is_some(),
        "the empty configuration message should survive a query"
    );
    assert!(
        find_accessible_text(&app, "No keybinds match this search.").is_none(),
        "the search no-match state must not replace the empty configuration state"
    );
    assert!(
        app.find_button_opt("Clear search").is_none(),
        "the no-match Clear search control must not be mounted"
    );
}

#[test]
fn keybind_detail_survives_filtering_and_back_shows_the_filtered_rows() {
    let app = TestApp::with_files(
        "keybind-search-detail",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "submap[resize],Super+R");
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / submap[resize],Super+R"
    );
    assert_eq!(
        app.ui.get_keybind_detail_chord().as_str(),
        "submap[resize],Super+R"
    );
    assert_eq!(app.ui.get_keybind_detail_action().as_str(), "focus-next");
    assert!(
        app.ui.get_keybind_detail_source().contains("config.toml"),
        "unexpected detail source: {}",
        app.ui.get_keybind_detail_source()
    );
    assert_eq!(app.ui.get_keybind_detail_submap().as_str(), "resize");
    assert!(
        app.find_button_opt("Delete submap[resize],Super+R")
            .is_some()
    );

    set_keybind_query(&app, "kitty");
    assert!(
        app.ui.get_keybind_detail_open(),
        "filtering must keep the detail page open"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / submap[resize],Super+R"
    );
    assert!(
        find_accessible_text(&app, "submap[resize],Super+R").is_some(),
        "the detail page lost its chord"
    );
    assert!(
        find_accessible_text(&app, "focus-next").is_some(),
        "the detail page lost its action"
    );
    assert!(
        find_accessible_text_containing(&app, "config.toml").is_some(),
        "the detail page lost its source"
    );
    assert!(
        find_accessible_text(&app, "Submap · resize").is_some(),
        "the detail page lost its submap line"
    );
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 4 bindings"
    );
    assert_eq!(app.ui.get_keybinds().row_count(), 1);

    back_to_keybinds(&app);
    assert_eq!(app.ui.get_keybind_query().as_str(), "kitty");
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 4 bindings"
    );
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    keybind_row(&app, "Mod+Shift+Q");
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_type_name("KeybindRow")
            .match_predicate(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label.starts_with("submap[resize],Super+R · "))
            })
            .find_first()
            .is_none(),
        "the filtered list should not show the unfiltered binding"
    );
}

#[test]
fn keybind_change_action_keeps_the_active_filter_and_drops_a_non_matching_row() {
    let app = TestApp::with_files(
        "keybind-filter-change-action",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    keybind_search(&app, "kitty");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 4 bindings"
    );
    open_keybind(&app, "Mod+Shift+Q");
    assert_eq!(app.ui.get_keybind_detail_action().as_str(), "spawn kitty");

    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("close-window");
    settle(300);

    assert!(
        app.ui.get_keybind_detail_open(),
        "the detail page should stay open after the action change"
    );
    assert_eq!(
        app.ui.get_keybind_query().as_str(),
        "kitty",
        "a successful action change must keep the active filter"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Mod+Shift+Q"
    );
    assert_eq!(app.ui.get_keybind_detail_action().as_str(), "close-window");

    back_to_keybinds(&app);
    assert_eq!(app.ui.get_keybind_query().as_str(), "kitty");
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "0 of 4 bindings"
    );
    assert!(app.ui.get_keybind_no_matches());
    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert_eq!(
        ElementHandle::find_by_element_type_name(&app.ui, "KeybindRow").count(),
        0,
        "the edited row no longer matches the query and must disappear"
    );
    assert!(
        find_accessible_text(&app, "No keybinds match this search.").is_some(),
        "the filtered-empty state should be shown"
    );
}

#[test]
fn keybind_search_and_detail_reset_on_section_change_and_refresh() {
    let app = TestApp::with_files(
        "keybind-search-reset",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    keybind_search(&app, "spawn");
    open_keybind(&app, "Mod+Shift+Q");
    app.click_sidebar("General");
    settle(250);
    app.click_sidebar("Keybinds");
    settle(300);
    assert_eq!(app.ui.get_keybind_query().as_str(), "");
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert!(!app.ui.get_keybind_detail_open());
    assert_eq!(app.ui.get_keybinds().row_count(), 4);

    keybind_search(&app, "spawn");
    open_keybind(&app, "Mod+Shift+Q");
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(400);
    assert_eq!(app.ui.get_keybind_query().as_str(), "");
    assert_eq!(app.ui.get_keybind_filter_summary().as_str(), "");
    assert!(!app.ui.get_keybind_detail_open());
    assert_eq!(app.ui.get_keybinds().row_count(), 4);
}

#[test]
fn keybind_detail_shows_breadcrumb_action_source_and_submap() {
    let app = TestApp::with_files(
        "keybind-detail-summary",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert!(!app.ui.get_keybind_detail_open());
    assert_eq!(app.ui.get_groups().row_count(), 0);
    assert!(app.ui.get_keybind_detail_hint().is_empty());
    assert!(keybind_detail_scroll(&app).is_none());
    assert!(app.find_button_opt("Back to keybinds").is_none());
    assert!(app.find_text_input_opt("Search keybinds").is_some());

    open_keybind(&app, "Mod+Shift+Q");
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Mod+Shift+Q"
    );
    assert!(
        find_accessible_text_containing(&app, "spawn kitty").is_some(),
        "the detail page should show the action"
    );
    assert!(
        find_accessible_text_containing(&app, "config.toml").is_some(),
        "the detail page should show the binding's source"
    );
    assert!(
        find_accessible_text_containing(&app, "Submap ·").is_none(),
        "a binding without a submap must not show a submap line"
    );
    assert!(app.ui.get_groups().row_count() > 0);
    assert!(keybind_detail_scroll(&app).is_some());
    assert!(app.find_button_opt("Back to keybinds").is_some());
    assert!(app.find_button_opt("New keybind").is_none());
    assert!(app.find_text_input_opt("Search keybinds").is_none());

    back_to_keybinds(&app);
    open_keybind(&app, "submap[resize],Super+R");
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / submap[resize],Super+R"
    );
    assert!(
        find_accessible_text_containing(&app, "focus-next").is_some(),
        "the detail page should show the submap binding's action"
    );
    assert_eq!(app.ui.get_keybind_detail_submap().as_str(), "resize");
    assert!(
        find_accessible_text_containing(&app, "Submap · resize").is_some(),
        "the detail page should show the submap line"
    );
}

#[test]
fn add_keybind_opens_the_new_detail_page_and_back_lists_the_row() {
    let app = TestApp::new(
        "keybind-add-detail",
        KEYBIND_DETAIL_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    add_keybind(&app, "Super+T", "spawn foot");
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+T"
    );
    assert!(app.ui.get_groups().row_count() > 0);
    assert!(keybind_detail_scroll(&app).is_some());
    assert!(app.find_button_opt("New keybind").is_none());
    assert!(app.find_text_input_opt("Search keybinds").is_none());

    back_to_keybinds(&app);
    assert_eq!(app.ui.get_keybinds().row_count(), 3);
    keybind_row(&app, "Super+T");
    assert!(app.find_text_input_opt("Search keybinds").is_some());
}

#[test]
fn keybind_add_and_rename_keep_the_current_filter() {
    let app = TestApp::with_files(
        "keybind-filter-add-rename",
        KEYBIND_SEARCH_CONFIG,
        KEYBIND_DETAIL_SCHEMA,
        &[("extra-keys.toml", KEYBIND_SEARCH_INCLUDE)],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    keybind_search(&app, "spawn");
    assert_eq!(app.ui.get_keybinds().row_count(), 2);
    add_keybind(&app, "Super+T", "spawn tux");
    assert_eq!(
        app.ui.get_keybind_query().as_str(),
        "spawn",
        "a successful add must keep the active filter"
    );
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "3 of 5 bindings"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+T"
    );

    back_to_keybinds(&app);
    assert_eq!(app.ui.get_keybind_query().as_str(), "spawn");
    assert_eq!(app.ui.get_keybinds().row_count(), 3);
    keybind_row(&app, "Super+T");

    open_keybind(&app, "Super+T");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+Shift+T");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.ui.get_keybind_query().as_str(),
        "spawn",
        "a successful rename must keep the active filter"
    );
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "3 of 5 bindings"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+Shift+T"
    );

    back_to_keybinds(&app);
    assert_eq!(app.ui.get_keybind_query().as_str(), "spawn");
    assert_eq!(app.ui.get_keybinds().row_count(), 3);
    keybind_row(&app, "Super+Shift+T");
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_type_name("KeybindRow")
            .match_predicate(|element| {
                element
                    .accessible_label()
                    .is_some_and(|label| label.starts_with("Super+T · "))
            })
            .find_first()
            .is_none(),
        "the old chord should not remain after the rename"
    );
}

#[test]
fn keybind_detail_without_advanced_options_shows_the_message_without_a_panel() {
    for (width, height) in [(920, 600), (1180, 780)] {
        let app = TestApp::new(
            &format!("keybind-no-advanced-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_SCHEMA,
        );
        set_window_size(&app, width, height);
        app.click_sidebar("Keybinds");
        settle(300);

        open_keybind(&app, "Super+Return");
        assert_eq!(
            app.ui.get_keybind_breadcrumb().as_str(),
            "Keybinds / Super+Return"
        );
        assert_eq!(app.ui.get_groups().row_count(), 0);
        assert!(
            keybind_detail_scroll(&app).is_none(),
            "no advanced panel should be mounted without advanced options"
        );
        let message = find_accessible_text(&app, "This binding has no advanced options.")
            .expect("the no-advanced-options message should be shown");
        let (window_width, window_height) = logical_window_size(&app);
        let position = message.absolute_position();
        let size = message.size();
        assert!(
            position.x + size.width <= window_width + 0.5
                && position.y + size.height <= window_height + 0.5,
            "the no-advanced-options message is outside {width}x{height}: {}..{}, {}..{}",
            position.x,
            position.x + size.width,
            position.y,
            position.y + size.height
        );
    }
}

#[test]
fn keybind_detail_page_stays_inside_the_window_at_minimum_sizes() {
    for (width, height) in [(920, 600), (1180, 780)] {
        let app = TestApp::new(
            &format!("keybind-detail-geometry-{width}x{height}"),
            KEYBIND_DETAIL_CONFIG,
            KEYBIND_DETAIL_SCHEMA,
        );
        set_window_size(&app, width, height);
        app.click_sidebar("Keybinds");
        settle(300);

        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
        let list_shell_width = keybind_page_shell(&app).size().width;

        open_keybind(&app, "Super+Return");
        assert_eq!(
            keybind_page_shell(&app).size().width,
            list_shell_width,
            "the shell width changed when opening the detail page at {width}x{height}"
        );
        assert_keybind_page_widths(&app, width as f32);

        let page = keybind_page_shell(&app);
        let page_bottom = page.absolute_position().y + page.size().height;
        assert!(
            page_bottom <= height as f32 + 0.5,
            "the detail page extends below the window at {width}x{height}: {page_bottom}"
        );
        let detail = keybind_detail_scroll(&app).expect("detail advanced scroll view");
        let detail_bottom = detail.absolute_position().y + detail.size().height;
        assert!(
            detail_bottom <= height as f32 + 0.5,
            "the advanced scroll extends below the window at {width}x{height}: {detail_bottom}"
        );
        let page_top = page.absolute_position().y;
        for button in ElementHandle::find_by_element_type_name(&app.ui, "ToolButton")
            .filter(|button| button.absolute_position().y >= page_top - 0.5)
        {
            let bottom = button.absolute_position().y + button.size().height;
            assert!(
                bottom <= height as f32 + 0.5,
                "detail control {:?} extends below the window at {width}x{height}: {bottom}",
                button.accessible_label()
            );
        }

        back_to_keybinds(&app);
        assert_eq!(
            keybind_page_shell(&app).size().width,
            list_shell_width,
            "the shell width changed after returning to the list at {width}x{height}"
        );
        assert_keybind_page_widths(&app, width as f32);
        assert_keybind_browse_geometry(&app);
    }
}

/// Two bindings in the default submap whose chords normalize equally, one using
/// the `Mod` alias and one the configured modifier name.
const KEYBIND_CONFLICT_CONFIG: &str = "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Mod+2\" = \"spawn foot\"\n\"Super+2\" = \"spawn kitty\"\n";

fn keybind_conflict_panel(app: &TestApp) -> Option<ElementHandle> {
    ElementHandle::find_by_element_type_name(&app.ui, "KeybindConflictPanel").next()
}

/// The detail page lists the selected binding's normalized conflict peers, one
/// `chord · submap · source · action` line each, and renders the panel.
#[test]
fn keybind_detail_lists_normalized_conflict_peers() {
    let app = TestApp::new(
        "keybind-conflict-peers",
        KEYBIND_CONFLICT_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Mod+2");
    let source = vespera::app::shorten_path(&app.config);
    let expected = format!("Super+2 · - · {source} · spawn kitty");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        1,
        "Mod+2 and Super+2 are the same chord when mod_key = Super"
    );
    assert_eq!(app.ui.get_keybind_conflict_detail().as_str(), expected);
    assert_eq!(app.ui.get_keybind_detail_chord().as_str(), "Mod+2");
    assert_eq!(app.ui.get_keybind_detail_action().as_str(), "spawn foot");
    let parts: Vec<&str> = expected.split(" · ").collect();
    assert_eq!(
        parts,
        vec!["Super+2", "-", source.as_str(), "spawn kitty"],
        "the detail line should be chord · submap · source · action: {expected:?}"
    );

    let panel = keybind_conflict_panel(&app).expect("the conflict panel should be mounted");
    assert!(panel.size().width > 0.0 && panel.size().height > 0.0);
    let header = find_accessible_text(
        &app,
        "1 conflict: these bindings use the same chord after normalization.",
    )
    .expect("the conflict header should be announced");
    let body = find_accessible_text(
        &app,
        &format!(
            "Conflicting bindings: {}",
            app.ui.get_keybind_conflict_detail()
        ),
    )
    .expect("the conflict lines should be announced");
    let header_position = header.absolute_position();
    let body_position = body.absolute_position();
    assert!(
        body_position.y >= header_position.y,
        "the conflict lines should render below the header"
    );
}

/// A binding without a peer reports no conflict and mounts no panel, so the
/// detail page does not shift.
#[test]
fn keybind_conflict_panel_hides_without_a_conflict() {
    let app = TestApp::new(
        "keybind-conflict-none",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Super+Q");
    assert_eq!(app.ui.get_keybind_conflict_count(), 0);
    assert!(app.ui.get_keybind_conflict_detail().is_empty());
    assert!(
        keybind_conflict_panel(&app).is_none(),
        "the conflict panel must not be mounted at count 0"
    );
    assert!(
        find_accessible_text_containing(&app, "Conflicting bindings:").is_none(),
        "no conflict lines should be announced without a conflict"
    );
}

/// A pending rename into a conflicting chord updates the count and detail
/// before save, and renaming back clears them.
#[test]
fn keybind_conflict_detail_follows_a_pending_rename() {
    let app = TestApp::new(
        "keybind-conflict-rename",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+W\" = \"spawn old\"\n\"Mod+Shift+Q\" = \"spawn q\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Super+W");
    assert_eq!(app.ui.get_keybind_conflict_count(), 0);
    assert!(keybind_conflict_panel(&app).is_none());

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+Shift+Q");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+Shift+Q"
    );
    let source = vespera::app::shorten_path(&app.config);
    let expected = format!("Mod+Shift+Q · - · {source} · spawn q");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        1,
        "the pending rename should expose the normalized peer before save"
    );
    assert_eq!(app.ui.get_keybind_conflict_detail().as_str(), expected);
    assert!(
        keybind_conflict_panel(&app).is_some(),
        "the panel should follow a pending rename"
    );

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+W");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+W"
    );
    assert_eq!(app.ui.get_keybind_conflict_count(), 0);
    assert!(app.ui.get_keybind_conflict_detail().is_empty());
    assert!(keybind_conflict_panel(&app).is_none());
}

/// At the minimum window the conflict panel stays inside the detail page and
/// window, and the action buttons remain reachable below it.
#[test]
fn keybind_conflict_panel_fits_at_the_minimum_window() {
    let app = TestApp::new(
        "keybind-conflict-geometry",
        KEYBIND_CONFLICT_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Mod+2");
    assert_eq!(app.ui.get_keybind_conflict_count(), 1);
    let page = keybind_page_shell(&app);
    let page_position = page.absolute_position();
    let page_size = page.size();
    let window_height = logical_window_size(&app).1;

    let panel = keybind_conflict_panel(&app).expect("the conflict panel should be mounted");
    let position = panel.absolute_position();
    let size = panel.size();
    assert!(
        position.x >= page_position.x - 0.5 && position.y >= page_position.y - 0.5,
        "the conflict panel starts outside the detail page: {position:?}"
    );
    assert!(
        position.x + size.width <= page_position.x + page_size.width + 0.5,
        "the conflict panel overflows the detail page: {}..{}",
        position.x,
        position.x + size.width
    );
    assert!(
        position.y + size.height <= window_height + 0.5,
        "the conflict panel extends below the window: {}",
        position.y + size.height
    );

    for label in ["Change action", "Change chord", "Delete Mod+2"] {
        let button = app
            .find_button_opt(label)
            .unwrap_or_else(|| panic!("action button {label:?} is missing"));
        let button_position = button.absolute_position();
        let button_size = button.size();
        assert!(
            button_position.y >= position.y + size.height - 0.5,
            "action button {label:?} should sit below the conflict panel"
        );
        assert!(
            button_position.y + button_size.height <= window_height + 0.5,
            "action button {label:?} extends below the window: {}",
            button_position.y + button_size.height
        );
    }
}

/// The conflict panel takes the detail column's width inside the keybind panel's
/// padding, so a short peer list cannot clamp it and it lines up with the summary
/// and hint above it at the minimum window.
#[test]
fn keybind_conflict_panel_spans_the_detail_column() {
    let app = TestApp::new(
        "keybind-conflict-column-width",
        KEYBIND_CONFLICT_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Mod+2");
    assert_eq!(app.ui.get_keybind_conflict_count(), 1);

    let expected = content_column(920.0).1 - KEYBIND_PANEL_PADDING * 2.0;
    assert!(
        (expected - 591.0).abs() <= 0.5,
        "the minimum detail column should be 591 px, got {expected}"
    );

    let panel = keybind_conflict_panel(&app).expect("the conflict panel should be mounted");
    let panel_width = panel.size().width;
    assert!(
        (panel_width - expected).abs() <= 0.5,
        "the conflict panel width {panel_width} != detail column {expected}"
    );

    let summary = ElementHandle::find_by_element_type_name(&app.ui, "KeybindDetailSummary")
        .next()
        .expect("the detail summary should be mounted");
    let hint_text = app.ui.get_keybind_detail_hint();
    assert!(
        !hint_text.is_empty(),
        "the detail hint should describe the binding"
    );
    let hint = find_accessible_text(&app, hint_text.as_str())
        .expect("the detail hint should be announced");

    for (label, neighbor) in [("summary", summary), ("hint", hint)] {
        let width = neighbor.size().width;
        assert!(
            (width - panel_width).abs() <= 0.5,
            "the conflict panel width {panel_width} != {label} width {width}"
        );
    }
}

/// The editor's duplicate message names the peer's source file and submap, so a
/// conflict in a submap is actionable without searching the list. The submap is
/// the chord prefix; the table's `submap` transition is not the layer.
#[test]
fn keybind_editor_duplicate_message_names_source_and_submap() {
    let app = TestApp::new(
        "keybind-conflict-message",
        "[general]\nmod_key = \"Super\"\n\n[keybinds.\"submap[resize],Super+K\"]\naction = \"output-focus-next\"\nsubmap = \"reset\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Action", "close-window");
    app.type_into("Chord", "submap[resize],Super+K");

    let source = vespera::app::shorten_path(&app.config);
    let warning = app.ui.get_keybind_chord_warning();
    assert!(
        warning.contains("already bound"),
        "unexpected warning: {warning}"
    );
    assert!(
        warning.contains(&source),
        "the warning should name the peer's source {source:?}: {warning}"
    );
    assert!(
        warning.contains("submap “resize”"),
        "the warning should name the peer's submap: {warning}"
    );
    assert_eq!(
        warning,
        format!(
            "submap[resize],Super+K is already bound to “output-focus-next” in {source} \
             (submap “resize”). Select it in the list and use Change action."
        )
    );
    assert!(app.ui.get_keybind_chord_blocked());
    assert!(!app.ui.get_keybind_editor_ready());
}

/// A bare chord and the same chord in a submap are different bindings: only the
/// shared layer can conflict, so the bare binding reports no peers.
#[test]
fn keybind_conflicts_ignore_other_submaps() {
    let app = TestApp::new(
        "keybind-conflict-layers",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Mod+K\" = \"spawn root\"\n\n\
         [keybinds.\"submap[resize],Mod+K\"]\naction = \"spawn resize\"\n\n\
         [keybinds.\"submap[resize],Super+K\"]\naction = \"spawn resize two\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert_eq!(app.ui.get_keybinds().row_count(), 3);
    let conflicts = |chord: &str| {
        app.ui
            .get_keybinds()
            .iter()
            .find(|row| row.chord.as_str() == chord)
            .unwrap_or_else(|| panic!("missing row {chord:?}"))
            .conflict
    };
    assert!(
        !conflicts("Mod+K"),
        "a bare chord must not conflict with a submap binding"
    );
    assert!(conflicts("submap[resize],Mod+K"));
    assert!(conflicts("submap[resize],Super+K"));

    open_keybind(&app, "Mod+K");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        0,
        "the bare binding has no peer in its own layer"
    );
    assert!(app.ui.get_keybind_conflict_detail().is_empty());
    assert!(keybind_conflict_panel(&app).is_none());

    back_to_keybinds(&app);
    open_keybind(&app, "submap[resize],Mod+K");
    let source = vespera::app::shorten_path(&app.config);
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        1,
        "only the peer in the same resize layer conflicts"
    );
    assert_eq!(
        app.ui.get_keybind_conflict_detail().as_str(),
        format!("submap[resize],Super+K · resize · {source} · spawn resize two")
    );
    let detail = app.ui.get_keybind_conflict_detail();
    assert!(
        !detail.contains("Mod+K · "),
        "the bare binding leaked into the resize layer's peers: {detail}"
    );
}

/// Only a strict `submap[NAME]` prefix is a layer. A malformed prefix such as
/// `submap [resize],K` stays part of a default-layer chord, so it never conflicts
/// with the real `submap[resize],K` binding.
#[test]
fn keybind_conflicts_require_a_strict_submap_prefix() {
    let app = TestApp::new(
        "keybind-conflict-strict-submap",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"submap[resize],K\" = \"spawn resize\"\n\"submap [resize],K\" = \"spawn default\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert_eq!(app.ui.get_keybinds().row_count(), 2);
    let conflicts = |chord: &str| {
        app.ui
            .get_keybinds()
            .iter()
            .find(|row| row.chord.as_str() == chord)
            .unwrap_or_else(|| panic!("missing row {chord:?}"))
            .conflict
    };
    assert!(
        !conflicts("submap[resize],K"),
        "the strict prefix binding has no peer"
    );
    assert!(
        !conflicts("submap [resize],K"),
        "a malformed prefix must not be treated as the resize layer"
    );

    open_keybind(&app, "submap[resize],K");
    assert_eq!(app.ui.get_keybind_detail_submap().as_str(), "resize");
    assert_eq!(app.ui.get_keybind_conflict_count(), 0);
    assert!(keybind_conflict_panel(&app).is_none());

    back_to_keybinds(&app);
    open_keybind(&app, "submap [resize],K");
    assert_eq!(
        app.ui.get_keybind_detail_submap().as_str(),
        "",
        "a malformed prefix is part of the default-layer chord"
    );
    assert_eq!(app.ui.get_keybind_conflict_count(), 0);
    assert!(keybind_conflict_panel(&app).is_none());
}

/// Umbriel parses keysyms case-insensitively and stores the lowered keysym, so
/// `Super+K` and `Super+k` are one binding; modifier names and order still fold,
/// so two spellings of the shifted K conflict.
#[test]
fn keybind_conflicts_lowercase_keysyms_and_normalize_modifiers() {
    let app = TestApp::new(
        "keybind-conflict-keysym-case",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+K\" = \"spawn upper\"\n\"Super+k\" = \"spawn lower\"\n\"Super+Shift+K\" = \"spawn shifted\"\n\"SHIFT+super+K\" = \"spawn shifted alias\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    assert_eq!(app.ui.get_keybinds().row_count(), 4);
    let conflicts = |chord: &str| {
        app.ui
            .get_keybinds()
            .iter()
            .find(|row| row.chord.as_str() == chord)
            .unwrap_or_else(|| panic!("missing row {chord:?}"))
            .conflict
    };
    assert!(conflicts("Super+K"), "K and k are the same lowered keysym");
    assert!(conflicts("Super+k"), "K and k are the same lowered keysym");
    assert!(
        conflicts("Super+Shift+K"),
        "modifier names and order are normalized"
    );
    assert!(
        conflicts("SHIFT+super+K"),
        "modifier names and order are normalized"
    );

    let source = vespera::app::shorten_path(&app.config);
    open_keybind(&app, "Super+k");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        1,
        "the lowercase keysym should conflict with the uppercase spelling"
    );
    assert_eq!(
        app.ui.get_keybind_conflict_detail().as_str(),
        format!("Super+K · - · {source} · spawn upper")
    );
    assert!(
        keybind_conflict_panel(&app).is_some(),
        "the conflict panel should be mounted for a keysym-case peer"
    );

    back_to_keybinds(&app);
    open_keybind(&app, "Super+Shift+K");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        1,
        "the other shifted spelling should conflict after modifier normalization"
    );
    assert_eq!(
        app.ui.get_keybind_conflict_detail().as_str(),
        format!("SHIFT+super+K · - · {source} · spawn shifted alias")
    );
    let detail = app.ui.get_keybind_conflict_detail();
    assert!(
        !detail.contains("Super+k · ") && !detail.contains("Super+K · "),
        "an unshifted or lowercase binding leaked into the shifted peers: {detail}"
    );
}

/// A long conflict list scrolls inside a capped body, so the detail page's
/// actions stay reachable at the minimum window.
#[test]
fn keybind_conflict_panel_handles_many_peers_at_minimum_window() {
    // Four distinct raw keys (TOML keys are case-sensitive) all normalize to
    // `super+2` in the default layer.
    let app = TestApp::new(
        "keybind-conflict-many",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Mod+2\" = \"spawn alpha\"\n\"Super+2\" = \"spawn bravo\"\n\"super+2\" = \"spawn charlie\"\n\"MOD+2\" = \"spawn delta\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Mod+2");
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        3,
        "the other three raw keys normalize to the selected chord"
    );
    let detail = app.ui.get_keybind_conflict_detail().to_string();
    assert_eq!(detail.lines().count(), 3, "one line per peer: {detail:?}");
    for chord in ["Super+2", "super+2", "MOD+2"] {
        assert!(
            detail.contains(&format!("{chord} · - · ")),
            "missing peer {chord:?} in {detail:?}"
        );
    }
    let header = find_accessible_text(
        &app,
        "3 conflicts: these bindings use the same chord after normalization.",
    )
    .expect("the conflict header should be announced");

    let panel = keybind_conflict_panel(&app).expect("the conflict panel should be mounted");
    let panel_position = panel.absolute_position();
    let panel_size = panel.size();
    let window_height = logical_window_size(&app).1;

    let body = find_accessible_text(&app, &format!("Conflicting bindings: {detail}"))
        .expect("the conflict lines should be announced");
    let scroll = panel
        .query_descendants()
        .match_type_name("FlatScrollView")
        .find_first()
        .expect("the peer list should live in a scroll view");
    assert!(
        header.absolute_position().y < body.absolute_position().y,
        "the header should render above the peer lines"
    );

    // 72 px of peer lines plus the header, padding, and border never exceed a
    // small constant; the exact chrome is derived from the theme tokens.
    assert!(
        panel_size.height <= 72.0 + 64.0,
        "the panel body should stay within the 72 px cap plus chrome: {}",
        panel_size.height
    );
    assert!(
        scroll.size().height <= 72.5,
        "the peer list viewport should be capped at 72 px: {}",
        scroll.size().height
    );
    assert!(
        body.size().height > scroll.size().height,
        "the peer list should overflow and scroll: body {} <= scroll {}",
        body.size().height,
        scroll.size().height
    );
    assert!(
        panel_position.y + panel_size.height <= window_height + 0.5,
        "the conflict panel extends below the window: {}",
        panel_position.y + panel_size.height
    );

    for label in ["Change action", "Change chord", "Delete Mod+2"] {
        let button = app
            .find_button_opt(label)
            .unwrap_or_else(|| panic!("action button {label:?} is missing"));
        let position = button.absolute_position();
        let size = button.size();
        assert!(
            position.y >= panel_position.y + panel_size.height - 0.5,
            "action button {label:?} should sit below the conflict panel"
        );
        assert!(
            position.y + size.height <= window_height + 0.5,
            "action button {label:?} extends below the window: {}",
            position.y + size.height
        );
    }
}

/// Regression: the keybind row's `Conflict` badge must not reserve width while
/// it is hidden, so a non-conflicting row leaves its eliding action text
/// strictly more room than a conflicting one. Slint keeps a hidden `visible:`
/// badge's width inside a horizontal layout; rendering it with `if` is what
/// frees the space.
#[test]
fn keybind_conflict_badge_does_not_reserve_width() {
    let app = TestApp::new(
        "keybind-badge",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Mod+K\" = \"spawn alpha\"\n\"Mod+J\" = \"spawn bravo\"\n",
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    let conflict_of = |chord: &str| {
        app.ui
            .get_keybinds()
            .iter()
            .find(|row| row.chord.as_str() == chord)
            .unwrap_or_else(|| panic!("missing keybind row {chord:?}"))
            .conflict
    };
    let action_width = |chord: &str, action: &str| {
        keybind_row(&app, chord)
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label(action)
            .find_first()
            .unwrap_or_else(|| panic!("the {chord:?} action text {action:?} is not exposed"))
            .size()
            .width
    };
    let badge_count = |app: &TestApp| {
        ElementQuery::from_root(&app.ui)
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("Conflict")
            .find_all()
            .len()
    };

    assert!(
        !conflict_of("Mod+K"),
        "the fixture binding conflicts already"
    );
    assert!(
        !conflict_of("Mod+J"),
        "the fixture binding conflicts already"
    );
    assert_eq!(badge_count(&app), 0, "no row should show a Conflict badge");
    let clean_width = action_width("Mod+K", "spawn alpha");

    // Giving two same-layer bindings the same normalized chord is the smallest
    // conflict seed: `Mod+J` becomes `Super+K`, which matches `Mod+K`.
    open_keybind(&app, "Mod+J");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);
    back_to_keybinds(&app);

    assert!(
        conflict_of("Mod+K"),
        "the renamed peer did not mark Mod+K as conflicting"
    );
    assert_eq!(
        badge_count(&app),
        2,
        "both peers should show a Conflict badge"
    );
    let conflict_width = action_width("Mod+K", "spawn alpha");

    assert!(
        clean_width > conflict_width,
        "the hidden Conflict badge reserves {:.1} px of the keybind row: non-conflict \
         action width {clean_width}, conflict action width {conflict_width}",
        conflict_width - clean_width
    );
}

/// Closing the detail page drops the conflict model, so a stale panel cannot
/// affect the list page.
#[test]
fn keybind_conflict_detail_clears_when_the_detail_closes() {
    let app = TestApp::new(
        "keybind-conflict-close",
        KEYBIND_CONFLICT_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Mod+2");
    assert!(app.ui.get_keybind_conflict_count() > 0);
    assert!(!app.ui.get_keybind_conflict_detail().is_empty());
    assert!(keybind_conflict_panel(&app).is_some());

    back_to_keybinds(&app);
    assert_eq!(
        app.ui.get_keybind_conflict_count(),
        0,
        "the conflict count should clear with the detail page"
    );
    assert!(
        app.ui.get_keybind_conflict_detail().is_empty(),
        "the conflict detail should clear with the detail page"
    );
    assert!(keybind_conflict_panel(&app).is_none());
}

#[test]
fn renaming_a_table_binding_shows_source_values_and_reverts_field_edits() {
    let app = TestApp::new(
        "keybind-rename-source",
        "[general]\nmod_key = \"Super\"\n\n[keybinds.\"Super+Q\"]\naction = \"close-window\"\nrepeat = true\ncooldown_ms = 250\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);
    open_keybind(&app, "Super+Q");
    settle(300);

    app.find_group_header("Advanced · Super+Q");
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the source table's Repeat value was not shown"
    );
    assert_eq!(
        app.find_text_input("Cooldown")
            .accessible_value()
            .as_deref(),
        Some("250"),
        "the source table's Cooldown value was not shown"
    );
    assert_eq!(
        detail_badge_count(&app, "Default"),
        0,
        "a configured source field must not show a Default badge"
    );

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+Shift+Q");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);

    let hint = app.ui.get_keybind_detail_hint();
    assert!(
        hint.starts_with("Pending binding for Super+Shift+Q."),
        "unexpected rename hint: {hint:?}"
    );
    assert!(
        hint.contains("Table-form options for Super+Shift+Q."),
        "the pending rename lost its table-form wording: {hint:?}"
    );
    app.find_group_header("Advanced · Super+Shift+Q");
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the pending rename fell back to the default Repeat value"
    );
    assert_eq!(
        app.find_text_input("Cooldown")
            .accessible_value()
            .as_deref(),
        Some("250"),
        "the pending rename fell back to the default Cooldown value"
    );
    assert_eq!(
        detail_badge_count(&app, "Default"),
        0,
        "the pending rename must report the source's configured fields, not Default"
    );

    app.find_switch("Repeat").invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(false),
        "toggling Repeat after a rename did not take effect"
    );
    assert!(app.ui.get_dirty());
    assert_eq!(
        detail_badge_count(&app, "Preview"),
        1,
        "the pending field edit should show a Preview badge"
    );

    app.find_button("Reset Repeat")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the row reset did not restore the source's Repeat value"
    );
    assert_eq!(
        detail_badge_count(&app, "Preview"),
        0,
        "the row reset left the field edit pending"
    );
    assert!(
        app.ui
            .get_keybind_detail_hint()
            .starts_with("Pending binding for Super+Shift+Q."),
        "the row reset discarded the pending rename"
    );
    assert!(
        app.ui.get_dirty(),
        "the pending rename should still be dirty"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let keybinds = saved.get("keybinds").unwrap().as_table().unwrap();
    let renamed = keybinds.get("Super+Shift+Q").unwrap();
    assert_eq!(
        renamed.get("repeat").and_then(toml::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        renamed.get("cooldown_ms").and_then(toml::Value::as_integer),
        Some(250)
    );
    assert!(!keybinds.contains_key("Super+Q"));
}

/// Deletes `Super+Q`, then renames `Super+W` onto that chord through the UI.
fn rename_onto_a_deleted_chord(app: &TestApp) {
    open_keybind(app, "Super+Q");
    settle(200);
    app.find_button("Delete Super+Q")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        !app.ui
            .get_keybinds()
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+Q"),
        "the deleted binding is still listed"
    );

    open_keybind(app, "Super+W");
    settle(200);
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+Q");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);
}

#[test]
fn renaming_into_a_deleted_chord_shows_the_binding_and_detail() {
    let app = TestApp::new(
        "keybind-rename-deleted",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    rename_onto_a_deleted_chord(&app);

    let keybinds = app.ui.get_keybinds();
    assert!(
        keybinds.iter().any(|binding| {
            binding.chord.as_str() == "Super+Q" && binding.action.as_str() == "spawn foot"
        }),
        "the renamed binding is missing from the list"
    );
    assert!(
        !keybinds
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+W"),
        "the source binding is still listed after the rename"
    );
    assert!(
        !app.ui.get_keybind_detail_hint().is_empty(),
        "the detail panel lost its hint after renaming into a deleted chord"
    );
    assert!(
        app.ui.get_groups().row_count() > 0,
        "the detail panel should show the renamed binding's fields"
    );
    assert!(
        keybind_detail_scroll(&app).is_some(),
        "the detail panel is missing after renaming into a deleted chord"
    );
    assert!(
        app.ui.get_keybind_detail_open(),
        "renaming into a deleted chord should stay on the detail page"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+Q",
        "the breadcrumb should follow the renamed chord"
    );
}

/// Regression for the save half of the delete-then-rename flow: once the
/// destination is deleted pending, a rename onto it must replace the saved
/// entry instead of failing with "already exists".
#[test]
fn saving_a_rename_into_a_deleted_chord_replaces_the_saved_entry() {
    let app = TestApp::new(
        "keybind-rename-deleted-save",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    rename_onto_a_deleted_chord(&app);

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        app.ui.get_error_message().is_empty(),
        "Save failed: {}",
        app.ui.get_error_message()
    );
    let text = std::fs::read_to_string(&app.config).unwrap();
    let keybind_section = text
        .split_once("[keybinds]\n")
        .map(|(_, section)| section)
        .expect("[keybinds] section");
    assert_eq!(
        keybind_section,
        "# Vespera: wrote keybind Super+Q; hand edits are welcome.\n\"Super+Q\" = \"spawn foot\"\n",
        "the saved keybinds section should contain exactly the renamed entry"
    );
    let saved: toml::Value = toml::from_str(&text).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+Q").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert!(!bindings.contains_key("Super+W"));
}

#[test]
fn renaming_into_a_shadowed_deleted_chord_replaces_both_file_copies() {
    let app = TestApp::with_files(
        "keybind-rename-shadowed",
        "[include]\nfiles = [\"keys.toml\"]\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n",
        KEYBIND_DETAIL_SCHEMA,
        &[(
            "keys.toml",
            "[keybinds]\n\"Super+Q\" = \"spawn terminal\"\n\"Super+W\" = \"spawn foot\"\n",
        )],
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);
    assert_eq!(
        app.ui.get_keybinds().row_count(),
        2,
        "the merged list should start with the shadowing Super+Q and Super+W"
    );

    open_keybind(&app, "Super+Q");
    settle(200);
    app.find_button("Delete Super+Q")
        .invoke_accessible_default_action();
    settle(300);

    open_keybind(&app, "Super+W");
    settle(200);
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+Q");
    assert!(
        !app.ui.get_keybind_chord_blocked(),
        "the pending delete should allow the shadowed chord: {}",
        app.ui.get_keybind_chord_warning()
    );
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);

    let keybinds = app.ui.get_keybinds();
    assert_eq!(
        keybinds.row_count(),
        1,
        "the merged list should keep exactly one binding"
    );
    let binding = keybinds.row_data(0).unwrap();
    assert_eq!(binding.chord.as_str(), "Super+Q");
    assert_eq!(binding.action.as_str(), "spawn foot");
    assert!(
        !keybinds
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+W"),
        "the source chord survived the rename"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        app.ui.get_error_message().is_empty(),
        "Save failed: {}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty(), "Save left the app dirty");

    let main_text = std::fs::read_to_string(&app.config).unwrap();
    let main: toml::Value = toml::from_str(&main_text).unwrap();
    assert!(
        main.get("keybinds")
            .and_then(toml::Value::as_table)
            .and_then(|table| table.get("Super+Q"))
            .is_none(),
        "config.toml still defines Super+Q after the shadowed delete: {main_text}"
    );

    let keys_path = app.config.parent().unwrap().join("keys.toml");
    let keys_text = std::fs::read_to_string(&keys_path).unwrap();
    let keys: toml::Value = toml::from_str(&keys_text).unwrap();
    let bindings = keys
        .get("keybinds")
        .and_then(toml::Value::as_table)
        .expect("keys.toml keybinds table");
    assert_eq!(
        bindings.len(),
        1,
        "keys.toml should keep exactly one binding: {keys_text}"
    );
    assert_eq!(
        bindings.get("Super+Q").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert!(
        !keys_text.contains("Super+W"),
        "the old chord survived in keys.toml: {keys_text}"
    );
    assert!(
        !keys_text.contains("spawn terminal"),
        "the shadowed action survived in keys.toml: {keys_text}"
    );
}

#[test]
fn deleting_a_binding_only_clears_the_detail_panel_and_actions() {
    let app = TestApp::new(
        "keybind-delete-only",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n\"Super+W\" = \"spawn foot\"\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Super+Q");
    settle(200);
    app.find_button("Delete Super+Q")
        .invoke_accessible_default_action();
    settle(300);

    assert!(
        !app.ui
            .get_keybinds()
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+Q"),
        "the deleted binding is still listed"
    );
    assert!(
        app.ui
            .get_keybinds()
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+W"),
        "deleting one binding removed an unrelated one"
    );
    assert_eq!(
        app.ui.get_groups().row_count(),
        0,
        "a lone delete should not leave detail rows behind"
    );
    assert!(
        app.ui.get_keybind_detail_hint().is_empty(),
        "a lone delete should not leave a detail hint"
    );
    assert!(
        keybind_detail_scroll(&app).is_none(),
        "a lone delete should hide the detail scroll view"
    );
    assert!(
        !app.ui.get_keybind_detail_open(),
        "deleting the selected binding should return to the list page"
    );
    assert!(
        app.find_button_opt("New keybind").is_some(),
        "the list page should be showing after the delete"
    );
    assert!(
        app.find_button_opt("Back to keybinds").is_none(),
        "a lone delete left the detail page mounted"
    );
    assert!(
        app.find_text_input_opt("Search keybinds").is_some(),
        "the list page should show its search field after the delete"
    );
    assert!(
        app.find_button_opt("Change action").is_none(),
        "a lone delete left an orphan Change action button"
    );
    assert!(
        app.find_button_opt("Change chord").is_none(),
        "a lone delete left an orphan Change chord button"
    );
}

/// Add a pending binding, delete the saved binding at another chord, then
/// re-key the pending add onto the deleted chord. The detail panel must stay
/// present and Save must write exactly one entry.
#[test]
fn pending_add_rekeyed_into_a_deleted_chord_keeps_the_detail_and_saves_once() {
    let app = TestApp::new(
        "keybind-add-rekey-deleted",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Q\" = \"close-window\"\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    add_keybind(&app, "Super+W", "spawn foot");
    assert!(
        keybind_detail_scroll(&app).is_some(),
        "the pending add should keep its detail panel"
    );
    assert!(
        app.ui
            .get_keybind_detail_hint()
            .starts_with("Pending binding for Super+W."),
        "unexpected pending-add hint: {:?}",
        app.ui.get_keybind_detail_hint()
    );

    back_to_keybinds(&app);
    open_keybind(&app, "Super+Q");
    settle(200);
    app.find_button("Delete Super+Q")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        app.ui.get_keybind_detail_hint().is_empty(),
        "the deleted saved binding should not keep a detail hint"
    );
    assert!(
        !app.ui.get_keybind_detail_open(),
        "deleting the saved binding should return to the list"
    );
    assert!(
        app.ui
            .get_keybinds()
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+W"),
        "deleting the saved binding dropped the pending add"
    );

    open_keybind(&app, "Super+W");
    settle(200);
    assert!(
        keybind_detail_scroll(&app).is_some(),
        "selecting the pending add should show its detail panel"
    );

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+Q");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);

    assert!(
        app.ui.get_keybinds().iter().any(|binding| {
            binding.chord.as_str() == "Super+Q" && binding.action.as_str() == "spawn foot"
        }),
        "the re-keyed pending add is missing from the list"
    );
    assert!(
        !app.ui
            .get_keybinds()
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+W"),
        "the pending add still uses its old chord"
    );
    assert!(
        keybind_detail_scroll(&app).is_some(),
        "the re-keyed pending add lost its detail panel"
    );
    assert!(
        !app.ui.get_keybind_detail_hint().is_empty(),
        "the re-keyed pending add lost its detail hint"
    );
    assert!(
        app.ui.get_keybind_detail_open(),
        "the re-keyed pending add should stay on the detail page"
    );
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+Q"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        app.ui.get_error_message().is_empty(),
        "Save failed: {}",
        app.ui.get_error_message()
    );
    let text = std::fs::read_to_string(&app.config).unwrap();
    let saved: toml::Value = toml::from_str(&text).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.len(),
        1,
        "the saved keybinds table should contain exactly one entry: {text}"
    );
    assert_eq!(
        bindings.get("Super+Q").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert!(
        !text.contains("Super+W"),
        "the old pending-add chord survived the save: {text}"
    );
    assert!(
        !text.contains("close-window"),
        "the deleted saved action survived the save: {text}"
    );
}

#[test]
fn renaming_back_to_the_source_keeps_a_pending_field_edit() {
    let app = TestApp::new(
        "keybind-rename-back",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+W\" = \"close-window\"\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Keybinds");
    settle(300);

    open_keybind(&app, "Super+W");
    settle(200);
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+Shift+Q");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(300);

    app.find_switch("Repeat").invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the field edit on the renamed binding did not take effect"
    );
    assert!(app.ui.get_dirty());

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    settle(200);
    app.type_into("Chord", "Super+W");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    settle(400);

    assert!(
        app.ui
            .get_keybind_detail_hint()
            .starts_with("Table-form options for Super+W."),
        "the rename-back hint is {hint:?}",
        hint = app.ui.get_keybind_detail_hint()
    );
    assert_eq!(
        app.find_switch("Repeat").accessible_checked(),
        Some(true),
        "the rename-back discarded the pending field edit"
    );
    assert_eq!(
        detail_badge_count(&app, "Preview"),
        1,
        "the rename-back should still have a pending field edit"
    );
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(300);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    let binding = bindings.get("Super+W").unwrap().as_table().unwrap();
    assert_eq!(
        binding.get("action").and_then(toml::Value::as_str),
        Some("close-window")
    );
    assert_eq!(
        binding.get("repeat").and_then(toml::Value::as_bool),
        Some(true),
        "Save dropped the field edit kept across the rename-back"
    );
    assert!(!bindings.contains_key("Super+Shift+Q"));
}

#[test]
fn change_chord_renames_existing_binding_and_saves() {
    let app = TestApp::new(
        "keybind-rename",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Return\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+Return");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_rename());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "Super+Return");

    app.type_into("Chord", "Super+T");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    let keybinds = app.ui.get_keybinds();
    assert!(keybinds.iter().any(|binding| {
        binding.chord.as_str() == "Super+T" && binding.action.as_str() == "spawn kitty"
    }));
    assert!(
        !keybinds
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+Return")
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+T").and_then(toml::Value::as_str),
        Some("spawn kitty")
    );
    assert!(!bindings.contains_key("Super+Return"));
}

#[test]
fn change_chord_refuses_an_existing_chord() {
    let app = TestApp::new(
        "keybind-rename-conflict",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+Return\" = \"spawn kitty\"\n\"Super+T\" = \"spawn foot\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+Return");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+T");

    assert!(app.ui.get_keybind_chord_blocked());
    assert!(!app.ui.get_keybind_rename_ready());
    assert!(
        app.ui
            .get_keybind_chord_warning()
            .as_str()
            .contains("already bound")
    );

    app.ui.invoke_commit_keybind_rename();
    assert!(app.ui.get_keybind_editor_open());
    assert!(
        app.ui
            .get_error_message()
            .as_str()
            .contains("already bound")
    );
    assert_eq!(app.ui.get_keybinds().row_count(), 2);
}

#[test]
fn change_chord_renames_a_pending_new_binding() {
    let app = TestApp::new(
        "keybind-rename-pending",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+T");
    app.type_into("Action", "spawn foot");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+Y");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    assert_eq!(keybinds.iter().next().unwrap().chord.as_str(), "Super+Y");

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+Y").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert!(!bindings.contains_key("Super+T"));
}

#[test]
fn changing_action_after_rename_keeps_the_new_chord() {
    let app = TestApp::new(
        "keybind-rename-action",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();

    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "layout-set scrolling"
    );
    app.click_action("close-window");
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+K").and_then(toml::Value::as_str),
        Some("close-window")
    );
    assert!(!bindings.contains_key("Super+L"));
}

#[test]
fn renaming_after_an_action_change_keeps_the_new_action() {
    let app = TestApp::new(
        "keybind-rename-after-action",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("close-window");

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+K").and_then(toml::Value::as_str),
        Some("close-window")
    );
    assert!(!bindings.contains_key("Super+L"));
}

#[test]
fn changing_action_after_rename_keeps_table_fields() {
    let app = TestApp::new(
        "keybind-rename-table",
        "[general]\nmod_key = \"Super\"\n\n[keybinds.\"Super+L\"]\n# keep my keybind\naction = \"layout-set scrolling\"\nrepeat = true\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    assert_eq!(
        app.ui.get_keybind_breadcrumb().as_str(),
        "Keybinds / Super+K"
    );

    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("spawn <cmd...>");
    app.type_into("Cmd (required)", "foot");
    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(
        app.ui.get_keybind_detail_open(),
        "Update binding should return to the detail page"
    );
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("# keep my keybind"),
        "the keybind comment was not preserved: {text}"
    );
    let saved: toml::Value = toml::from_str(&text).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    let binding = bindings.get("Super+K").unwrap().as_table().unwrap();
    assert_eq!(
        binding.get("action").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert_eq!(
        binding.get("repeat").and_then(toml::Value::as_bool),
        Some(true)
    );
    assert!(!bindings.contains_key("Super+L"));
}

#[test]
fn changing_the_chord_again_retargets_the_pending_rename() {
    let app = TestApp::new(
        "keybind-rename-again",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+J");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+J").and_then(toml::Value::as_str),
        Some("layout-set scrolling")
    );
    assert!(!bindings.contains_key("Super+K"));
    assert!(!bindings.contains_key("Super+L"));
}

#[test]
fn renaming_back_to_the_original_chord_clears_the_pending_rename() {
    let app = TestApp::new(
        "keybind-rename-back",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    assert!(app.ui.get_dirty());

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+L");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let keybinds = app.ui.get_keybinds();
    assert!(
        keybinds
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+L")
    );
    assert!(
        !keybinds
            .iter()
            .any(|binding| binding.chord.as_str() == "Super+K")
    );
}

#[test]
fn deleting_a_renamed_binding_removes_the_saved_entry() {
    let app = TestApp::new(
        "keybind-rename-delete",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change chord")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+K");
    app.find_button("Rename binding")
        .invoke_accessible_default_action();
    app.find_button("Delete Super+K")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert!(
        saved
            .get("keybinds")
            .and_then(toml::Value::as_table)
            .is_none_or(toml::Table::is_empty)
    );
}

#[test]
fn catalog_free_text_argument_composes_adds_and_saves() {
    let app = TestApp::new(
        "catalog-free-text",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    assert!(!app.ui.get_keybind_editor_open());
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_is_new());

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    assert_eq!(app.ui.get_action_composer_name().as_str(), "spawn");
    assert_eq!(
        app.ui.get_action_composer_usage().as_str(),
        "spawn <cmd...>"
    );
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let cmd = args.row_data(0).unwrap();
    assert_eq!(cmd.name.as_str(), "cmd");
    assert_eq!(cmd.label.as_str(), "Cmd");
    assert_eq!(cmd.placeholder.as_str(), "<cmd...>");
    assert!(cmd.required);
    assert_eq!(cmd.options.row_count(), 0);
    assert!(!app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_action_composer_apply_label().as_str(),
        "Use action"
    );
    assert!(
        app.ui
            .get_action_composer_hint()
            .contains("Fill the required arguments")
    );
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn");

    app.type_into("Cmd (required)", "kitty --single-instance");
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "spawn kitty --single-instance"
    );
    assert_eq!(
        app.ui.get_action_composer_hint().as_str(),
        "Will use: spawn kitty --single-instance"
    );

    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("spawn kitty --single-instance")
    );

    app.type_into("Chord", "Super+Return");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+Return"))
            .and_then(toml::Value::as_str),
        Some("spawn kitty --single-instance")
    );
}

#[test]
fn catalog_choice_presets_update_a_selected_binding() {
    let app = TestApp::new(
        "catalog-choice",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    keybind_search(&app, "layout");
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_keybind_editor_is_new());
    assert_eq!(
        app.find_text_input("Chord").accessible_value().as_deref(),
        Some("Super+L"),
        "the change-action editor must render the bound chord in its Chord field"
    );

    app.click_action("layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>");
    assert!(app.ui.get_action_composer_open());
    assert_eq!(app.ui.get_action_composer_name().as_str(), "layout-set");
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let value = args.row_data(0).unwrap();
    assert_eq!(value.name.as_str(), "value");
    assert_eq!(value.label.as_str(), "Value");
    assert_eq!(value.value.as_str(), "scrolling");
    assert!(value.required);
    let options: Vec<String> = (0..value.options.row_count())
        .map(|index| value.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        options,
        ["scrolling", "dwindle", "master", "stacking", "toggle"].map(str::to_string)
    );
    assert!(
        !options.iter().any(|option| option == "Custom…"),
        "choice groups must not offer the custom sentinel"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_action_composer_apply_label().as_str(),
        "Update binding"
    );

    app.find_combobox("Value (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "dwindle"
    );
    assert_eq!(
        app.find_combobox("Value (required)")
            .accessible_value()
            .as_deref(),
        Some("dwindle")
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "layout-set dwindle"
    );

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert_eq!(
        app.ui.get_keybind_query().as_str(),
        "layout",
        "Update binding must keep the active filter"
    );
    assert_eq!(
        app.ui.get_keybind_filter_summary().as_str(),
        "1 of 1 binding"
    );
    assert!(app.ui.get_keybind_detail_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+L"))
            .and_then(toml::Value::as_str),
        Some("layout-set dwindle")
    );
}

#[test]
fn catalog_live_argument_presets_block_until_chosen() {
    let app = TestApp::new(
        "catalog-live",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    // Two windows keep the accessible increment meaningful: the first step
    // selects a real ordering, while composer rows can also step a single option.
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal"},{"id":"win-2","app_id":"foot","title":"Notes"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_is_new());

    app.click_action("window-focus <window-id>");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let window = args.row_data(0).unwrap();
    assert_eq!(window.label.as_str(), "Window id");
    assert_eq!(window.value.as_str(), "");
    assert_eq!(window.placeholder.as_str(), "<window-id>");
    let options: Vec<String> = (0..window.options.row_count())
        .map(|index| window.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(options, ["win-1", "win-2", "Custom…"].map(str::to_string));
    assert!(!app.ui.get_action_composer_ready());
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "window-focus");

    app.ui.invoke_apply_action_args();
    assert!(app.ui.get_action_composer_open());
    assert!(!app.ui.get_error_message().is_empty());
    assert!(!app.ui.get_dirty());

    app.find_combobox("Window id (required)")
        .invoke_accessible_increment_action();
    assert!(app.ui.get_error_message().is_empty());
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "win-1"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "window-focus win-1"
    );

    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("window-focus win-1")
    );
}

#[test]
fn catalog_single_option_preset_can_be_selected() {
    let app = TestApp::new(
        "catalog-single-option",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-only","app_id":"kitty","title":"Terminal"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("window-focus <window-id>");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let window = args.row_data(0).unwrap();
    assert_eq!(window.label.as_str(), "Window id");
    assert_eq!(window.value.as_str(), "");
    let options: Vec<String> = (0..window.options.row_count())
        .map(|index| window.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(options, ["win-only", "Custom…"].map(str::to_string));
    assert!(!app.ui.get_action_composer_ready());
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "window-focus");

    app.find_combobox("Window id (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "win-only"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "window-focus win-only"
    );

    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("window-focus win-only")
    );
}

#[test]
fn catalog_optional_argument_can_be_blank() {
    let app = TestApp::new(
        "catalog-optional",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name":"DP-1"},{"name":"DP-2"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("screencast-set-output [<output>]");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let output = args.row_data(0).unwrap();
    assert_eq!(output.label.as_str(), "Output");
    assert!(!output.required);
    assert_eq!(output.value.as_str(), "");
    assert_eq!(output.placeholder.as_str(), "optional");
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "screencast-set-output"
    );
    assert_eq!(
        app.ui.get_action_composer_hint().as_str(),
        "Will use: screencast-set-output"
    );

    app.find_combobox("Output")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Output").accessible_value().as_deref(),
        Some("DP-1")
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "screencast-set-output DP-1"
    );

    app.find_button("Cancel action arguments")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_dirty());
}

#[test]
fn catalog_option_style_argument_preserves_its_flag() {
    let app = TestApp::new(
        "catalog-option-style",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name":"DP-1"},{"name":"DP-2"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("workspace-switch <workspace> [--output <output>]");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 2);

    let workspace = args.row_data(0).unwrap();
    assert_eq!(workspace.label.as_str(), "Workspace");
    assert!(workspace.required);
    assert_eq!(workspace.value.as_str(), "");
    let workspace_options: Vec<String> = (0..workspace.options.row_count())
        .map(|index| workspace.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        workspace_options,
        ["main", "social", "game", "Custom…"].map(str::to_string)
    );

    let output = args.row_data(1).unwrap();
    assert_eq!(output.label.as_str(), "Output");
    assert!(!output.required);
    assert_eq!(output.placeholder.as_str(), "--output <output>");
    assert_eq!(output.value.as_str(), "");
    let output_options: Vec<String> = (0..output.options.row_count())
        .map(|index| output.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        output_options,
        ["DP-1", "DP-2", "Custom…"].map(str::to_string)
    );

    assert_eq!(app.ui.get_new_keybind_action().as_str(), "workspace-switch");
    assert!(!app.ui.get_action_composer_ready());
    assert!(
        app.ui
            .get_action_composer_hint()
            .contains("Fill the required arguments")
    );

    app.find_combobox("Workspace (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "main"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch main"
    );

    app.find_combobox("Output")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(1).unwrap().value.as_str(),
        "DP-1"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch main --output DP-1"
    );

    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("workspace-switch main --output DP-1")
    );
}

#[test]
fn catalog_composer_and_editor_close_on_section_and_refresh() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "keybinds.<name>", "type": "string", "default": ""},
            {"path": "general.mod_key", "type": "enum", "values": ["Super", "Alt"], "default": "Super"},
            {"path": "appearance.rounded_corners", "type": "bool", "default": false}
        ]
    }"#;
    let app = TestApp::new(
        "catalog-composer-close",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.click_sidebar("Appearance");
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    app.click_sidebar("Keybinds");

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "refresh must remove the old catalog search"
    );
    assert!(
        catalog_heading(&app).is_none() && app.find_text_input_opt("Action").is_none(),
        "refresh must remove the editor and its catalog"
    );
}

#[test]
fn catalog_hides_while_the_composer_is_open() {
    let app = TestApp::new(
        "catalog-hidden",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    assert!(!app.ui.get_keybind_editor_open());
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "browse mode must not render the old catalog search"
    );
    assert!(
        catalog_heading(&app).is_none() && app.find_text_input_opt("Action").is_none(),
        "browse mode must not render the catalog or its field"
    );

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert_merged_action_field(&app);

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    assert!(
        app.ui.get_keybind_editor_open(),
        "the editor must stay open while its argument composer is open"
    );
    assert_eq!(app.ui.get_keybind_editor_title().as_str(), "New keybind");
    assert!(
        app.ui
            .get_keybind_editor_hint()
            .contains("Choose an action"),
        "the editor hint must stay populated while composing: {:?}",
        app.ui.get_keybind_editor_hint()
    );
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "the old catalog search must stay gone while composing"
    );
    assert!(
        catalog_heading(&app).is_none(),
        "the catalog must be omitted, not merely hidden, while composing"
    );

    app.find_button("Cancel action arguments")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(
        catalog_heading(&app).is_some(),
        "cancelling must bring the catalog back"
    );

    app.find_button("Cancel new keybind")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "closing the editor must remove the old catalog search"
    );
    assert!(
        catalog_heading(&app).is_none() && app.find_text_input_opt("Action").is_none(),
        "closing the editor must remove the catalog"
    );
    assert!(app.find_button_opt("New keybind").is_some());
}

#[test]
fn catalog_action_without_arguments_still_applies_immediately() {
    let app = TestApp::new(
        "catalog-noargs",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert_eq!(
        app.find_text_input("Chord").accessible_value().as_deref(),
        Some("Super+L"),
        "the change-action editor must render the bound chord in its Chord field"
    );

    app.click_action("output-focus-next");
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    let keybinds = app.ui.get_keybinds();
    let binding = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("selected binding");
    assert_eq!(binding.action.as_str(), "output-focus-next");
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+L"))
            .and_then(toml::Value::as_str),
        Some("output-focus-next")
    );
}

/// The editor's Action field is both the catalog search box and the action
/// draft. New keybind and Change action share it; Rename and the closed editor
/// must not leave a separate "Find an action" search or a catalog behind.
#[test]
fn keybind_editor_merges_action_search_and_action_draft() {
    let app = TestApp::new(
        "keybind-merged-action-field",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    assert!(!app.ui.get_keybind_editor_open());
    assert!(
        catalog_heading(&app).is_none(),
        "the closed editor must not render the action catalog"
    );
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "the closed editor must not render a catalog search"
    );

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);
    assert!(
        catalog_heading(&app).is_some(),
        "New keybind must render the action catalog under its Action field"
    );
    app.find_button("Cancel new keybind")
        .invoke_accessible_default_action();

    open_keybind(&app, "Super+S");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert_eq!(
        keybind_action_field(&app).accessible_value().as_deref(),
        Some("spawn solo"),
        "Change action must prefill the bound action in the merged field"
    );
    assert!(
        app.find_text_input_opt("Chord").is_some(),
        "Change action must keep the Chord field beside the Action field"
    );
    assert!(
        app.find_button_opt("Record").is_none(),
        "Change action must not offer the New keybind Record button"
    );
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "Change action must not fall back to the old separate catalog search"
    );
    assert!(
        catalog_heading(&app).is_some(),
        "Change action must render the action catalog"
    );
    app.find_button("Cancel change action")
        .invoke_accessible_default_action();

    app.find_button("Change chord")
        .invoke_accessible_default_action();
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "Rename must not render a catalog search"
    );
    assert!(
        catalog_heading(&app).is_none(),
        "Rename must not render the action catalog"
    );
    app.find_button("Cancel change chord")
        .invoke_accessible_default_action();
    back_to_keybinds(&app);
    assert!(
        catalog_heading(&app).is_none(),
        "leaving the editor must remove the action catalog"
    );
    assert!(
        app.find_text_input_opt("Find an action").is_none(),
        "leaving the editor must remove the catalog search"
    );
}

/// Typing in the Action field re-filters the catalog on every edit. The match
/// is fuzzy: `wndfcs` is a subsequence of `window-focus`, not a substring, and
/// the same query excludes unrelated actions.
#[test]
fn keybind_editor_action_field_filters_the_catalog_fuzzily() {
    let app = TestApp::new(
        "keybind-action-field-fuzzy",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);
    assert!(
        action_names(&app).len() > 1,
        "the catalog must start with more than one action"
    );

    app.type_into("Action", "wf");
    settle(100);
    let fuzzy = action_names(&app);
    assert!(
        fuzzy.iter().any(|name| name == "window-focus"),
        "the fuzzy query \"wf\" must match window-focus, got {fuzzy:?}"
    );
    assert!(
        !fuzzy.iter().any(|name| name == "close-window"),
        "the fuzzy query \"wf\" must not match close-window, got {fuzzy:?}"
    );

    app.type_into("Action", "wndfcs");
    settle(100);
    assert_eq!(
        action_names(&app),
        ["window-focus"],
        "the subsequence query \"wndfcs\" must match only window-focus"
    );
    assert!(
        app.find_button_opt("window-focus <window-id>").is_some(),
        "the filtered catalog must render window-focus's row"
    );

    app.type_into("Action", "");
    settle(100);
    assert!(
        action_names(&app).len() > 1,
        "clearing the Action field must restore the whole catalog"
    );
}

/// The catalog filter is case-insensitive: an uppercase or mixed-case query
/// must match the lowercase action names, as the old substring filter did.
#[test]
fn keybind_editor_action_field_filters_case_insensitively() {
    let app = TestApp::new(
        "keybind-action-field-case",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);

    app.type_into("Action", "Spawn");
    settle(100);
    let matches = action_names(&app);
    assert!(
        matches.iter().any(|name| name == "spawn"),
        "the mixed-case query \"Spawn\" must list spawn, got {matches:?}"
    );

    app.type_into("Action", "WNDFCS");
    settle(100);
    let matches = action_names(&app);
    assert!(
        matches.iter().any(|name| name == "window-focus"),
        "the upper-case query \"WNDFCS\" must list window-focus, got {matches:?}"
    );

    app.type_into("Action", "");
    settle(100);
    assert!(
        action_names(&app).len() > 1,
        "clearing the Action field must restore the whole catalog"
    );
}

/// In the Change-action editor the merged Action field only filters the
/// catalog: the binding keeps its action until a catalog row is picked. Typed
/// free text never commits for an existing binding.
#[test]
fn change_action_typing_filters_without_committing() {
    let app = TestApp::new(
        "change-action-search-only",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    assert_eq!(
        keybind_action_field(&app).accessible_value().as_deref(),
        Some("spawn kitty"),
        "Change action must prefill the bound action in the merged field"
    );
    assert!(
        catalog_heading(&app).is_some(),
        "Change action must render the action catalog"
    );
    assert!(
        app.ui
            .get_keybind_catalog_hint()
            .contains("until you pick a replacement"),
        "the Change-action hint must document the search-only contract: {:?}",
        app.ui.get_keybind_catalog_hint()
    );

    let action_of = |chord: &str| {
        app.ui
            .get_keybinds()
            .iter()
            .find(|binding| binding.chord.as_str() == chord)
            .map(|binding| binding.action.to_string())
            .expect("binding row")
    };

    // Typing filters the catalog without touching the binding.
    app.type_into("Action", "WINDOW-FOCUS");
    settle(100);
    assert!(
        action_names(&app).iter().any(|name| name == "window-focus"),
        "the typed query must filter the catalog, got {:?}",
        action_names(&app)
    );
    assert!(
        app.ui.get_keybind_editor_open(),
        "typing in Change action must keep the editor open"
    );
    assert_eq!(
        action_of("Super+L"),
        "spawn kitty",
        "typing alone must not commit the binding's action"
    );
    assert!(!app.ui.get_dirty(), "typing alone must not stage an edit");

    app.type_into("Action", "close");
    settle(100);
    assert!(
        action_names(&app).iter().any(|name| name == "close-window"),
        "the close query must expose close-window, got {:?}",
        action_names(&app)
    );
    assert_eq!(
        action_of("Super+L"),
        "spawn kitty",
        "retyping the query must still leave the binding unchanged"
    );

    // Only a catalog pick commits the replacement action.
    app.find_button("close-window")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_detail_open());
    assert_eq!(app.ui.get_keybind_detail_action().as_str(), "close-window");
    assert_eq!(action_of("Super+L"), "close-window");
    assert!(app.ui.get_dirty());
}

/// Clicking a catalog row with no arguments stages that action in the merged
/// Action field instead of committing the keybind.
#[test]
fn keybind_editor_action_field_catalog_choice_stages_the_action() {
    let app = TestApp::new(
        "keybind-action-field-choice",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);

    app.type_into("Action", "close");
    settle(100);
    assert!(
        action_names(&app).iter().any(|name| name == "close-window"),
        "the close query must expose close-window"
    );
    app.find_button("close-window")
        .invoke_accessible_default_action();
    settle(100);

    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "close-window",
        "the catalog choice must stage the action in the merged field"
    );
    assert!(!app.ui.get_action_composer_open());
    assert!(
        app.ui.get_keybind_editor_open(),
        "staging an action must leave the editor open for a chord and Add"
    );
    assert_eq!(
        keybind_action_field(&app).accessible_value().as_deref(),
        Some("close-window"),
        "the merged field must show the staged catalog action"
    );
    assert_eq!(
        app.ui.get_keybinds().row_count(),
        1,
        "staging a catalog action must not commit a keybind"
    );
    assert!(!app.ui.get_dirty());
}

/// A catalog action that takes arguments still opens the composer, and the
/// composed line lands back in the merged Action field.
#[test]
fn keybind_editor_action_field_argument_composer_still_opens() {
    let app = TestApp::new(
        "keybind-action-field-composer",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);

    app.type_into("Action", "spawn");
    settle(100);
    app.find_button("spawn <cmd...>")
        .invoke_accessible_default_action();
    settle(100);
    assert!(
        app.ui.get_action_composer_open(),
        "an action with arguments must open the composer"
    );
    assert_eq!(app.ui.get_action_composer_name().as_str(), "spawn");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn");

    app.type_into("Cmd (required)", "kitty");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn kitty");
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert_eq!(
        keybind_action_field(&app).accessible_value().as_deref(),
        Some("spawn kitty"),
        "the composed action must land back in the merged Action field"
    );
}

/// Free text in the merged Action field is still a raw action: a chord plus Add
/// writes it to the keybinds table exactly, even though it also filters the
/// catalog.
#[test]
fn keybind_editor_action_field_free_text_adds_the_raw_action() {
    let app = TestApp::new(
        "keybind-action-field-free-text",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert_merged_action_field(&app);

    app.type_into("Action", "spawn kitty");
    app.type_into("Chord", "Super+T");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.ui.get_dirty());
    let bindings = app.ui.get_keybinds();
    let added = bindings
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+T")
        .expect("the free-text keybind should be added");
    assert_eq!(added.action.as_str(), "spawn kitty");

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+T"))
            .and_then(toml::Value::as_str),
        Some("spawn kitty"),
        "the free-text action must be written verbatim"
    );
}

/// The merged Action field, Chord field, Record button, and catalog all render
/// inside the documented 920x600 minimum window without clipping or overlap.
#[test]
fn keybind_editor_action_row_fits_the_minimum_window() {
    let app = TestApp::new(
        "keybind-action-row-minimum",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    assert_eq!(
        logical_window_size(&app),
        (920.0, 600.0),
        "the geometry journey needs the component laid out at 920x600"
    );
    app.click_sidebar("Keybinds");
    settle(300);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    settle(250);
    assert_merged_action_field(&app);

    let (window_width, window_height) = logical_window_size(&app);
    let action = keybind_action_field(&app);
    let chord = app.find_text_input("Chord");
    let record = app.find_button("Record");
    for (label, element) in [("Action", &action), ("Chord", &chord), ("Record", &record)] {
        let right = element.absolute_position().x + element.size().width;
        assert!(
            right <= window_width + 0.5,
            "the {label} control overflows the minimum window: right edge {right}"
        );
    }
    assert!(
        action.absolute_position().x + action.size().width <= chord.absolute_position().x + 1.0,
        "the Action field must end before the Chord field starts"
    );
    assert!(
        chord.absolute_position().x + chord.size().width <= record.absolute_position().x + 1.0,
        "the Chord field must end before the Record button starts"
    );

    let heading = catalog_heading(&app).expect("the action catalog must render");
    let catalog_row = app.find_button("spawn <cmd...>");
    let row_bottom = action.absolute_position().y + action.size().height;
    assert!(
        heading.absolute_position().y >= row_bottom - 1.0,
        "the catalog must render below the Action/Chord/Record row"
    );
    let catalog_bottom = catalog_row.absolute_position().y + catalog_row.size().height;
    assert!(
        catalog_bottom <= window_height + 0.5,
        "the first catalog row is clipped by the minimum window: bottom {catalog_bottom}"
    );
    let catalog_right = catalog_row.absolute_position().x + catalog_row.size().width;
    assert!(
        catalog_right <= window_width + 0.5,
        "the catalog row overflows the minimum window: right edge {catalog_right}"
    );
}

#[test]
fn keybind_editor_and_catalog_stay_hidden_until_new_keybind() {
    let app = TestApp::new(
        "keybind-editor-hidden",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    assert!(app.ui.get_keybinds_visible());
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.find_button_opt("New keybind").is_some());
    assert!(app.find_button_opt("Add keybind").is_none());
    assert!(app.find_button_opt("Cancel new keybind").is_none());
    assert!(app.find_button_opt("Change action").is_none());
    assert!(app.find_text_input_opt("Find an action").is_none());
    assert!(app.find_text_input_opt("Action").is_none());
    assert!(app.find_text_input_opt("Chord").is_none());

    open_keybind(&app, "Super+L");
    assert!(app.find_button_opt("Change action").is_some());
    assert!(app.find_text_input_opt("Find an action").is_none());
    assert!(
        catalog_heading(&app).is_none(),
        "the detail page must not render the action catalog"
    );
    assert!(
        app.find_button_opt("New keybind").is_none(),
        "the detail page must not offer New keybind"
    );

    back_to_keybinds(&app);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_new());
    assert_eq!(app.ui.get_keybind_editor_title().as_str(), "New keybind");
    assert_merged_action_field(&app);
    assert!(app.find_text_input_opt("Action").is_some());
    assert!(app.find_text_input_opt("Chord").is_some());
    assert!(app.find_button_opt("Add keybind").is_some());
    assert!(app.find_button_opt("Cancel new keybind").is_some());
    assert!(app.find_button_opt("Change action").is_none());
}

/// Opens the New keybind editor and starts the recorder. The editor's Record
/// button focuses the recorder scope, so a later Escape reaches it.
fn start_keybind_recorder(app: &TestApp) {
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_keybind_editor_open());
    app.find_button("Record").invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_recording(), "Record must start the recorder");
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
}

/// The recorder overlay must swallow a wheel event: it belongs to the recorder,
/// not to the scroll view underneath it. Without the overlay, a wheel while
/// recording scrolls the surface under the pointer and the recorded chord is
/// lost from view.
#[test]
fn keybind_recorder_consumes_wheel_without_scrolling_the_editor() {
    let app = TestApp::new(
        "keybind-recorder-wheel-scroll",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    settle(250);

    // Control: with no recorder running the same wheel moves the catalog list
    // under the overlay, so the "unchanged" assertion below cannot pass on a
    // list that never scrolls. The merged Action field removed the separate
    // search row, so the editor itself fits the minimum window; the catalog's
    // two-row viewport still overflows its action list.
    let catalog = action_catalog_scroll(&app);
    let catalog_top_left = catalog.absolute_position();
    let wheel = (catalog_top_left.x + 40.0, catalog_top_left.y + 80.0);
    // Each render rebuilds the action model, so re-find the row after every
    // event instead of holding a handle across the recording transition.
    let first_action_y = || {
        app.find_button("window-focus <window-id>")
            .absolute_position()
            .y
    };
    let unscrolled = first_action_y();
    scroll_at(&app, wheel.0, wheel.1, 0.0, -120.0);
    settle(300);
    let scrolled = first_action_y();
    assert!(
        scrolled < unscrolled - 1.0,
        "the catalog did not scroll from the control wheel: {unscrolled} -> {scrolled}"
    );
    scroll_at(&app, wheel.0, wheel.1, 0.0, 120.0);
    settle(300);
    let restored = first_action_y();
    assert!(
        (restored - unscrolled).abs() <= 0.5,
        "the control wheel did not return the catalog to the top: {unscrolled} -> {restored}"
    );
    // A Flickable captures wheel events for 800 ms after scrolling, which would
    // route the recorder's wheel back to the catalog instead of the overlay.
    settle(900);

    app.find_button("Record").invoke_accessible_default_action();
    settle(100);
    assert!(app.ui.get_recording());

    let before = first_action_y();
    scroll_at(&app, wheel.0, wheel.1, 0.0, -120.0);

    let after = first_action_y();
    assert!(
        (after - before).abs() <= 0.5,
        "the recorder must consume the wheel instead of scrolling the catalog: {before} -> {after}"
    );
    assert!(
        app.ui.get_recording(),
        "a bare wheel must leave the recorder running"
    );
    assert!(
        find_accessible_text(&app, "Hold a modifier and scroll.").is_some(),
        "the recorder must ask for a modifier after a bare wheel"
    );
}

/// Umbriel rejects a wheel binding without a modifier, so the recorder keeps
/// running and stages nothing. The hint proves the wheel reached the recorder
/// rather than being ignored by a disabled overlay.
#[test]
fn keybind_recorder_wheel_does_not_record_without_a_modifier() {
    let app = TestApp::new(
        "keybind-recorder-wheel-bare",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    recorder_wheel_area(&app).scroll(0.0, -120.0);
    settle(100);

    assert_eq!(
        app.ui.get_new_keybind_chord().as_str(),
        "",
        "a wheel without a modifier must not stage a chord"
    );
    assert!(
        app.ui.get_recording(),
        "a rejected bare wheel must not stop the recorder"
    );
    assert!(
        !app.ui.get_dirty(),
        "a rejected bare wheel must not stage an edit"
    );
    assert!(
        find_accessible_text(&app, "Hold a modifier and scroll.").is_some(),
        "a rejected bare wheel must report the missing modifier"
    );
}

/// The overlay sits above the editor's focus scope, so it must not swallow the
/// keyboard: Escape still cancels the recorder and leaves no chord.
#[test]
fn keybind_recorder_escape_still_cancels_after_wheel_capture() {
    let app = TestApp::new(
        "keybind-recorder-wheel-escape",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    recorder_wheel_area(&app).scroll(0.0, -120.0);
    settle(100);
    assert!(
        app.ui.get_recording(),
        "the recorder must still run after a bare wheel"
    );

    dispatch_escape(&app);
    settle(250);

    assert!(
        !app.ui.get_recording(),
        "Escape must cancel the recorder after a wheel capture"
    );
    assert_eq!(
        app.ui.get_new_keybind_chord().as_str(),
        "",
        "a cancelled recording must leave no chord"
    );
}

/// Holds Meta, scrolls the recorder overlay, then releases Meta. The testing
/// backend's `ElementHandle::scroll` hands the deltas to the Slint
/// `scroll-event` unchanged, so this pins the recorder's delta-to-direction
/// mapping: positive delta-y is WheelUp, negative is WheelDown, positive
/// delta-x is WheelLeft, negative is WheelRight.
fn record_wheel_with_modifiers(
    app: &TestApp,
    delta_x: f32,
    delta_y: f32,
    modifiers: &[slint::platform::Key],
) -> String {
    for key in modifiers {
        press_key(app, *key);
        settle(20);
    }
    recorder_wheel_area(app).scroll(delta_x, delta_y);
    settle(100);
    for key in modifiers.iter().rev() {
        app.ui
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased {
                text: (*key).into(),
            });
        settle(20);
    }
    settle(100);
    app.ui.get_new_keybind_chord().to_string()
}

fn record_wheel_with_meta(app: &TestApp, delta_x: f32, delta_y: f32) -> String {
    record_wheel_with_modifiers(app, delta_x, delta_y, &[slint::platform::Key::Meta])
}

fn assert_wheel_recording_stopped_without_a_commit(app: &TestApp) {
    assert!(
        !app.ui.get_recording(),
        "a successful wheel capture must stop the recorder"
    );
    assert_eq!(
        app.ui.get_keybinds().row_count(),
        1,
        "recording a wheel must not commit a keybind"
    );
    assert!(
        !app.ui.get_dirty(),
        "recording a wheel must not stage an edit"
    );
}

#[test]
fn keybind_recorder_wheel_up_records_wheel_up_with_meta() {
    let app = TestApp::new(
        "keybind-recorder-wheel-up",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_meta(&app, 0.0, 120.0);

    assert_eq!(
        chord, "Mod+WheelUp",
        "a positive delta-y is a wheel-up gesture"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn keybind_recorder_wheel_down_records_wheel_down_with_meta() {
    let app = TestApp::new(
        "keybind-recorder-wheel-down",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_meta(&app, 0.0, -120.0);

    assert_eq!(
        chord, "Mod+WheelDown",
        "a negative delta-y is a wheel-down gesture"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn keybind_recorder_wheel_left_records_wheel_left_with_meta() {
    let app = TestApp::new(
        "keybind-recorder-wheel-left",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_meta(&app, 120.0, 0.0);

    assert_eq!(
        chord, "Mod+WheelLeft",
        "a positive delta-x is a wheel-left gesture"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn keybind_recorder_wheel_right_records_wheel_right_with_meta() {
    let app = TestApp::new(
        "keybind-recorder-wheel-right",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_meta(&app, -120.0, 0.0);

    assert_eq!(
        chord, "Mod+WheelRight",
        "a negative delta-x is a wheel-right gesture"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn keybind_recorder_wheel_forwards_modified_chords() {
    let app = TestApp::new(
        "keybind-recorder-wheel-modified",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_modifiers(
        &app,
        0.0,
        -120.0,
        &[
            slint::platform::Key::Meta,
            slint::platform::Key::Control,
            slint::platform::Key::Shift,
        ],
    );

    assert_eq!(
        chord, "Mod+Ctrl+Shift+WheelDown",
        "wheel chords must keep chord_from_wheel's modifier order"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn keybind_recorder_wheel_prefers_the_vertical_axis() {
    let app = TestApp::new(
        "keybind-recorder-wheel-both-axes",
        KEYBIND_ONE_CONFIG,
        KEYBIND_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Keybinds");
    settle(250);
    start_keybind_recorder(&app);

    let chord = record_wheel_with_meta(&app, 120.0, -120.0);

    assert_eq!(
        chord, "Mod+WheelDown",
        "a wheel event with both axes must record the vertical direction"
    );
    assert_wheel_recording_stopped_without_a_commit(&app);
}

#[test]
fn new_keybind_draft_does_not_touch_the_selected_binding() {
    let app = TestApp::new(
        "keybind-new-draft",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    assert!(app.ui.get_keybind_detail_hint().contains("Super+L"));
    assert!(app.ui.get_keybind_can_change_action());
    back_to_keybinds(&app);

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_new());
    assert!(
        app.ui.get_keybind_detail_hint().is_empty(),
        "opening the new-keybind editor must clear the selection"
    );
    assert!(!app.ui.get_keybind_can_change_action());
    assert!(app.find_button_opt("Change action").is_none());

    app.click_action("output-focus-next");
    assert!(app.ui.get_keybind_editor_open());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "output-focus-next"
    );
    assert!(!app.ui.get_dirty());

    let keybinds = app.ui.get_keybinds();
    let existing = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("existing binding");
    assert_eq!(
        existing.action.as_str(),
        "spawn kitty",
        "a catalog pick in new mode must only fill the draft"
    );

    app.type_into("Chord", "Super+X");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 2);
    let existing = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("existing binding");
    assert_eq!(existing.action.as_str(), "spawn kitty");
    let added = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+X")
        .expect("new binding");
    assert_eq!(added.action.as_str(), "output-focus-next");
}

#[test]
fn new_keybind_argument_composer_only_fills_the_draft() {
    let app = TestApp::new(
        "keybind-new-composer-draft",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    back_to_keybinds(&app);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_is_new());

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.type_into("Cmd (required)", "foot");
    assert!(app.ui.get_action_composer_ready());
    app.find_button("Use action")
        .invoke_accessible_default_action();

    assert!(!app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_dirty(), "Use action must not write an edit");
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    let existing = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("existing binding");
    assert_eq!(existing.action.as_str(), "spawn kitty");
    assert!(
        keybinds
            .iter()
            .all(|binding| binding.chord.as_str() != "Super+X")
    );

    app.type_into("Chord", "Super+X");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 2);
    let existing = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("existing binding");
    assert_eq!(
        existing.action.as_str(),
        "spawn kitty",
        "adding a new keybind must not rewrite the previous selection"
    );
    let added = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+X")
        .expect("new binding");
    assert_eq!(added.action.as_str(), "spawn foot");
    assert!(!app.ui.get_keybind_editor_open());
}

#[test]
fn cancel_new_keybind_writes_nothing_and_returns_to_the_list() {
    let app = TestApp::new(
        "keybind-cancel-new",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    assert!(app.ui.get_keybind_detail_hint().contains("Super+L"));
    back_to_keybinds(&app);

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "spawn foot");
    app.type_into("Chord", "Super+Q");
    app.find_button("Cancel new keybind")
        .invoke_accessible_default_action();

    assert!(!app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_dirty());
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert!(
        !app.ui.get_keybind_detail_open(),
        "cancelling New keybind should show the list page"
    );
    assert!(app.ui.get_keybind_detail_hint().is_empty());
    assert!(!app.ui.get_keybind_can_change_action());
    assert!(app.find_button_opt("New keybind").is_some());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "");
    assert!(app.find_text_input_opt("Find an action").is_none());
    assert!(
        app.find_text_input_opt("Action").is_none() && catalog_heading(&app).is_none(),
        "cancelling must remove the merged Action field and the catalog"
    );
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n"
    );
}

#[test]
fn change_action_updates_only_the_named_chord() {
    let app = TestApp::new(
        "keybind-change-action",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n\"Super+K\" = \"output-focus-next\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_keybind_editor_is_new());
    assert_eq!(
        app.find_text_input("Chord").accessible_value().as_deref(),
        Some("Super+L"),
        "the change-action editor must render the bound chord in its Chord field"
    );
    assert!(
        app.ui
            .get_keybind_editor_title()
            .contains("Change action for Super+L")
    );

    app.click_action("close-window");
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.ui.get_dirty());

    let keybinds = app.ui.get_keybinds();
    let changed = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("changed binding");
    assert_eq!(changed.action.as_str(), "close-window");
    let untouched = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+K")
        .expect("untouched binding");
    assert_eq!(untouched.action.as_str(), "output-focus-next");

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+L").and_then(toml::Value::as_str),
        Some("close-window")
    );
    assert_eq!(
        bindings.get("Super+K").and_then(toml::Value::as_str),
        Some("output-focus-next")
    );
}

#[test]
fn cancel_change_action_writes_nothing_and_restores_selection() {
    let app = TestApp::new(
        "keybind-cancel-change",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    let hint = app.ui.get_keybind_detail_hint();
    assert!(hint.contains("Super+L"));
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_keybind_editor_is_new());

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.type_into("Cmd (required)", "foot");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");

    app.find_button("Cancel change action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_dirty());
    assert_eq!(app.ui.get_keybind_detail_hint(), hint);
    assert!(app.ui.get_keybind_can_change_action());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "");

    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    let binding = keybinds.iter().next().unwrap();
    assert_eq!(binding.chord.as_str(), "Super+L");
    assert_eq!(binding.action.as_str(), "spawn kitty");
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n"
    );
}

#[test]
fn new_keybind_refuses_an_exact_duplicate_chord() {
    let app = TestApp::new(
        "keybind-duplicate",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "output-focus-next");
    app.type_into("Chord", "Super+L");
    assert!(
        app.ui.get_keybind_chord_warning().contains("already bound"),
        "unexpected warning: {}",
        app.ui.get_keybind_chord_warning()
    );
    assert!(app.ui.get_keybind_chord_blocked());
    assert!(!app.ui.get_keybind_editor_ready());

    app.ui
        .invoke_add_keybind("Super+L".into(), "output-focus-next".into());
    assert!(
        app.ui.get_error_message().contains("already bound"),
        "unexpected error: {}",
        app.ui.get_error_message()
    );
    assert!(app.ui.get_error_message().contains("Change action"));
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_new());
    assert!(!app.ui.get_dirty());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "Super+L");
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "output-focus-next"
    );
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    let binding = keybinds.iter().next().unwrap();
    assert_eq!(binding.chord.as_str(), "Super+L");
    assert_eq!(binding.action.as_str(), "spawn kitty");
}

#[test]
fn new_keybind_warns_but_allows_a_normalized_conflict() {
    let app = TestApp::new(
        "keybind-normalized-conflict",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Mod+2\" = \"spawn foot\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "output-focus-next");
    app.type_into("Chord", "Super+2");

    assert!(
        app.ui
            .get_keybind_chord_warning()
            .contains("conflicts with Mod+2"),
        "unexpected warning: {}",
        app.ui.get_keybind_chord_warning()
    );
    assert!(!app.ui.get_keybind_chord_blocked());
    assert!(app.ui.get_keybind_editor_ready());

    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.ui.get_dirty());
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 2);
    let existing = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Mod+2")
        .expect("existing binding");
    assert_eq!(existing.action.as_str(), "spawn foot");
    let added = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+2")
        .expect("new normalized-conflict binding");
    assert_eq!(added.action.as_str(), "output-focus-next");
    assert!(
        added.conflict,
        "the normalized duplicate must be marked as a conflict"
    );
}

#[test]
fn new_keybind_refuses_a_duplicate_of_a_pending_add() {
    let app = TestApp::new(
        "keybind-duplicate-pending",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");

    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "output-focus-next");
    app.type_into("Chord", "Super+X");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert!(app.ui.get_dirty());
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_detail_open());

    back_to_keybinds(&app);
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "close-window");
    app.type_into("Chord", "Super+X");
    assert!(
        app.ui.get_keybind_chord_warning().contains("already bound"),
        "unexpected warning: {}",
        app.ui.get_keybind_chord_warning()
    );
    assert!(app.ui.get_keybind_chord_blocked());
    assert!(!app.ui.get_keybind_editor_ready());

    app.ui
        .invoke_add_keybind("Super+X".into(), "close-window".into());
    assert!(
        app.ui.get_error_message().contains("already bound"),
        "unexpected error: {}",
        app.ui.get_error_message()
    );
    assert!(app.ui.get_keybind_editor_open());
    assert!(app.ui.get_keybind_editor_is_new());
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    let pending: Vec<_> = keybinds
        .iter()
        .filter(|binding| binding.chord.as_str() == "Super+X")
        .collect();
    assert_eq!(pending.len(), 1, "the duplicate add must not create a row");
    assert_eq!(pending[0].action.as_str(), "output-focus-next");
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        "the pending add and the refused duplicate must not touch the file"
    );
}

#[test]
fn keybind_editor_closes_on_section_change_and_refresh() {
    let app = TestApp::new(
        "keybind-editor-close",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Chord", "Super+Q");
    app.click_sidebar("General");
    assert!(!app.ui.get_keybind_editor_open());
    assert!(app.find_text_input_opt("Find an action").is_none());
    assert!(
        app.find_text_input_opt("Action").is_none() && catalog_heading(&app).is_none(),
        "a section change must remove the merged Action field and the catalog"
    );

    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_action_composer_open());
    assert!(app.find_text_input_opt("Find an action").is_none());
    assert!(
        app.find_text_input_opt("Action").is_none() && catalog_heading(&app).is_none(),
        "refresh must remove the merged Action field and the catalog"
    );
    assert!(app.find_button_opt("New keybind").is_some());
}

/// The raw editor's `FlatScrollView`, which clips and scrolls the text area.
fn raw_editor_scroll(app: &TestApp) -> ElementHandle {
    let raw_editor = ElementHandle::find_by_element_type_name(&app.ui, "RawEditor")
        .next()
        .expect("raw editor");
    raw_editor
        .query_descendants()
        .match_type_name("FlatScrollView")
        .find_first()
        .expect("raw editor scroll view")
}

/// The raw editor's vertical scrollbar thumb. Scrollbars are decorative
/// `Rectangle`s with no accessible role, so the thumb's y is the only observable
/// proxy for the editor's scroll position.
fn raw_editor_thumb(app: &TestApp) -> (ElementHandle, ElementHandle) {
    let scroll = raw_editor_scroll(app);
    let thumb = scroll
        .query_descendants()
        .match_type_name("Rectangle")
        .find_all()
        .into_iter()
        .find(|rect| {
            let size = rect.size();
            // `Theme.space-xs` wide, and shorter than the whole viewport.
            (size.width - 4.0).abs() <= 0.5 && size.height < 60.0
        })
        .expect("raw editor scrollbar thumb");
    (scroll, thumb)
}

/// The raw editor's syntax-highlight model as `(line, column, text, kind)`.
fn raw_token_model(app: &TestApp) -> Vec<(i32, i32, String, String)> {
    let tokens = app.ui.get_raw_tokens();
    (0..tokens.row_count())
        .filter_map(|index| tokens.row_data(index))
        .map(|token| {
            (
                token.line,
                token.column,
                token.text.to_string(),
                token.kind.to_string(),
            )
        })
        .collect()
}

/// The rendered `RawTokenRun` overlay elements, in model order. The testing
/// backend materializes them because they are repeated in model order.
fn raw_token_runs(app: &TestApp) -> Vec<ElementHandle> {
    ElementHandle::find_by_element_type_name(&app.ui, "RawTokenRun").collect()
}

/// One `y` per distinct run line, ascending, from the element overlay. Runs on
/// one line share a baseline, so the first run of a line is its line position.
fn raw_run_line_positions(
    runs: &[ElementHandle],
    model: &[(i32, i32, String, String)],
) -> Vec<(i32, f32, f32)> {
    let mut lines: Vec<(i32, f32, f32)> = Vec::new();
    for (run, (line, _, _, _)) in runs.iter().zip(model) {
        if !lines.iter().any(|(known, _, _)| known == line) {
            let position = run.absolute_position();
            lines.push((*line, position.x, position.y));
        }
    }
    lines.sort_by_key(|(line, _, _)| *line);
    lines
}

/// `RawTokenRun` label consumes its text; assert a run's text and the model row
/// at the same index agree. Also proves the overlay preserves model order.
fn assert_runs_match_model(runs: &[ElementHandle], model: &[(i32, i32, String, String)]) {
    assert_eq!(
        runs.len(),
        model.len(),
        "the run overlay should have one element per model row"
    );
    for (index, (run, (_, _, text, _))) in runs.iter().zip(model).enumerate() {
        assert_eq!(
            run.accessible_label().as_deref(),
            Some(text.as_str()),
            "run {index} text differs from the model row"
        );
    }
}

/// The constant line step of a highlighted document, measured from the overlay.
fn raw_line_step(runs: &[ElementHandle], model: &[(i32, i32, String, String)]) -> f32 {
    let lines = raw_run_line_positions(runs, model);
    assert!(
        lines.len() >= 2,
        "a highlighted doc needs at least two token lines to measure the step"
    );
    (lines[1].2 - lines[0].2) / (lines[1].0 - lines[0].0) as f32
}

/// The raw editor's horizontal scrollbar thumb, identified by its 4 px height.
fn raw_editor_horizontal_thumb(app: &TestApp) -> (ElementHandle, ElementHandle) {
    let scroll = raw_editor_scroll(app);
    let thumb = scroll
        .query_descendants()
        .match_type_name("Rectangle")
        .find_all()
        .into_iter()
        .find(|rect| {
            let size = rect.size();
            (size.height - 4.0).abs() <= 0.5 && size.width < 120.0
        })
        .expect("raw editor horizontal scrollbar thumb");
    (scroll, thumb)
}

/// Assert the published token model is internally consistent with `buffer`: every
/// run's text sits at its reported character column with a known kind, the gutter
/// line count matches, and no run carries the CRLF terminator. This checks kinds
/// and columns without pinning a whole token list.
fn assert_raw_tokens_match(app: &TestApp, buffer: &str) {
    const KINDS: [&str; 9] = [
        "header", "key", "operator", "string", "number", "bool", "date", "comment", "plain",
    ];
    let lines: Vec<&str> = buffer.split('\n').collect();
    let model = raw_token_model(app);
    assert_eq!(
        app.ui.get_raw_line_count(),
        lines.len() as i32,
        "the gutter line count should match the buffer"
    );
    assert!(
        !model.is_empty(),
        "a non-empty buffer should publish token runs"
    );
    for (line, column, text, kind) in &model {
        assert!(
            *line >= 0 && (*line as usize) < lines.len(),
            "token line {line} is past the {} buffer lines",
            lines.len()
        );
        assert!(
            KINDS.contains(&kind.as_str()),
            "unknown token kind {kind:?} for {text:?}"
        );
        assert!(
            !text.contains('\r'),
            "a token must not carry the CRLF terminator: {text:?}"
        );
        let source = lines[*line as usize]
            .strip_suffix('\r')
            .unwrap_or(lines[*line as usize]);
        let source_chars: Vec<char> = source.chars().collect();
        let start = *column as usize;
        assert!(
            start <= source_chars.len(),
            "token column {column} is past the {} chars of {source:?}",
            source_chars.len()
        );
        let found: String = source_chars
            .iter()
            .skip(start)
            .take(text.chars().count())
            .collect();
        assert_eq!(
            &found, text,
            "token {kind:?} at line {line} column {column} does not match {source:?}"
        );
    }
}

fn press_key(app: &TestApp, text: impl Into<slint::SharedString>) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.into() });
}

/// Sends Ctrl+<key> as the platform-level key events the builtin `TextInput`
/// shortcuts consume. The raw editor's context menu is not reachable from the
/// testing tree, but `Undo`/`Redo` menu items call the same `TextInput.undo()` and
/// `redo()` paths that Ctrl+Z and Ctrl+Shift+Z trigger.
fn press_ctrl(app: &TestApp, key: &str) {
    press_key(app, slint::platform::Key::Control);
    press_key(app, key);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: key.into() });
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Control.into(),
        });
    settle(250);
}

fn press_ctrl_shift(app: &TestApp, key: &str) {
    press_key(app, slint::platform::Key::Control);
    press_key(app, slint::platform::Key::Shift);
    press_key(app, key);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: key.into() });
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Shift.into(),
        });
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyReleased {
            text: slint::platform::Key::Control.into(),
        });
    settle(250);
}

/// Assert that every non-space character of an ASCII line is covered by exactly
/// one reported run, and that no two runs overlap.
fn assert_ascii_line_is_covered(line: &str, spans: &[(usize, usize)]) {
    let characters: Vec<char> = line.chars().collect();
    let mut covered = vec![0u8; characters.len()];
    for &(start, length) in spans {
        assert!(
            start + length <= characters.len(),
            "run spans {start}..{} past the {} chars of {line:?}",
            start + length,
            characters.len()
        );
        for count in &mut covered[start..start + length] {
            *count += 1;
        }
    }
    for (index, character) in characters.iter().enumerate() {
        if *character == ' ' {
            continue;
        }
        assert_eq!(
            covered[index], 1,
            "character {index} ({character:?}) of {line:?} is covered {} times",
            covered[index]
        );
    }
    assert!(
        covered.iter().all(|count| *count <= 1),
        "overlapping runs on {line:?}: {covered:?}"
    );
}

/// Opening a diagnostic from the Diagnostics page creates the raw editor in the
/// same render as the jump; the editor must apply the pending jump once its
/// viewport and content are measurable.
#[test]
fn diagnostic_jump_scrolls_a_freshly_mounted_raw_editor() {
    let mut config = String::new();
    for line in 1..=200 {
        config.push_str(&format!("# line {line}\n"));
    }
    config.push_str("[appearance]\ncorner_radius = 8\n");
    let validate = r#"{"valid":false,"diagnostics":[
        {"severity":"error","message":"late line","file":"","line":100,"column":1},
        {"severity":"error","message":"first line","file":"","line":1,"column":1}
    ]}"#;
    let app = TestApp::with_validate("raw-diag-scroll", &config, SCHEMA, validate);
    set_window_size(&app, 920, 600);
    settle(300);
    let diagnostics = diagnostics_sidebar_label(&app);
    app.click_sidebar(&diagnostics);
    settle(300);
    assert_eq!(app.ui.get_diag_count(), 2);

    app.find_diagnostic("late line")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert_eq!(app.ui.get_raw_jump_line(), 100);
    assert_eq!(app.ui.get_raw_active_line(), 99);
    let scroll = raw_editor_scroll(&app);
    let (_, thumb) = raw_editor_thumb(&app);
    let scrolled = thumb.absolute_position().y - scroll.absolute_position().y;
    assert!(
        scrolled > 50.0,
        "the freshly mounted editor did not scroll: thumb {scrolled} px below the viewport top"
    );

    app.click_sidebar(&diagnostics);
    settle(300);
    app.find_diagnostic("first line")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 1);
    assert_eq!(app.ui.get_raw_active_line(), 0);
    let scroll = raw_editor_scroll(&app);
    let (_, thumb) = raw_editor_thumb(&app);
    assert!(
        (thumb.absolute_position().y - scroll.absolute_position().y).abs() <= 0.5,
        "line 1 did not return the freshly mounted editor to the top"
    );
}

/// The exposed active line follows the caret while typing. The testing backend
/// delivers text through window key events and reports the caret one edit late,
/// so the newline and the following character are two events.
#[test]
fn raw_editor_active_line_follows_typing() {
    let app = TestApp::new("raw-caret", "one\ntwo\nthree\n", SCHEMA);
    set_window_size(&app, 920, 600);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(300);
    assert_eq!(app.ui.get_raw_active_line(), 0);

    let editor = app.find_editor("Raw TOML");
    // Focus the editor, then pin the caret to the end of the buffer.
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    let len = editor.accessible_value().expect("raw text").len() as i32;
    editor.set_accessible_selection_offsets(len, len);
    settle(200);
    assert_eq!(
        app.ui.get_raw_active_line(),
        3,
        "the caret should sit on the last line of a four-line buffer"
    );

    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    settle(300);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "X".into() });
    settle(300);

    let count = app.ui.get_raw_line_count();
    let active = app.ui.get_raw_active_line();
    assert_eq!(count, 5);
    assert_eq!(
        active,
        count - 1,
        "the band should sit on the new last line: active {active}, count {count}"
    );
    assert!(editor.accessible_value().expect("raw text").ends_with("X"));
}

/// Editing the raw buffer must drop the pending diagnostics jump: a later
/// re-render may not re-apply the stale line and pull the caret back.
#[test]
fn raw_edit_does_not_reapply_the_stale_jump() {
    let mut config = String::new();
    for line in 1..=200 {
        config.push_str(&format!("# line {line}\n"));
    }
    config.push_str("[appearance]\ncorner_radius = 8\n");
    let app = TestApp::new_in_section_advanced("raw-stale-jump", &config, SCHEMA, "raw");
    set_window_size(&app, 920, 600);
    settle(300);
    let path = app.config.display().to_string();

    app.ui.invoke_open_diagnostic(path.clone().into(), 100);
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 100);
    assert_eq!(app.ui.get_raw_active_line(), 99);

    // Focus the editor, then put the caret at the start of the buffer.
    let editor = app.find_editor("Raw TOML");
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    editor.set_accessible_selection_offsets(0, 0);
    settle(200);
    assert_eq!(app.ui.get_raw_active_line(), 0);

    // Insert a line at the top. Typing is delivered as window key events and the
    // backend reports the caret one edit late, so the newline and the character
    // are two events; after both, the caret sits on the inserted line.
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    settle(300);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "X".into() });
    settle(300);
    assert_eq!(app.ui.get_raw_line_count(), 204);
    assert!(
        editor
            .accessible_value()
            .expect("raw text")
            .starts_with("\nX"),
        "the inserted line is missing from the buffer"
    );
    assert_eq!(app.ui.get_raw_active_line(), 1);

    // Re-render the mounted raw page without reloading it.
    app.click_sidebar("Raw TOML");
    settle(300);
    assert_eq!(
        app.ui.get_raw_jump_line(),
        -1,
        "an edit should clear the pending diagnostics jump"
    );
    assert_eq!(
        app.ui.get_raw_active_line(),
        1,
        "the stale jump pulled the caret back to line 100"
    );
    assert_eq!(app.ui.get_raw_line_count(), 204);
    assert!(
        editor
            .accessible_value()
            .expect("raw text")
            .starts_with("\nX")
    );

    // A new diagnostic jump after the edit still scrolls to its line.
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(300);
    app.ui.invoke_open_diagnostic(path.into(), 150);
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 150);
    assert_eq!(app.ui.get_raw_active_line(), 149);
    let scroll = raw_editor_scroll(&app);
    let (_, thumb) = raw_editor_thumb(&app);
    assert!(
        thumb.absolute_position().y - scroll.absolute_position().y > 50.0,
        "the new jump did not scroll the editor"
    );
}

#[test]
fn raw_editor_writes_exact_text() {
    let app = TestApp::new(
        "raw",
        "[appearance]\n# keep this comment\ncorner_radius = 8\n",
        SCHEMA,
    );
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value("[appearance]\n# keep this comment\ncorner_radius = 12\n");
    assert!(app.ui.get_raw_dirty());

    app.find_button("Save file")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_raw_dirty());
    app.ui.invoke_check_files();
    assert!(app.ui.get_external_change_message().is_empty());

    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(text.contains("# keep this comment"));
    let saved: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        saved
            .get("appearance")
            .and_then(|table| table.get("corner_radius"))
            .and_then(toml::Value::as_integer),
        Some(12)
    );
}

#[test]
fn raw_editor_gutter_numbers_follow_the_content() {
    const MAIN: &str = "[include]\nfiles = [\"extra.toml\"]\n\n[appearance]\ncorner_radius = 8\n";
    const EXTRA: &str = "# extra one\n# extra two\n";
    let app = TestApp::with_files("raw-gutter", MAIN, SCHEMA, &[("extra.toml", EXTRA)]);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(300);

    // The main file ends with a newline, so the trailing empty line counts.
    assert_eq!(app.ui.get_raw_line_count(), 6);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2\n3\n4\n5\n6");

    // Switching files rebuilds the buffer and its gutter.
    app.find_button("extra.toml")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_raw_path_label().contains("extra.toml"));
    assert_eq!(app.ui.get_raw_line_count(), 3);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2\n3");

    app.find_button("config.toml (main)")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_raw_line_count(), 6);

    // Typing updates the gutter immediately, without a Refresh.
    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value("");
    settle(100);
    assert_eq!(
        app.ui.get_raw_line_count(),
        1,
        "an empty buffer is one line"
    );
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1");

    editor.set_accessible_value("one\ntwo");
    settle(100);
    assert_eq!(app.ui.get_raw_line_count(), 2);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2");

    editor.set_accessible_value("one\ntwo\n");
    settle(100);
    assert_eq!(
        app.ui.get_raw_line_count(),
        3,
        "a trailing newline adds an empty line"
    );
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2\n3");

    // Reload follows the file on disk.
    std::fs::write(&app.config, "# disk one\n# disk two\n").unwrap();
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty());
    assert_eq!(app.ui.get_raw_line_count(), 3);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2\n3");
}

/// Regression: the raw header's `Unsaved` badge must not reserve width while it
/// is hidden, so a clean buffer leaves the eliding path label strictly more room
/// than a dirty one. Slint keeps a hidden `visible:` badge's width inside a
/// horizontal layout; rendering it with `if` is what frees the space.
#[test]
fn raw_unsaved_badge_does_not_reserve_width() {
    let app = TestApp::new_in_section_advanced(
        "raw-badge",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
        "raw",
    );
    set_window_size(&app, 1180, 780);
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert!(!app.ui.get_raw_dirty());

    let path_label = app.ui.get_raw_path_label().to_string();
    let clean_label = find_accessible_text(&app, &path_label)
        .unwrap_or_else(|| panic!("the raw path label {path_label:?} is not exposed"));
    assert!(
        find_accessible_text(&app, "Unsaved").is_none(),
        "a clean buffer must not show the Unsaved badge"
    );
    let clean_width = clean_label.size().width;

    app.find_editor("Raw TOML")
        .set_accessible_value("[appearance]\ncorner_radius = 9\n");
    settle(300);
    assert!(app.ui.get_raw_dirty(), "typing must dirty the buffer");
    assert!(
        find_accessible_text(&app, "Unsaved").is_some(),
        "a dirty buffer must show the Unsaved badge"
    );
    let dirty_label = find_accessible_text(&app, &path_label)
        .unwrap_or_else(|| panic!("the raw path label {path_label:?} vanished while dirty"));
    let dirty_width = dirty_label.size().width;

    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty(), "the revert left the buffer dirty");

    assert!(
        clean_width > dirty_width,
        "the hidden Unsaved badge reserves {:.1} px of the raw header: clean path label \
         width {clean_width}, dirty path label width {dirty_width}",
        dirty_width - clean_width
    );
}

/// Jumps to a late line and back to the top with the editor already mounted.
/// The fresh Diagnostics-page mount is covered by
/// `diagnostic_jump_scrolls_a_freshly_mounted_raw_editor`.
#[test]
fn raw_editor_jump_scrolls_to_a_late_line_and_back_to_the_top() {
    let mut config = String::new();
    for line in 1..=200 {
        config.push_str(&format!("# line {line}\n"));
    }
    config.push_str("[appearance]\ncorner_radius = 8\n");
    let app = TestApp::new_in_section_advanced("raw-jump", &config, SCHEMA, "raw");
    set_window_size(&app, 920, 600);
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert_eq!(app.ui.get_raw_line_count(), 203);

    let offset: usize = config.lines().take(99).map(|line| line.len() + 1).sum();
    let (scroll, thumb) = raw_editor_thumb(&app);
    let before = thumb.absolute_position().y;

    app.ui
        .invoke_open_diagnostic(app.config.display().to_string().into(), 100);
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 100);
    assert_eq!(app.ui.get_raw_jump_offset() as usize, offset);
    assert_eq!(app.ui.get_raw_active_line(), 99);
    let after = thumb.absolute_position().y;
    assert!(
        after > before + 100.0,
        "the editor did not scroll to line 100: {before} -> {after}"
    );

    // Derive the scrolled viewport from the thumb. The editor's `TextInput` is as
    // tall as `line_count * line-height + Theme.space-sm`; the scroll viewport is
    // the `FlatScrollView` height, and the thumb maps its travel to max-scroll.
    let editor_height = app.find_editor("Raw TOML").size().height;
    let line_height = (editor_height - 8.0) / 203.0;
    let max_scroll = editor_height - scroll.size().height;
    let progress =
        (after - scroll.absolute_position().y) / (scroll.size().height - thumb.size().height);
    let viewport_y = progress * max_scroll;
    let target_y = 99.0 * line_height;
    assert!(
        target_y >= viewport_y - line_height
            && target_y + line_height <= viewport_y + scroll.size().height + line_height,
        "line 100 is outside the scrolled viewport: target {target_y}, viewport {viewport_y}..{}",
        viewport_y + scroll.size().height
    );

    app.ui
        .invoke_open_diagnostic(app.config.display().to_string().into(), 1);
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 1);
    assert_eq!(app.ui.get_raw_jump_offset(), 0);
    assert_eq!(app.ui.get_raw_active_line(), 0);
    let top = thumb.absolute_position().y;
    assert!(
        (top - before).abs() <= 0.5,
        "line 1 did not scroll back to the top: {before} -> {top}"
    );
}

#[test]
fn raw_editor_panel_fits_the_page_column_at_the_minimum_window() {
    let app = TestApp::new("raw-layout", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    set_window_size(&app, 920, 600);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(300);

    let panel = ElementHandle::find_by_element_id(&app.ui, "AppWindow::raw_editor_panel")
        .next()
        .expect("raw editor panel id");
    let (_, content_width) = content_column(920.0);
    let expected_panel = content_width - RAW_LIST_WIDTH - PANEL_GAP;
    let panel_position = panel.absolute_position();
    let panel_size = panel.size();
    assert!(
        (panel_size.width - expected_panel).abs() <= 1.0,
        "the raw editor panel is {} px wide, expected {expected_panel}",
        panel_size.width
    );
    assert!(
        (panel_position.x - (KEYBIND_SHELL_INSET + 24.0 + RAW_LIST_WIDTH + PANEL_GAP)).abs() <= 1.0,
        "the raw editor panel starts at x={}",
        panel_position.x
    );
    assert!(panel_position.x + panel_size.width <= 920.0);

    let scroll = raw_editor_scroll(&app);
    let scroll_position = scroll.absolute_position();
    let scroll_size = scroll.size();
    assert!(
        (scroll_position.x - (panel_position.x + RAW_GUTTER_WIDTH)).abs() <= 0.5,
        "the text viewport starts {} px after the panel, expected {RAW_GUTTER_WIDTH}",
        scroll_position.x - panel_position.x
    );
    assert!(
        (scroll_size.width - (panel_size.width - RAW_GUTTER_WIDTH)).abs() <= 0.5,
        "the text viewport is {} px wide",
        scroll_size.width
    );
    assert!(scroll_size.width > 0.0);
    assert!(scroll_position.y + scroll_size.height <= 600.5);

    let editor = app.find_editor("Raw TOML");
    assert!(editor.size().width > 0.0, "the text area has no width");
    assert!(
        (editor.size().width - scroll_size.width).abs() <= 0.5,
        "short content should fill the viewport: {} vs {}",
        editor.size().width,
        scroll_size.width
    );

    // A long line widens the scroll content, never the page panel.
    let panel_before = panel.size().width;
    editor.set_accessible_value("#".repeat(2000));
    settle(200);
    assert!(app.ui.get_raw_dirty());
    assert!(
        editor.size().width > scroll_size.width + 100.0,
        "a long line should widen the editor's scroll content: {}",
        editor.size().width
    );
    assert!(
        (panel.size().width - panel_before).abs() <= 0.5,
        "the long line widened the raw editor panel: {panel_before} -> {}",
        panel.size().width
    );
    assert!(panel.absolute_position().x + panel.size().width <= 920.0);
}

/// The tokenizer's own unit tests cover the pure rules; this journey pins what the
/// raw page publishes for a hand-written document: kinds, character columns, exact
/// text, full coverage of ASCII lines, and the tab/non-ASCII plain fallback.
#[test]
fn raw_editor_highlight_tokens_match_the_loaded_text() {
    const CONFIG: &str = "# top comment\n[appearance]\ncorner_radius = 8  # trailing\nrounded_corners = true\nname = \"Vespera\"\nrelease = 1979-05-27\npoint = { x = 1, y = [2, 3] }\nratio = 3.14 # note\ntitle = \"café\"\n";
    let app = TestApp::new_in_section_advanced("raw-token-model", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert_eq!(app.ui.get_raw_line_count(), 10);

    let model = raw_token_model(&app);
    assert!(!model.is_empty(), "the loaded text should be highlighted");
    let token = |line: i32, column: i32, text: &str, kind: &str| {
        (line, column, text.to_string(), kind.to_string())
    };

    // Representative runs: each kind, its exact character column, and its text.
    for expected in [
        token(0, 0, "# top comment", "comment"),
        token(1, 0, "[appearance]", "header"),
        token(2, 0, "corner_radius", "key"),
        token(2, 14, "=", "operator"),
        token(2, 16, "8", "number"),
        token(2, 19, "# trailing", "comment"),
        token(3, 0, "rounded_corners", "key"),
        token(3, 18, "true", "bool"),
        token(4, 7, "\"Vespera\"", "string"),
        token(5, 10, "1979-05-27", "date"),
        token(6, 8, "{", "operator"),
        token(6, 21, "[", "operator"),
        token(6, 26, "]", "operator"),
        token(6, 28, "}", "operator"),
        token(7, 13, "# note", "comment"),
    ] {
        assert!(
            model.contains(&expected),
            "missing token {expected:?} in {model:?}"
        );
    }

    // Every non-space character of each ASCII line is covered exactly once, with no
    // overlapping runs and no whitespace-only run.
    let lines: Vec<&str> = CONFIG.split('\n').collect();
    for line_index in 0..8i32 {
        let spans: Vec<(usize, usize)> = model
            .iter()
            .filter(|row| row.0 == line_index)
            .map(|row| (row.1 as usize, row.2.chars().count()))
            .collect();
        assert_ascii_line_is_covered(lines[line_index as usize], &spans);
    }
    assert!(
        model.iter().all(|(_, _, text, _)| !text.trim().is_empty()),
        "whitespace-only run in {model:?}"
    );
    assert!(
        model
            .iter()
            .all(|(line, _, _, _)| *line < app.ui.get_raw_line_count()),
        "a run points past the gutter line count"
    );

    // A line with a multi-byte character falls back to one plain run at column 0
    // covering the whole line, because columns are character offsets.
    let fallback: Vec<_> = model.iter().filter(|row| row.0 == 8).collect();
    assert_eq!(fallback.len(), 1, "the non-ASCII line should be one run");
    assert_eq!(
        (
            fallback[0].1,
            fallback[0].2.as_str(),
            fallback[0].3.as_str()
        ),
        (0, "title = \"café\"", "plain")
    );
    assert_eq!(
        fallback[0].2.chars().count(),
        lines[8].chars().count(),
        "the fallback run should cover the whole line"
    );
}

/// Editing and file switching rebuild the model through `apply_raw_content`, so the
/// overlay cannot lag the buffer, the gutter, or the active file.
#[test]
fn raw_editor_highlight_tokens_follow_typing_and_file_switch() {
    const MAIN: &str = "[include]\nfiles = [\"extra.toml\"]\n\n[appearance]\ncorner_radius = 8\n";
    const EXTRA: &str = "# extra one\nkey = \"value\"\nn = 1\n";
    let app = TestApp::with_files("raw-token-typing", MAIN, SCHEMA, &[("extra.toml", EXTRA)]);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(300);

    let model = raw_token_model(&app);
    assert!(
        model.contains(&(1, 0, "files".to_string(), "key".to_string())),
        "the main file should be highlighted: {model:?}"
    );

    // Switching files rebuilds the buffer and its tokens.
    app.find_button("extra.toml")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_raw_path_label().contains("extra.toml"));
    let model = raw_token_model(&app);
    assert_eq!(model.len(), 7, "extra.toml has seven runs: {model:?}");
    assert!(model.contains(&(0, 0, "# extra one".to_string(), "comment".to_string())));

    // Typing replaces the model without a Refresh or re-navigation.
    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value("# typed\nkey = \"v\"\nn = 2\n");
    assert_eq!(
        raw_token_model(&app),
        vec![
            (0, 0, "# typed".to_string(), "comment".to_string()),
            (1, 0, "key".to_string(), "key".to_string()),
            (1, 4, "=".to_string(), "operator".to_string()),
            (1, 6, "\"v\"".to_string(), "string".to_string()),
            (2, 0, "n".to_string(), "key".to_string()),
            (2, 2, "=".to_string(), "operator".to_string()),
            (2, 4, "2".to_string(), "number".to_string()),
        ],
        "typing should publish the new tokens immediately"
    );
    settle(100);
    assert_eq!(app.ui.get_raw_line_count(), 4);
    assert_runs_match_model(&raw_token_runs(&app), &raw_token_model(&app));

    // An empty buffer has no runs and a single gutter line.
    editor.set_accessible_value("");
    settle(100);
    assert!(raw_token_model(&app).is_empty());
    assert_eq!(raw_token_runs(&app).len(), 0);
    assert_eq!(app.ui.get_raw_line_count(), 1);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1");

    // The gutter count stays consistent with the highest token line.
    editor.set_accessible_value("one\ntwo\nthree");
    settle(100);
    let model = raw_token_model(&app);
    assert_eq!(app.ui.get_raw_line_count(), 3);
    let highest = model.iter().map(|row| row.0).max().expect("tokens");
    assert_eq!(highest, 2);
    assert_eq!(
        app.ui.get_raw_line_count(),
        highest + 1,
        "a three-line buffer with tokens through line 3 has three gutter lines"
    );

    // Reloading discards the draft, then switching back restores the main file's
    // tokens.
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    settle(300);
    assert!(raw_token_model(&app).contains(&(
        0,
        0,
        "# extra one".to_string(),
        "comment".to_string()
    )));
    app.find_button("config.toml (main)")
        .invoke_accessible_default_action();
    settle(300);
    assert!(raw_token_model(&app).contains(&(1, 0, "files".to_string(), "key".to_string())));
}

/// The exported run overlay is one element per model row, positioned from the
/// model's character column and line, and it preserves model text and order. The
/// highlighted and unhighlighted modes keep the same editor panel width.
#[test]
fn raw_editor_highlight_runs_render_and_cover_the_lines() {
    const CONFIG: &str =
        "# one\n[appearance]\ncorner_radius = 8\nrounded_corners = true\nnote = \"x y\"\n";
    let app = TestApp::new_in_section_advanced("raw-token-runs", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    let model = raw_token_model(&app);
    let runs = raw_token_runs(&app);
    assert!(!model.is_empty());
    assert_runs_match_model(&runs, &model);

    let lines = raw_run_line_positions(&runs, &model);
    assert_eq!(lines.len(), 5, "five token lines");

    // Every column-0 run shares one x; a run's x is its column times the mono advance.
    let base_x = lines[0].1;
    for (line, x, _) in &lines {
        assert!(
            (x - base_x).abs() <= 0.5,
            "line {line} starts at x={x}, expected {base_x}"
        );
    }
    for (run, (line, column, _, _)) in runs.iter().zip(&model) {
        if *column == 0 {
            let measured = run.absolute_position().x;
            assert!(
                (measured - base_x).abs() <= 0.5,
                "column-0 run on line {line} is at x={measured}, expected {base_x}"
            );
        }
    }
    let (advance_run, (_, advance_column, _, _)) = runs
        .iter()
        .zip(&model)
        .find(|(_, row)| row.1 > 0)
        .expect("a run past column 0");
    let advance = (advance_run.absolute_position().x - base_x) / *advance_column as f32;
    assert!(advance > 4.0, "unexpected mono advance {advance}");
    for (run, (line, column, _, _)) in runs.iter().zip(&model) {
        let expected_x = base_x + *column as f32 * advance;
        let measured = run.absolute_position().x;
        assert!(
            (measured - expected_x).abs() <= 0.5,
            "line {line} column {column} is at x={measured}, expected {expected_x}"
        );
    }

    // Runs on one line share y; consecutive lines step by one constant.
    for (line, _, y) in &lines {
        let same_line: Vec<f32> = runs
            .iter()
            .zip(&model)
            .filter(|(_, row)| row.0 == *line)
            .map(|(run, _)| run.absolute_position().y)
            .collect();
        assert!(
            same_line
                .iter()
                .all(|candidate| (candidate - y).abs() <= 0.5),
            "runs on line {line} do not share y={y}: {same_line:?}"
        );
    }
    let step = (lines[1].2 - lines[0].2) / (lines[1].0 - lines[0].0) as f32;
    for pair in lines.windows(2) {
        let expected = pair[0].2 + step * (pair[1].0 - pair[0].0) as f32;
        assert!(
            (pair[1].2 - expected).abs() <= 0.5,
            "line {} y={} but expected {expected} from a {step} px step",
            pair[1].0,
            pair[1].2
        );
    }

    // The overlay must not resize the page panel at the minimum window, and turning
    // highlighting off with an over-cap buffer must not resize it either.
    set_window_size(&app, 920, 600);
    settle(300);
    assert!(!raw_token_model(&app).is_empty());
    let (_, content_width) = content_column(920.0);
    let expected_panel = content_width - RAW_LIST_WIDTH - PANEL_GAP;
    assert_panel_width(
        &app,
        "AppWindow::raw_editor_panel",
        expected_panel,
        "highlighted raw editor",
    );

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value(vec!["# line"; 401].join("\n"));
    settle(200);
    assert!(
        raw_token_model(&app).is_empty(),
        "401 lines must disable highlighting"
    );
    assert_eq!(raw_token_runs(&app).len(), 0);
    assert_panel_width(
        &app,
        "AppWindow::raw_editor_panel",
        expected_panel,
        "unhighlighted raw editor",
    );
}

/// Highlighted mode replaces the input's own caret with `RawEditorCaret`; it appears
/// only while the editor is focused, sits on the caret's line, and is one line tall.
#[test]
fn raw_editor_highlight_caret_renders_when_focused() {
    const CONFIG: &str =
        "# one\n[appearance]\ncorner_radius = 8\nrounded_corners = true\nnote = \"x y\"\n";
    let app = TestApp::new_in_section_advanced("raw-token-caret", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret")
            .next()
            .is_none(),
        "the highlight caret must stay hidden while the editor is unfocused"
    );

    let editor = app.find_editor("Raw TOML");
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    let text = editor.accessible_value().expect("raw text");
    let offset: i32 = text
        .lines()
        .take(2)
        .map(|line| line.chars().count() as i32 + 1)
        .sum();
    editor.set_accessible_selection_offsets(offset, offset);
    settle(200);

    let carets: Vec<_> =
        ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret").collect();
    assert_eq!(
        carets.len(),
        1,
        "highlighted mode should draw exactly one caret"
    );
    let caret = &carets[0];
    let model = raw_token_model(&app);
    let runs = raw_token_runs(&app);
    let step = raw_line_step(&runs, &model);
    assert!(
        (caret.size().height - step).abs() <= 0.5,
        "caret height {} should equal the {step} px line step",
        caret.size().height
    );

    let line_two_y = runs
        .iter()
        .zip(&model)
        .find(|(_, row)| row.0 == 2)
        .map(|(run, _)| run.absolute_position().y)
        .expect("a run on line 3");
    assert!(
        (caret.absolute_position().y - line_two_y).abs() <= 0.5,
        "the caret at y={} should sit on line 3 at y={line_two_y}",
        caret.absolute_position().y
    );

    let raw_editor = ElementHandle::find_by_element_type_name(&app.ui, "RawEditor")
        .next()
        .expect("raw editor");
    let origin = raw_editor.absolute_position();
    let size = raw_editor.size();
    let caret_position = caret.absolute_position();
    assert!(
        caret_position.x >= origin.x
            && caret_position.y >= origin.y
            && caret_position.x + caret.size().width <= origin.x + size.width + 0.5
            && caret_position.y + caret.size().height <= origin.y + size.height + 0.5,
        "caret at {caret_position:?} is outside the editor {origin:?} {size:?}"
    );
}

/// Tab and non-ASCII lines fall back to one plain run; the surrounding lines keep
/// their runs, and the exact bytes (tab, `é`) survive a save.
#[test]
fn raw_editor_highlight_falls_back_for_tab_and_non_ascii_lines() {
    const CONFIG: &str =
        "[appearance]\n\tcorner_radius = 8\ntitle = \"café\"\nrounded_corners = true\n";
    const EDITED: &str =
        "[appearance]\n\tcorner_radius = 12\ntitle = \"café\"\nrounded_corners = false\n";
    let app = TestApp::new_in_section_advanced("raw-token-fallback", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    let plain_runs = |line: i32| -> Vec<(i32, String, String)> {
        raw_token_model(&app)
            .into_iter()
            .filter(|row| row.0 == line)
            .map(|(_, column, text, kind)| (column, text, kind))
            .collect()
    };

    assert_eq!(
        plain_runs(1),
        vec![(0, "\tcorner_radius = 8".to_string(), "plain".to_string())],
        "a tab-indented line is one plain run at column 0"
    );
    assert_eq!(
        plain_runs(2),
        vec![(0, "title = \"café\"".to_string(), "plain".to_string())],
        "a non-ASCII line is one plain run at column 0"
    );
    let ascii = plain_runs(3);
    assert!(
        ascii.len() >= 2,
        "the plain fallback must stay local to its line: {ascii:?}"
    );
    assert!(
        ascii
            .iter()
            .any(|(_, text, kind)| text == "rounded_corners" && kind == "key"),
        "the ASCII neighbor keeps its key run: {ascii:?}"
    );

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value(EDITED);
    settle(200);
    assert!(app.ui.get_raw_dirty());
    assert_eq!(plain_runs(1).len(), 1);
    assert_eq!(plain_runs(2).len(), 1);

    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty());
    assert_eq!(
        std::fs::read(&app.config).unwrap(),
        EDITED.as_bytes(),
        "the tab and é must be written byte-for-byte"
    );
}

/// Above `MAX_HIGHLIGHT_LINES` the model is empty and no run is rendered, yet the
/// gutter and the exact-text save path keep working; shrinking the buffer restores
/// highlighting.
#[test]
fn raw_editor_highlight_is_off_above_the_line_cap() {
    let over_cap = vec!["# line"; 401].join("\n");
    let app = TestApp::new_in_section_advanced("raw-token-cap", &over_cap, SCHEMA, "raw");
    settle(300);

    assert_eq!(app.ui.get_raw_line_count(), 401);
    assert_eq!(
        app.ui.get_raw_line_numbers().as_str().lines().count(),
        401,
        "the gutter should still number every line"
    );
    assert!(
        raw_token_model(&app).is_empty(),
        "a 401-line document must not be tokenized"
    );
    assert_eq!(raw_token_runs(&app).len(), 0);

    // Highlighting off must not break the exact-text write path.
    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty());
    assert_eq!(std::fs::read(&app.config).unwrap(), over_cap.as_bytes());

    // Typing under the cap re-enables highlighting immediately.
    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value("[appearance]\ncorner_radius = 8\n");
    settle(200);
    assert_eq!(app.ui.get_raw_line_count(), 3);
    let model = raw_token_model(&app);
    assert!(!model.is_empty(), "a 3-line buffer should highlight again");
    assert!(model.iter().all(|(line, _, _, _)| *line < 3));
    assert_runs_match_model(&raw_token_runs(&app), &model);
}

/// With highlighting active, saving must write the buffer exactly: tokens are a
/// display overlay and may never leak into the file.
#[test]
fn raw_editor_save_with_highlight_writes_exact_text() {
    const EXACT: &str = "# header\n[appearance]\ncorner_radius = 12\n\n# spacing and quotes\nlabel = \"a \\\"quoted\\\" value\"\nnested = { a = [1, 2, 3], b = true }\n";
    let app = TestApp::new(
        "raw-token-save",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    settle(300);

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value(EXACT);
    settle(200);
    assert!(app.ui.get_raw_dirty());
    assert!(
        !raw_token_model(&app).is_empty(),
        "highlighting must be active for this save"
    );
    assert!(!raw_token_runs(&app).is_empty());

    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty());
    assert_eq!(
        std::fs::read(&app.config).unwrap(),
        EXACT.as_bytes(),
        "the saved bytes must equal the typed buffer"
    );
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert!(saved.get("appearance").is_some());
}

/// A diagnostics jump renders the visible token runs at the jumped-to line, keeps
/// the scroll position across a re-render, and still has runs after returning to
/// the top of a highlighted document.
#[test]
fn raw_editor_highlight_survives_jump_and_scroll() {
    let mut config = String::new();
    for line in 1..=200 {
        config.push_str(&format!("# line {line}\n"));
    }
    config.push_str("[appearance]\ncorner_radius = 8\n");
    let validate = r#"{"valid":false,"diagnostics":[
        {"severity":"error","message":"late line","file":"","line":100,"column":1},
        {"severity":"error","message":"first line","file":"","line":1,"column":1}
    ]}"#;
    let app = TestApp::with_validate("raw-token-jump", &config, SCHEMA, validate);
    set_window_size(&app, 920, 600);
    settle(300);
    app.click_sidebar(&diagnostics_sidebar_label(&app));
    settle(300);
    assert_eq!(app.ui.get_diag_count(), 2);

    app.find_diagnostic("late line")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert_eq!(app.ui.get_raw_jump_line(), 100);
    assert_eq!(app.ui.get_raw_active_line(), 99);

    let model = raw_token_model(&app);
    assert!(
        model.len() > 100,
        "the whole 203-line document should be tokenized, got {}",
        model.len()
    );
    let visible = raw_token_runs(&app);
    assert!(
        !visible.is_empty(),
        "the jumped-to line should render token runs"
    );
    assert!(
        visible.len() < model.len(),
        "the viewport should clip the runs away from line 100"
    );

    let (scroll, thumb) = raw_editor_thumb(&app);
    let jumped = thumb.absolute_position().y - scroll.absolute_position().y;
    assert!(
        jumped > 50.0,
        "the jump did not scroll the editor: thumb {jumped} px below the viewport top"
    );

    // Re-rendering the mounted raw page keeps the jump's scroll position and runs.
    app.click_sidebar("Raw TOML");
    settle(300);
    let scroll = raw_editor_scroll(&app);
    let (_, thumb) = raw_editor_thumb(&app);
    assert!(
        (thumb.absolute_position().y - scroll.absolute_position().y - jumped).abs() <= 0.5,
        "the re-render moved the scrolled viewport"
    );
    assert!(!raw_token_runs(&app).is_empty());

    // Back at line 1 the editor is at the top and still highlighted.
    app.ui
        .invoke_open_diagnostic(app.config.display().to_string().into(), 1);
    settle(300);
    assert_eq!(app.ui.get_raw_jump_line(), 1);
    assert_eq!(app.ui.get_raw_active_line(), 0);
    let (scroll, thumb) = raw_editor_thumb(&app);
    assert!(
        (thumb.absolute_position().y - scroll.absolute_position().y).abs() <= 0.5,
        "line 1 did not return the editor to the top"
    );
    let top_runs = raw_token_runs(&app);
    assert!(!top_runs.is_empty(), "runs should be present at the top");
    assert!(
        top_runs
            .iter()
            .any(|run| run.accessible_label().as_deref() == Some("# line 1")),
        "the first line's comment run should be visible"
    );
}

/// A syntax error is rejected before any write: the file bytes, the typed buffer,
/// its dirty state, and the highlight model all survive unchanged.
#[test]
fn raw_editor_failed_syntax_save_keeps_the_file_and_buffer_highlighted() {
    const ORIGINAL: &str = "[appearance]\ncorner_radius = 8\n";
    const BROKEN: &str = "[appearance\ncorner_radius = 8\n";
    let app = TestApp::new_in_section_advanced("raw-save-syntax", ORIGINAL, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);
    let before = std::fs::read(&app.config).unwrap();

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value(BROKEN);
    settle(200);
    assert!(app.ui.get_raw_dirty());
    let model = raw_token_model(&app);
    assert!(!model.is_empty(), "the broken buffer should still tokenize");

    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);

    let error = app.ui.get_error_message();
    assert!(
        error.contains("TOML syntax error"),
        "a syntax error should be reported: {error:?}"
    );
    assert_eq!(
        std::fs::read(&app.config).unwrap(),
        before,
        "a rejected save must not change the file"
    );
    assert_eq!(app.ui.get_raw_content().as_str(), BROKEN);
    assert_eq!(editor.accessible_value().as_deref(), Some(BROKEN));
    assert!(app.ui.get_raw_dirty());
    assert_eq!(
        raw_token_model(&app),
        model,
        "the failed save should not rebuild the token model"
    );
    assert_raw_tokens_match(&app, BROKEN);
}

/// Semantic validation runs after the atomic replace, so its failure must restore
/// the original bytes and keep the typed buffer highlighted.
#[test]
fn raw_editor_failed_validation_save_rolls_back_and_keeps_highlighting() {
    const ORIGINAL: &str = "[appearance]\ncorner_radius = 8\n";
    const INVALID_BUT_PARSEABLE: &str = "[appearance]\ncorner_radius = -1\n";
    let app = TestApp::new_in_section_advanced("raw-save-validation", ORIGINAL, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);
    let before = std::fs::read(&app.config).unwrap();
    std::fs::write(
        app.config.parent().unwrap().join("validate.json"),
        r#"{"valid":false,"diagnostics":[
            {"severity":"error","message":"corner_radius must be positive","file":"","line":2,"column":1}
        ]}"#,
    )
    .unwrap();

    let editor = app.find_editor("Raw TOML");
    editor.set_accessible_value(INVALID_BUT_PARSEABLE);
    settle(200);
    assert!(app.ui.get_raw_dirty());
    assert!(!raw_token_model(&app).is_empty());

    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);

    let error = app.ui.get_error_message();
    assert!(
        error.contains("corner_radius must be positive"),
        "the semantic error should be reported: {error:?}"
    );
    assert_eq!(
        std::fs::read(&app.config).unwrap(),
        before,
        "a failed validation must restore the original bytes"
    );
    assert_eq!(app.ui.get_raw_content().as_str(), INVALID_BUT_PARSEABLE);
    assert_eq!(
        editor.accessible_value().as_deref(),
        Some(INVALID_BUT_PARSEABLE)
    );
    assert!(app.ui.get_raw_dirty());
    assert_raw_tokens_match(&app, INVALID_BUT_PARSEABLE);
}

/// Ctrl+Z and Ctrl+Shift+Z use the built-in `TextInput` undo stack, whose `edited`
/// callback must rebuild the tokens and keep the gutter in step.
#[test]
fn raw_editor_undo_and_redo_rebuild_the_highlight_model() {
    const ORIGINAL: &str = "[appearance]\nrounded_corners = fals";
    const TYPED: &str = "[appearance]\nrounded_corners = false";
    let app = TestApp::new_in_section_advanced("raw-undo-tokens", ORIGINAL, SCHEMA, "raw");
    settle(300);

    let editor = app.find_editor("Raw TOML");
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    let end = editor.accessible_value().expect("raw text").len() as i32;
    editor.set_accessible_selection_offsets(end, end);
    settle(200);

    press_key(&app, "e");
    settle(300);
    assert_eq!(editor.accessible_value().as_deref(), Some(TYPED));
    assert!(
        raw_token_model(&app).contains(&(1, 18, "false".to_string(), "bool".to_string())),
        "typing should publish the completed bool: {:?}",
        raw_token_model(&app)
    );
    assert_eq!(app.ui.get_raw_line_count(), 2);
    assert!(app.ui.get_raw_dirty());

    press_ctrl(&app, "z");
    assert_eq!(
        editor.accessible_value().as_deref(),
        Some(ORIGINAL),
        "Ctrl+Z did not restore the previous text"
    );
    let undone = raw_token_model(&app);
    assert!(
        !undone.contains(&(1, 18, "false".to_string(), "bool".to_string())),
        "undo left the completed bool highlighted: {undone:?}"
    );
    assert!(
        undone.iter().any(|(line, column, text, kind)| *line == 1
            && *column == 18
            && text == "fals"
            && kind == "plain"),
        "undo should publish the plain run again: {undone:?}"
    );
    assert_eq!(app.ui.get_raw_line_count(), 2);
    assert!(!app.ui.get_raw_dirty());

    press_ctrl_shift(&app, "z");
    assert_eq!(
        editor.accessible_value().as_deref(),
        Some(TYPED),
        "Ctrl+Shift+Z did not restore the typed text"
    );
    assert!(
        raw_token_model(&app).contains(&(1, 18, "false".to_string(), "bool".to_string())),
        "redo should publish the bool run again: {:?}",
        raw_token_model(&app)
    );
    assert_eq!(app.ui.get_raw_line_count(), 2);
}

/// A CRLF file keeps its exact bytes through the raw editor. Tokens drop the
/// carriage return, and an insertion keeps every existing `\r\n` pair.
#[test]
fn raw_editor_highlight_keeps_crlf_bytes_and_strips_carriage_returns() {
    const ORIGINAL: &str = "[appearance]\r\ncorner_radius = 8\r\n";
    const EDITED: &str = "[appearance]\r\ncorner_radius = 80\r\n";
    let app = TestApp::new_in_section_advanced("raw-crlf", ORIGINAL, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    assert_eq!(app.ui.get_raw_line_count(), 3);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1\n2\n3");
    let model = raw_token_model(&app);
    assert!(!model.is_empty());
    assert!(
        model.iter().all(|(_, _, text, _)| !text.contains('\r')),
        "tokens must not include the CRLF terminator: {model:?}"
    );

    let editor = app.find_editor("Raw TOML");
    assert_eq!(editor.accessible_value().as_deref(), Some(ORIGINAL));
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    // Insert the extra digit between the value and its `\r\n`.
    let insert_at = ORIGINAL.len() as i32 - 2;
    editor.set_accessible_selection_offsets(insert_at, insert_at);
    settle(200);
    press_key(&app, "0");
    settle(300);

    assert_eq!(editor.accessible_value().as_deref(), Some(EDITED));
    assert!(app.ui.get_raw_dirty());
    assert_raw_tokens_match(&app, EDITED);

    app.find_button("Save file")
        .invoke_accessible_default_action();
    settle(300);
    assert!(!app.ui.get_raw_dirty());
    let saved = std::fs::read(&app.config).unwrap();
    assert_eq!(
        saved,
        EDITED.as_bytes(),
        "CRLF must survive the exact-text save"
    );
    for (index, byte) in saved.iter().enumerate() {
        if *byte == b'\n' {
            assert_eq!(
                saved[index - 1],
                b'\r',
                "an LF without its CR at byte {index}"
            );
        }
    }
}

/// Selecting text and copying it must move the buffer text, not the highlight
/// runs. The testing backend keeps an in-memory clipboard, so a copy followed by a
/// paste proves the exact selection round-trips.
#[test]
fn raw_editor_selection_copy_uses_the_buffer_text_not_the_highlight_runs() {
    const CONFIG: &str = "[appearance]\nrounded_corners = true\n";
    let app = TestApp::new_in_section_advanced("raw-selection-copy", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    let editor = app.find_editor("Raw TOML");
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    let len = CONFIG.len() as i32;
    editor.set_accessible_selection_offsets(0, len);
    settle(200);

    assert_eq!(
        editor.accessible_value().as_deref(),
        Some(CONFIG),
        "the accessible value must stay the whole buffer"
    );
    assert_eq!(app.ui.get_raw_content().as_str(), CONFIG);
    let selected_model = raw_token_model(&app);
    assert!(!selected_model.is_empty());
    assert_eq!(
        raw_token_model(&app),
        selected_model,
        "selecting text must not rebuild the token model"
    );

    press_ctrl(&app, "c");
    let end = editor.accessible_value().expect("raw text").len() as i32;
    editor.set_accessible_selection_offsets(end, end);
    settle(150);
    press_ctrl(&app, "v");

    let doubled = format!("{CONFIG}{CONFIG}");
    assert_eq!(
        editor.accessible_value().as_deref(),
        Some(doubled.as_str()),
        "the pasted text should be the exact buffer selection"
    );
    assert!(app.ui.get_raw_dirty());
    assert_raw_tokens_match(&app, &doubled);
}

/// Pending field edits make raw editing read-only, but highlighting, the gutter,
/// and the accessible text-input label must remain.
#[test]
fn raw_editor_highlight_remains_read_only_with_pending_field_edits() {
    const CONFIG: &str = "[appearance]\nrounded_corners = false\n";
    let app = TestApp::new("raw-read-only", CONFIG, SCHEMA);
    set_window_size(&app, 1180, 780);
    app.click_sidebar("Appearance");
    settle(250);
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_dirty(), "the toggle should be a pending edit");

    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Raw TOML");
    settle(300);

    assert!(!app.ui.get_raw_editable());
    assert!(!app.ui.get_raw_dirty());
    let editor = app.find_editor("Raw TOML");
    assert_eq!(editor.accessible_label().as_deref(), Some("Raw TOML"));
    assert_eq!(editor.accessible_read_only(), Some(true));
    assert!(
        ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret")
            .next()
            .is_none(),
        "an unfocused read-only raw editor must not draw the highlight caret"
    );
    assert!(
        !raw_token_model(&app).is_empty(),
        "highlighting must stay supplied while raw editing is blocked"
    );
    assert!(!raw_token_runs(&app).is_empty());
    assert_eq!(app.ui.get_raw_content().as_str(), CONFIG);
    assert_raw_tokens_match(&app, CONFIG);
}

/// The run, caret, and IME overlays are decorative. Inside the raw editor only the
/// single `TextInput` may carry an accessible role.
#[test]
fn raw_editor_highlight_overlays_stay_out_of_the_accessibility_tree() {
    const CONFIG: &str = "[appearance]\ncorner_radius = 8\nnote = \"x\"\n";
    let app = TestApp::new_in_section_advanced("raw-a11y-roles", CONFIG, SCHEMA, "raw");
    set_window_size(&app, 1180, 780);
    settle(300);

    let editor = app.find_editor("Raw TOML");
    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    editor.set_accessible_selection_offsets(1, 1);
    settle(200);

    let runs = raw_token_runs(&app);
    assert!(!runs.is_empty());
    for run in &runs {
        assert_eq!(
            run.accessible_role(),
            Some(AccessibleRole::None),
            "a RawTokenRun must not be exposed: {:?}",
            run.accessible_label()
        );
        // Residual risk: a Slint `Text` with `accessible-role: none` still answers
        // `accessible_label` with its run text. Only the role is isolated here.
    }
    let carets: Vec<_> =
        ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret").collect();
    assert_eq!(carets.len(), 1, "the focused editor should draw one caret");
    assert_eq!(
        carets[0].accessible_role(),
        Some(AccessibleRole::None),
        "RawEditorCaret must not be exposed"
    );

    // The IME chip only materializes while `preedit-text` is non-empty, which the
    // public testing harness cannot set. Assert instead that every materialized
    // descendant of the raw editor is inert except the single TextInput; that
    // covers the chip, caret, runs, gutter, probes, and scrollbars whenever they
    // exist.
    let raw_editor = ElementHandle::find_by_element_type_name(&app.ui, "RawEditor")
        .next()
        .expect("raw editor");
    let accessible: Vec<_> = raw_editor
        .query_descendants()
        .find_all()
        .into_iter()
        .filter(|element| element.accessible_role() != Some(AccessibleRole::None))
        .collect();
    assert_eq!(
        accessible.len(),
        1,
        "the raw editor should expose only its text input, got {:?}",
        accessible
            .iter()
            .map(|element| (element.type_name(), element.accessible_role()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        accessible[0].accessible_role(),
        Some(AccessibleRole::TextInput)
    );
    assert_eq!(
        accessible[0].accessible_label().as_deref(),
        Some("Raw TOML")
    );
    assert_eq!(accessible[0].accessible_value().as_deref(), Some(CONFIG));

    // The page also has the global settings search input, so count by label.
    let raw_inputs: Vec<_> = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::TextInput)
        .find_all()
        .into_iter()
        .filter(|element| element.accessible_label().as_deref() == Some("Raw TOML"))
        .collect();
    assert_eq!(raw_inputs.len(), 1, "the raw page has one raw TextInput");
    let inputs_with_buffer = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::TextInput)
        .find_all()
        .into_iter()
        .filter(|element| element.accessible_value().as_deref() == Some(CONFIG))
        .count();
    assert_eq!(
        inputs_with_buffer, 1,
        "only the raw TextInput may expose the buffer as its value"
    );
    let text_with_buffer = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .find_all()
        .into_iter()
        .filter(|element| element.accessible_label().as_deref() == Some(CONFIG))
        .count();
    assert_eq!(
        text_with_buffer, 0,
        "no Text element may expose the whole raw buffer as its label"
    );
}

/// An empty buffer starts with no runs and the native caret; typing publishes the
/// model, and a very long line keeps the overlay and caret inside the clipped
/// editor while the viewport scrolls sideways.
#[test]
fn raw_editor_highlight_starts_empty_and_survives_horizontal_scroll() {
    let app = TestApp::new_in_section_advanced("raw-empty-scroll", "", SCHEMA, "raw");
    set_window_size(&app, 920, 600);
    settle(300);

    assert_eq!(app.ui.get_raw_line_count(), 1);
    assert_eq!(app.ui.get_raw_line_numbers().as_str(), "1");
    assert!(raw_token_model(&app).is_empty());
    assert_eq!(raw_token_runs(&app).len(), 0);
    let editor = app.find_editor("Raw TOML");
    assert_eq!(editor.accessible_value().as_deref(), Some(""));

    editor.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(200);
    let typed = "[appearance]\ncorner_radius = 8";
    for character in typed.chars() {
        press_key(&app, character.to_string());
        settle(20);
    }
    settle(300);

    assert_eq!(editor.accessible_value().as_deref(), Some(typed));
    let model = raw_token_model(&app);
    assert!(
        model.contains(&(0, 0, "[appearance]".to_string(), "header".to_string())),
        "the typed header should tokenize: {model:?}"
    );
    assert!(
        model.contains(&(1, 0, "corner_radius".to_string(), "key".to_string())),
        "the typed key should tokenize: {model:?}"
    );
    assert_eq!(app.ui.get_raw_line_count(), 2);
    assert_eq!(
        app.ui.get_raw_active_line(),
        1,
        "the caret should follow the typed text"
    );
    assert_eq!(
        ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret")
            .collect::<Vec<_>>()
            .len(),
        1,
        "typing should switch from the native caret to the highlight caret"
    );
    assert_raw_tokens_match(&app, typed);

    // A very long line overflows sideways. Put the caret back at the start, then
    // at the end so `follow-caret` scrolls the viewport to the right.
    let long_line = format!("# {}", "x".repeat(2000));
    editor.set_accessible_value(&long_line);
    settle(200);
    editor.set_accessible_selection_offsets(0, 0);
    settle(300);
    let (scroll, thumb) = raw_editor_horizontal_thumb(&app);
    assert!(
        thumb.size().width < scroll.size().width - 1.0,
        "the long line must overflow the viewport: thumb {} in {}",
        thumb.size().width,
        scroll.size().width
    );
    let start_x = thumb.absolute_position().x;

    let end = editor.accessible_value().expect("raw text").len() as i32;
    editor.set_accessible_selection_offsets(end, end);
    settle(300);
    let scrolled_x = thumb.absolute_position().x;
    assert!(
        scrolled_x > start_x + 1.0,
        "the caret did not scroll the viewport right: {start_x} -> {scrolled_x}"
    );

    let viewport = scroll.absolute_position();
    let viewport_size = scroll.size();
    let caret = ElementHandle::find_by_element_type_name(&app.ui, "RawEditorCaret")
        .next()
        .expect("the highlight caret");
    let caret_position = caret.absolute_position();
    assert!(
        caret_position.x >= viewport.x - 0.5
            && caret_position.x + caret.size().width <= viewport.x + viewport_size.width + 0.5
            && caret_position.y >= viewport.y - 0.5
            && caret_position.y + caret.size().height <= viewport.y + viewport_size.height + 0.5,
        "the caret at {caret_position:?} is outside the clipped viewport {viewport:?} {viewport_size:?}"
    );

    // The single long comment run intersects the viewport, so it must stay
    // materialized even though most of it is clipped away.
    let runs = raw_token_runs(&app);
    assert!(
        !runs.is_empty(),
        "the long run vanished instead of being clipped"
    );
    let long_run = runs
        .iter()
        .find(|run| run.accessible_label().as_deref() == Some(long_line.as_str()))
        .expect("the long comment run");
    let run_position = long_run.absolute_position();
    let run_size = long_run.size();
    assert!(
        run_position.x < viewport.x + viewport_size.width
            && run_position.x + run_size.width > viewport.x,
        "the long run should intersect the clipped viewport: {run_position:?} {run_size:?} vs {viewport:?} {viewport_size:?}"
    );
}

#[test]
fn diagnostic_opens_the_raw_editor_at_the_reported_file_and_line() {
    let include = "[appearance]\n# comment\ncorner_radius = -1\n";
    let state = TestApp::reserve_state("diagnostics");
    let app = TestApp::with_seeded_state(
        state,
        "[include]\nfiles = [\"appearance.toml\"]\n",
        SCHEMA,
        r#"{"valid":true,"diagnostics":[]}"#,
        &[("appearance.toml", include)],
        |_state_root, config| {
            // Seed the real path before `App::new` loads diagnostics: rewriting
            // `validate.json` afterwards leaves the UI holding the stale one.
            let include =
                std::fs::canonicalize(config.parent().unwrap().join("appearance.toml")).unwrap();
            let validate = serde_json::json!({
                "valid": false,
                "diagnostics": [{
                    "severity": "error",
                    "message": "corner_radius must be positive",
                    "file": include.display().to_string(),
                    "line": 3,
                    "column": 1
                }]
            });
            std::fs::write(
                config.parent().unwrap().join("validate.json"),
                serde_json::to_string(&validate).unwrap(),
            )
            .unwrap();
        },
    );

    app.click_sidebar(&diagnostics_sidebar_label(&app));
    assert_eq!(app.ui.get_page_title().as_str(), "Diagnostics");
    assert_eq!(app.ui.get_diag_count(), 1);
    let row = app.ui.get_diagnostics().row_data(0).unwrap();
    assert_eq!(
        row.file.as_str(),
        std::fs::canonicalize(app.config.parent().unwrap().join("appearance.toml"))
            .unwrap()
            .display()
            .to_string(),
        "the loaded diagnostic must name the included file, not fall back to the main config"
    );
    assert_eq!(row.line, 3);
    assert!(
        row.location.ends_with("appearance.toml:3:1"),
        "the location must carry the file, line, and column: {}",
        row.location
    );

    app.find_diagnostic("corner_radius must be positive")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert_eq!(
        app.ui.get_raw_content().as_str(),
        include,
        "the editor must open the diagnostic's own file"
    );
    assert!(app.ui.get_raw_jump_offset() > 0);
    assert_eq!(app.ui.get_raw_jump_line(), 3);
}

#[test]
fn missing_config_is_read_only_and_warns() {
    let app = TestApp::new("missing", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    std::fs::remove_file(&app.config).unwrap();

    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(250);

    assert!(!app.ui.get_editing_enabled());
    let diagnostics = app.ui.get_diagnostics();
    assert_eq!(
        diagnostics.row_count(),
        1,
        "a missing user config must yield only the first-run warning"
    );
    let row = diagnostics.row_data(0).unwrap();
    assert_eq!(row.severity.as_str(), "warning");
    assert_eq!(
        row.message.as_str(),
        "No user configuration exists yet. Vespera is showing the built-in defaults."
    );
    assert_eq!(
        row.file.as_str(),
        app.config.display().to_string(),
        "the warning must point at the missing config"
    );
    assert_eq!(
        row.location.as_str(),
        vespera::app::shorten_path(&app.config),
        "the warning location must be the shortened config path"
    );
    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
}

/// Removes the main config and refreshes, so the Dashboard first-run card shows.
fn stage_missing_config(app: &TestApp) {
    std::fs::remove_file(&app.config).unwrap();
    app.ui.invoke_refresh();
    settle(250);
}

#[test]
fn missing_config_offers_create_configuration() {
    let app = TestApp::new("create-offer", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    stage_missing_config(&app);

    assert!(
        app.ui.get_config_missing(),
        "the Dashboard must offer to create the missing config"
    );
    assert_eq!(
        app.ui.get_config_missing_path().as_str(),
        vespera::app::shorten_path(&app.config),
        "the card must name the shortened config path"
    );
    assert!(
        app.ui.get_config_missing_path().starts_with("~/"),
        "the card path must be shortened under the home directory: {:?}",
        app.ui.get_config_missing_path()
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "editing must stay disabled until the file exists"
    );
    assert!(!app.ui.get_creating_config());
    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
    assert!(
        find_accessible_text(&app, "No configuration yet").is_some(),
        "the first-run card body must render"
    );

    let button = app.find_button("Create configuration");
    assert_eq!(button.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(
        button.accessible_label().as_deref(),
        Some("Create configuration")
    );
    assert_eq!(
        button.accessible_enabled(),
        Some(true),
        "the create button must be reachable and enabled"
    );
}

#[test]
fn create_configuration_writes_the_starter_file() {
    use std::os::unix::fs::PermissionsExt;

    let app = TestApp::new(
        "create-success",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    stage_missing_config(&app);
    assert!(app.ui.get_config_missing());

    app.find_button("Create configuration")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    settle(250);

    // Hardcoded on purpose: the starter is a user-visible contract, not a
    // private constant the test should follow.
    const EXPECTED: &str = "# Vespera created this file. Umbriel uses built-in defaults for anything unset.\n# Comments and formatting are preserved when Vespera edits values.\n";
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        EXPECTED,
        "the starter file must contain exactly the two comment lines"
    );
    let mode = std::fs::metadata(&app.config).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644, "the starter file must be user read/write");

    assert!(
        !app.ui.get_config_missing(),
        "the card must clear once the file exists"
    );
    assert_eq!(
        app.ui.get_config_missing_path().as_str(),
        "",
        "the card path must clear with the card"
    );
    assert!(
        app.ui.get_editing_enabled(),
        "editing must be enabled after creation"
    );
    assert!(
        !app.ui.get_creating_config(),
        "the busy flag must clear after creation"
    );
    assert!(
        app.ui.get_error_message().is_empty(),
        "a successful creation must not surface an error: {:?}",
        app.ui.get_error_message()
    );
    let status = app.ui.get_status_left();
    assert!(
        status.starts_with("Created "),
        "the status must report creation: {status:?}"
    );
    assert!(
        status.contains(&vespera::app::shorten_path(&app.config)),
        "the status must name the shortened path: {status:?}"
    );
    assert!(
        app.find_button_opt("Create configuration").is_none(),
        "the first-run card must be gone after creation"
    );
}

#[test]
fn create_configuration_refuses_a_file_that_appeared() {
    let app = TestApp::new("create-race", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    stage_missing_config(&app);
    assert!(app.ui.get_config_missing());

    let existing = "[appearance]\ncorner_radius = 42\n";
    std::fs::write(&app.config, existing).unwrap();
    app.find_button("Create configuration")
        .invoke_accessible_default_action();
    settle(250);

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        existing,
        "a refused creation must never touch the file that appeared"
    );
    let error = app.ui.get_error_message();
    assert!(
        error.contains("already exists"),
        "the refusal must explain the existing file: {error:?}"
    );
    assert!(
        error.contains("will not overwrite"),
        "the refusal must say the file is kept: {error:?}"
    );

    // The refusal reconciles with the file that appeared: the card clears,
    // editing turns on for the user-owned path, and the refusal stays visible.
    assert!(
        !app.ui.get_config_missing(),
        "the card must clear once the file exists"
    );
    assert!(
        app.ui.get_config_missing_path().is_empty(),
        "the card path must clear with the card"
    );
    assert!(
        app.ui.get_editing_enabled(),
        "editing must turn on for the user-owned file"
    );
    assert!(
        find_accessible_text(&app, "No configuration yet").is_none(),
        "the first-run card body must be gone"
    );

    // The reloaded model must reflect the file that appeared, not the stale
    // model from before it existed.
    app.click_sidebar("Appearance");
    assert_eq!(
        setting_row_for_key(&app, "appearance.corner_radius")
            .value
            .as_str(),
        "42",
        "the reconciled model must load the existing value"
    );
}

#[test]
fn create_configuration_validation_failure_leaves_nothing_behind() {
    let app = TestApp::with_validate(
        "create-invalid",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"unexpected key","file":null,"line":null,"column":null}]}"#,
    );
    stage_missing_config(&app);
    assert!(app.ui.get_config_missing());

    app.find_button("Create configuration")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        !app.config.exists(),
        "a failed validation must not install the config"
    );
    let leftovers: Vec<String> = std::fs::read_dir(app.config.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".vespera-create-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "a failed validation must remove its temporary candidate: {leftovers:?}"
    );

    let error = app.ui.get_error_message();
    assert!(
        error.contains("Could not create"),
        "the failure must be surfaced: {error:?}"
    );
    assert!(
        error.contains("unexpected key"),
        "the diagnostic message must be surfaced: {error:?}"
    );
    assert!(
        error.contains("(1 error)"),
        "the diagnostic count must be surfaced: {error:?}"
    );
    assert!(
        app.ui.get_config_missing(),
        "the card must stay while no valid file exists"
    );
    assert!(!app.ui.get_editing_enabled());
}

#[test]
fn create_configuration_is_not_offered_outside_the_user_config() {
    let app = TestApp::new_outside_home(
        "create-packaged",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    std::fs::remove_file(&app.config).unwrap();
    app.ui.invoke_refresh();
    settle(250);

    assert!(
        !app.ui.get_config_missing(),
        "a missing packaged config must not offer creation"
    );
    assert_eq!(app.ui.get_config_missing_path().as_str(), "");
    assert!(
        app.find_button_opt("Create configuration").is_none(),
        "the card must not render outside the user config"
    );

    app.ui.invoke_create_config();
    settle(250);

    assert!(
        !app.config.exists(),
        "the callback must not create a file outside the user config"
    );
    assert!(
        !app.ui.get_config_missing(),
        "the card must stay hidden after the refusal"
    );
    assert!(
        app.ui
            .get_error_message()
            .contains("Refusing to create a configuration outside your user config"),
        "the refusal must be surfaced: {:?}",
        app.ui.get_error_message()
    );
}

/// Asserts a copy-offer path field names `path`, accepting the absolute path or
/// its `~`-shortened form because the card and the status line use both.
fn assert_copy_path_names(actual: &str, path: &std::path::Path, field: &str) {
    let absolute = path.display().to_string();
    let shortened = vespera::app::shorten_path(path);
    assert!(
        actual == absolute || actual == shortened,
        "{field} must name {absolute} (or {shortened}), got {actual:?}"
    );
}

#[test]
fn copy_packaged_config_is_offered_only_with_a_packaged_selection() {
    let packaged_text = "[appearance]\ncorner_radius = 8\n";

    let app = TestApp::new_discovered("copy-offered", None, Some(packaged_text), SCHEMA, false);
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();
    assert!(
        app.ui.get_config_copy_offered(),
        "a packaged config with no user config must offer the copy"
    );
    assert_copy_path_names(
        app.ui.get_config_copy_source().as_str(),
        &packaged,
        "config_copy_source",
    );
    assert_copy_path_names(
        app.ui.get_config_copy_target().as_str(),
        &user,
        "config_copy_target",
    );
    assert!(
        !app.ui.get_config_missing(),
        "a packaged selection is not a missing config; the copy offer drives the card"
    );
    assert_eq!(
        app.ui.get_config_missing_path().as_str(),
        "",
        "no creatable path is advertised while the packaged config is selected"
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "the packaged config must stay read-only while the copy is offered"
    );
    drop(app);

    let explicit =
        TestApp::new_discovered("copy-explicit", None, Some(packaged_text), SCHEMA, true);
    assert!(
        !explicit.ui.get_config_copy_offered(),
        "an explicit --config must not offer a copy"
    );
    drop(explicit);

    let existing = TestApp::new_discovered(
        "copy-user-present",
        Some("[appearance]\ncorner_radius = 12\n"),
        Some(packaged_text),
        SCHEMA,
        false,
    );
    assert!(
        !existing.ui.get_config_copy_offered(),
        "an existing user config must not offer a copy"
    );
    drop(existing);
}

#[test]
fn copy_packaged_config_succeeds_when_validation_reports_only_warnings() {
    const PACKAGED: &str =
        "[include]\nfiles = [\"appearance.toml\"]\n\n[general]\nmod_key = \"Super\"\n";
    let app = TestApp::new_discovered("copy-warning-only", None, Some(PACKAGED), SCHEMA, false);
    let user = app.user_config_path();
    // Umbriel sets `valid: false` whenever any diagnostic exists, including
    // warnings. A warning-only include notice must not block the copy.
    std::fs::write(
        app.fixture_dir().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"warning","message":"include not found: appearance.toml (from config.toml)","file":"config.toml","line":2,"column":10}]}"#,
    )
    .unwrap();

    app.ui.invoke_copy_config();
    settle(250);

    assert!(
        user.exists(),
        "a warning-only validation must not block the copy; {} is absent and the error was {:?}",
        user.display(),
        app.ui.get_error_message()
    );
    assert_eq!(
        std::fs::read(&user).unwrap(),
        PACKAGED.as_bytes(),
        "the copy must write the packaged bytes exactly"
    );
    assert!(
        app.ui.get_editing_enabled(),
        "the copied config must become editable"
    );
    assert!(
        !app.ui.get_config_copy_offered(),
        "the offer must clear after a successful copy"
    );
    assert!(
        app.ui.get_error_message().is_empty(),
        "a warning-only copy is a success, not an error: {:?}",
        app.ui.get_error_message()
    );

    let status = app.ui.get_status_left();
    assert!(
        status.contains("1 warning"),
        "the status line must count the warning after a successful copy: {status:?}"
    );
    assert!(
        status.contains("include not found: appearance.toml"),
        "the status line must name the warning message, not only a count: {status:?}"
    );

    let warning_rows: Vec<String> = (0..app.ui.get_diagnostics().row_count())
        .filter_map(|index| app.ui.get_diagnostics().row_data(index))
        .filter(|row| row.severity.as_str() == "warning")
        .map(|row| row.message.to_string())
        .collect();
    let surfaced = format!(
        "{} {} {}",
        app.ui.get_status_left(),
        app.ui.get_config_action_status(),
        warning_rows.join(" ")
    );
    assert!(
        surfaced.contains("appearance.toml"),
        "the warning must be reported after success and name the include; status {:?}, action {:?}, warnings {:?}",
        app.ui.get_status_left(),
        app.ui.get_config_action_status(),
        warning_rows
    );
}

#[test]
fn copy_packaged_config_is_not_offered_when_the_user_config_path_is_not_user_owned() {
    let app = TestApp::new_discovered_with_unowned_user_config(
        "copy-unowned-target",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    let user = app.user_config_path();
    let packaged_tree = app
        .packaged_config_path()
        .parent()
        .and_then(std::path::Path::parent)
        .expect("the packaged config sits under the packaged tree root")
        .to_path_buf();

    assert!(
        std::fs::symlink_metadata(&user).is_err(),
        "the arranged target must be absent so a copy offer could be computed: {}",
        user.display()
    );
    assert_eq!(
        std::fs::canonicalize(user.parent().unwrap()).unwrap(),
        std::fs::canonicalize(&packaged_tree).unwrap(),
        "the arranged target must resolve into the packaged tree, not the user roots"
    );
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&app.packaged_config_path()),
        "the packaged config must be the selected config, or the offer predicate is never exercised"
    );
    assert!(
        !app.ui.get_config_missing(),
        "a packaged selection must not be treated as a missing config"
    );
    assert!(
        !app.ui.get_config_copy_offered(),
        "a copy must not be offered for a user config path that resolves outside the user roots: source {:?}, target {}",
        app.ui.get_config_copy_source(),
        user.display()
    );
}

#[test]
fn copy_packaged_config_writes_exact_bytes_and_enables_editing() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    const PACKAGED: &str = "# packaged defaults\n[appearance]\ncorner_radius = 8  # keep this comment\n\n[general]\nmod_key = \"Super\"\n";
    let app = TestApp::new_discovered("copy-exact", None, Some(PACKAGED), SCHEMA, false);
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();
    let before_bytes = std::fs::read(&packaged).unwrap();
    let before = std::fs::metadata(&packaged).unwrap();

    app.ui.invoke_copy_config();
    settle(250);

    assert!(
        user.exists(),
        "the copy must create the user config at {}",
        user.display()
    );
    assert_eq!(
        std::fs::read(&user).unwrap(),
        before_bytes,
        "the copy must write the packaged bytes exactly"
    );
    let mode = std::fs::metadata(&user).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644, "the copied config must be user read/write");
    assert!(
        app.ui.get_editing_enabled(),
        "the copied config must become editable"
    );
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&user),
        "the editor must switch to the user config"
    );
    assert!(
        !app.ui.get_config_copy_offered(),
        "the offer must clear after a successful copy"
    );
    assert!(
        !app.ui.get_config_missing(),
        "a copied config must end the first-run state"
    );
    assert!(
        app.ui.get_error_message().is_empty(),
        "a successful copy must not surface an error: {:?}",
        app.ui.get_error_message()
    );

    let after = std::fs::metadata(&packaged).unwrap();
    assert_eq!(
        std::fs::read(&packaged).unwrap(),
        before_bytes,
        "the copy must not rewrite the packaged config"
    );
    assert_eq!(
        after.ino(),
        before.ino(),
        "the copy must not replace the packaged config"
    );
    assert_eq!(
        (after.mtime(), after.mtime_nsec()),
        (before.mtime(), before.mtime_nsec()),
        "the copy must not touch the packaged config"
    );
}

#[test]
fn copy_packaged_config_refuses_an_existing_target() {
    let app = TestApp::new_discovered(
        "copy-race",
        None,
        Some("[appearance]\ncorner_radius = 8\n"),
        SCHEMA,
        false,
    );
    let user = app.user_config_path();

    let existing = "[appearance]\ncorner_radius = 42\n";
    std::fs::create_dir_all(user.parent().unwrap()).unwrap();
    std::fs::write(&user, existing).unwrap();
    assert!(
        app.ui.get_config_copy_offered(),
        "the copy offer must exist before the target appears; otherwise the refusal proves nothing"
    );
    app.ui.invoke_copy_config();
    settle(250);

    assert_eq!(
        std::fs::read_to_string(&user).unwrap(),
        existing,
        "a refused copy must never touch the file that appeared"
    );
    let error = app.ui.get_error_message();
    assert!(
        !error.is_empty(),
        "the refusal must be surfaced as an error"
    );
    assert!(
        !app.ui.get_config_copy_offered(),
        "the card must drop an offer once the target exists: the copy is impossible"
    );
}

#[test]
fn copy_packaged_config_leaves_nothing_when_validation_fails() {
    const PACKAGED: &str = "[appearance]\ncorner_radius = 8\n";
    let app = TestApp::new_discovered("copy-invalid", None, Some(PACKAGED), SCHEMA, false);
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();

    std::fs::write(
        app.fixture_dir().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"copied config rejected","file":null,"line":null,"column":null}]}"#,
    )
    .unwrap();

    assert!(
        app.ui.get_config_copy_offered(),
        "the copy offer must exist before the callback; otherwise the failure below is an early refusal, not a validation block"
    );

    app.ui.invoke_copy_config();
    settle(250);

    assert!(
        !user.exists(),
        "a failed validation must not install the copied config: {}",
        user.display()
    );
    assert_eq!(
        std::fs::read(&packaged).unwrap(),
        PACKAGED.as_bytes(),
        "the packaged config must be unchanged by a failed copy"
    );
    let error = app.ui.get_error_message();
    assert!(
        error.contains("copied config rejected"),
        "the surfaced error must be the validation message, not an early refusal: {error:?}"
    );
    assert!(
        error.contains("(1 error)"),
        "the surfaced error must count the blocking error: {error:?}"
    );

    let user_dir = user.parent().unwrap();
    let mut leftovers: Vec<String> = std::fs::read_dir(user_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    leftovers.sort();
    assert!(
        leftovers
            .iter()
            .all(|name| !name.contains(".vespera-create-")),
        "a failed validation must remove its temporary candidate: {leftovers:?}"
    );
    assert!(
        leftovers.iter().all(|name| !name.ends_with(".tmp")),
        "a failed validation must not leave any temp file behind: {leftovers:?}"
    );
    assert!(
        leftovers.is_empty(),
        "a failed validation must leave the user config directory empty: {leftovers:?}"
    );
}

#[test]
fn copy_packaged_config_warns_about_includes_it_does_not_copy() {
    const PACKAGED: &str =
        "[include]\nfiles = [\"appearance.toml\"]\n\n[general]\nmod_key = \"Super\"\n";
    let app = TestApp::new_discovered("copy-includes", None, Some(PACKAGED), SCHEMA, false);
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();

    let notice = app.ui.get_config_copy_notice();
    assert!(
        notice.contains("appearance.toml"),
        "the notice must name the include entry: {notice:?}"
    );

    app.ui.invoke_copy_config();
    settle(250);

    assert!(
        user.exists(),
        "the copy must still succeed with includes present"
    );
    let copied = std::fs::read(&user).unwrap();
    assert_eq!(
        copied,
        PACKAGED.as_bytes(),
        "the include line must be copied verbatim"
    );
    assert!(
        String::from_utf8_lossy(&copied).contains("files = [\"appearance.toml\"]"),
        "the target must still contain the include line"
    );
    assert_eq!(
        std::fs::read(&packaged).unwrap(),
        PACKAGED.as_bytes(),
        "the packaged config must be unchanged by the copy"
    );
}

#[test]
fn copy_packaged_config_preserves_comments_and_formatting() {
    const PACKAGED: &str = r#"# Leading comment, kept verbatim.

[appearance]
corner_radius =    8    # trailing comment, double spaces

[general]
mod_key = { value = "Super", repeat = false }   # inline table

[packaged]
  nested = { keep = "as-is" }
"#;
    let app = TestApp::new_discovered("copy-formatting", None, Some(PACKAGED), SCHEMA, false);
    let user = app.user_config_path();

    app.ui.invoke_copy_config();
    settle(250);

    assert!(
        user.exists(),
        "the copy must create the user config at {}",
        user.display()
    );
    assert_eq!(
        std::fs::read(&user).unwrap(),
        PACKAGED.as_bytes(),
        "the copy must be byte-identical, comments and spacing included"
    );
}

#[test]
fn copy_card_renders_both_actions_with_accessible_labels() {
    let app = TestApp::new_discovered(
        "copy-card",
        None,
        Some("[include]\nfiles = [\"appearance.toml\"]\n"),
        SCHEMA,
        false,
    );
    assert!(
        app.ui.get_config_copy_offered(),
        "the packaged fixture must produce a copy offer for the card"
    );

    assert!(
        find_accessible_text(&app, "Copy the packaged configuration").is_some(),
        "the card heading must offer the copy"
    );
    let copy = app.find_button("Copy configuration");
    assert_eq!(copy.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(
        copy.accessible_enabled(),
        Some(true),
        "the copy button must be reachable and enabled"
    );
    let blank = app.find_button("Create blank configuration");
    assert_eq!(blank.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(
        blank.accessible_enabled(),
        Some(true),
        "the blank alternative must be reachable and enabled"
    );
    assert!(
        find_accessible_text(&app, "No configuration yet").is_none(),
        "the first-run body must not render while the copy is offered"
    );
    // Journeys hold a process-wide serial guard, so the first app must drop
    // before the default-card app is constructed.
    drop(app);

    let missing = TestApp::new(
        "copy-card-missing",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    stage_missing_config(&missing);

    assert!(
        find_accessible_text(&missing, "No configuration yet").is_some(),
        "the default first-run card must still render when no copy is offered"
    );
    assert!(
        find_accessible_text(&missing, "Copy the packaged configuration").is_none(),
        "the copy heading must not render without an offer"
    );
    let create = missing.find_button("Create configuration");
    assert_eq!(create.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(
        create.accessible_enabled(),
        Some(true),
        "the single create button must stay enabled"
    );
    assert!(
        missing.find_button_opt("Copy configuration").is_none(),
        "the copy action must not render without an offer"
    );
    assert!(
        missing
            .find_button_opt("Create blank configuration")
            .is_none(),
        "the blank alternative belongs to the copy card only"
    );
}

#[test]
fn refresh_promotes_a_user_config_over_the_selected_packaged_config() {
    use std::os::unix::fs::MetadataExt;

    let packaged_text = "[appearance]\ncorner_radius = 8\n";
    let app = TestApp::new_discovered(
        "promote-user-config",
        None,
        Some(packaged_text),
        SCHEMA,
        false,
    );
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged),
        "the packaged config must be selected while the user config is absent"
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "a packaged config must start read-only"
    );
    assert!(!app.ui.get_config_missing());
    assert_eq!(
        app.ui.get_config_files().row_count(),
        0,
        "a packaged config has no user-owned file inventory"
    );

    let before_bytes = std::fs::read(&packaged).unwrap();
    let before = std::fs::metadata(&packaged).unwrap();

    std::fs::create_dir_all(user.parent().unwrap()).unwrap();
    std::fs::write(&user, "[appearance]\ncorner_radius = 12\n").unwrap();
    app.ui.invoke_refresh();
    settle(250);

    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&user),
        "Refresh must promote the user config that appeared"
    );
    assert_eq!(
        app.ui.get_status_left().as_str(),
        format!("Using {}", vespera::app::shorten_path(&user)),
        "promotion must name the adopted root in the status line"
    );
    assert!(
        app.ui.get_editing_enabled(),
        "the promoted user config must be editable"
    );
    assert!(!app.ui.get_config_missing());
    assert_eq!(
        app.ui.get_config_files().row_count(),
        1,
        "the promoted config must be the main inventory entry"
    );

    let after = std::fs::metadata(&packaged).unwrap();
    assert_eq!(
        std::fs::read(&packaged).unwrap(),
        before_bytes,
        "promotion must not rewrite the packaged config"
    );
    assert_eq!(
        after.ino(),
        before.ino(),
        "promotion must not replace the packaged config"
    );
    assert_eq!(
        (after.mtime(), after.mtime_nsec()),
        (before.mtime(), before.mtime_nsec()),
        "promotion must not touch the packaged config"
    );
}

#[test]
fn refresh_keeps_an_explicit_config_when_a_user_config_appears() {
    let app = TestApp::new_discovered(
        "explicit-config-pinned",
        None,
        Some("[appearance]\ncorner_radius = 8\n"),
        SCHEMA,
        true,
    );
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged)
    );

    std::fs::create_dir_all(user.parent().unwrap()).unwrap();
    std::fs::write(&user, "[appearance]\ncorner_radius = 12\n").unwrap();
    app.ui.invoke_refresh();
    settle(250);

    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged),
        "an explicit config must never be replaced by a user config that appears"
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "editing must stay off for an explicit packaged path"
    );
    assert!(!app.ui.get_config_missing());
    assert_eq!(
        app.ui.get_config_files().row_count(),
        0,
        "an explicit packaged path has no user-owned file inventory"
    );
}

#[test]
fn refresh_keeps_an_environment_pinned_config_when_a_user_config_appears() {
    let app = TestApp::new_discovered_from_environment(
        "environment-config-pinned",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    let packaged = app.packaged_config_path();
    let user = app.user_config_path();
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged),
        "VESPERA_CONFIG must select the packaged-style fixture"
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "the environment-pinned config must start read-only"
    );
    assert!(
        !app.ui.get_config_copy_offered(),
        "an environment-pinned config must not offer to copy itself over the user config"
    );
    assert!(!app.ui.get_config_missing());

    std::fs::create_dir_all(user.parent().unwrap()).unwrap();
    std::fs::write(&user, "[appearance]\ncorner_radius = 12\n").unwrap();
    app.ui.invoke_refresh();
    settle(250);

    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged),
        "an environment-pinned config must never be replaced by a user config that appears"
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "editing must stay off for an environment-pinned packaged path"
    );
    assert!(!app.ui.get_config_missing());
    assert_eq!(
        app.ui.get_config_files().row_count(),
        0,
        "an environment-pinned packaged path has no user-owned file inventory"
    );
}

#[test]
fn refresh_does_not_abandon_a_writable_main_config() {
    let app = TestApp::new_discovered(
        "no-downgrade",
        Some("[appearance]\ncorner_radius = 8\n"),
        Some("[appearance]\ncorner_radius = 4\n"),
        SCHEMA,
        false,
    );
    let user = app.user_config_path();
    let packaged = app.packaged_config_path();
    assert!(
        app.ui.get_editing_enabled(),
        "the existing user config must be editable"
    );
    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&user)
    );

    std::fs::remove_file(&user).unwrap();
    app.ui.invoke_refresh();
    settle(250);

    assert_eq!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&user),
        "a disappeared user config must keep its selected path"
    );
    assert!(
        app.ui.get_config_missing(),
        "the first-run card must return when the selected user config disappears"
    );
    assert!(!app.ui.get_editing_enabled());
    assert!(
        app.find_button_opt("Create configuration").is_some(),
        "the first-run card must be offered for the missing user config"
    );
    assert!(
        find_accessible_text(&app, "No configuration yet").is_some(),
        "the first-run card body must render"
    );
    assert_ne!(
        app.ui.get_config_line().as_str(),
        vespera::app::shorten_path(&packaged),
        "discovery must not downgrade to the packaged config"
    );
}

#[test]
fn a_new_preferred_user_config_raises_the_external_change_signal() {
    let app = TestApp::new_discovered(
        "watch-promoted-config",
        None,
        Some("[appearance]\ncorner_radius = 8\n"),
        SCHEMA,
        false,
    );
    let user = app.user_config_path();
    assert!(
        app.ui.get_external_change_message().is_empty(),
        "a fresh watcher must start with no pending change"
    );

    std::fs::create_dir_all(user.parent().unwrap()).unwrap();
    std::fs::write(&user, "[appearance]\ncorner_radius = 12\n").unwrap();
    // The one-second timer's path.
    app.ui.invoke_check_files();

    let message = app.ui.get_external_change_message();
    assert!(
        message.contains(&vespera::app::shorten_path(&user)),
        "creating the preferred user config must raise the external-change banner: {message:?}"
    );
}

#[test]
fn create_configuration_button_shows_a_busy_state() {
    let app = TestApp::new("create-busy", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    stage_missing_config(&app);

    app.ui.set_creating_config(true);
    settle(100);

    let busy = app.find_button("Creating the configuration file");
    assert_eq!(
        busy.accessible_role(),
        Some(AccessibleRole::Button),
        "the busy state must keep the button role"
    );
    assert_eq!(
        busy.accessible_label().as_deref(),
        Some("Creating the configuration file"),
        "the busy state must expose its own label"
    );
    assert_eq!(
        busy.accessible_enabled(),
        Some(false),
        "the busy button must be disabled"
    );
    assert!(
        app.find_button_opt("Create configuration").is_none(),
        "the idle label must not remain while creating"
    );

    app.ui.set_creating_config(false);
    settle(100);
    let idle = app.find_button("Create configuration");
    assert_eq!(
        idle.accessible_enabled(),
        Some(true),
        "the button must re-enable when the busy flag clears"
    );
    assert!(
        app.find_button_opt("Creating the configuration file")
            .is_none(),
        "the busy label must clear with the busy flag"
    );
}

#[test]
fn create_configuration_button_fires_from_the_accessible_action() {
    let app = TestApp::new(
        "create-keyboard",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
    );
    stage_missing_config(&app);

    // The public testing backend exposes no key-event dispatch without the
    // crate's `internal`/`ffi` features, so exercise the accessible default
    // action: `PrimaryButton` wires it to the same `clicked` callback as its
    // Return/Space key handler, which is the keyboard path the component
    // exposes to assistive technology.
    let button = app.find_button("Create configuration");
    assert_eq!(button.accessible_role(), Some(AccessibleRole::Button));
    assert_eq!(button.accessible_enabled(), Some(true));
    button.invoke_accessible_default_action();
    settle(250);

    assert!(
        app.config.exists(),
        "the accessible default action must create the file"
    );
    assert!(!app.ui.get_config_missing());
    assert!(app.ui.get_editing_enabled());
    assert!(
        app.ui.get_status_left().starts_with("Created "),
        "the keyboard path must set the same status: {:?}",
        app.ui.get_status_left()
    );
}

#[test]
fn broken_schema_is_reported_without_crashing() {
    let app = TestApp::new("schema-error", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    let binary = app.config.parent().unwrap().join("umbriel");
    std::fs::write(app.config.parent().unwrap().join("schema.json"), "not json").unwrap();

    app.find_button("Refresh")
        .invoke_accessible_default_action();
    settle(250);

    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");
    let diagnostics = app.ui.get_diagnostics();
    assert_eq!(
        diagnostics.row_count(),
        1,
        "a broken schema must be the only diagnostic for a valid config"
    );
    let row = diagnostics.row_data(0).unwrap();
    assert_eq!(row.severity.as_str(), "error");
    assert!(
        row.message
            .starts_with("Could not read the Umbriel schema: "),
        "the schema failure must be named: {}",
        row.message
    );
    assert!(
        row.message
            .contains("could not parse the Umbriel schema JSON"),
        "the parse failure must be surfaced: {}",
        row.message
    );
    assert_eq!(
        row.file.as_str(),
        binary.display().to_string(),
        "the diagnostic must name the binary that returned the bad schema"
    );
    assert_eq!(
        row.location.as_str(),
        vespera::app::shorten_path(&binary),
        "the diagnostic location must be the shortened binary path"
    );
}

#[test]
fn a_packaged_config_stays_read_only() {
    let app = TestApp::new_outside_home(
        "packaged",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    assert!(!app.ui.get_editing_enabled());
    app.click_sidebar("Appearance");
    assert!(!app.ui.get_editing_enabled());
    let editable: usize = app
        .ui
        .get_groups()
        .iter()
        .map(|group| group.rows.iter().filter(|row| row.editable).count())
        .sum();
    assert_eq!(editable, 0);

    // File Routing requires a writable user config: `section_is_visible` drops
    // the sidebar row, and `render` normalizes `current_section` to Dashboard
    // through `ensure_visible_section`, so the CLI's direct `--section routing`
    // path lands on Dashboard too. Revisit this pin if the page ever becomes
    // reachable while editing is disabled. One `TestApp` holds the harness's
    // serial guard, so the first app goes first.
    assert!(
        ElementQuery::from_root(&app.ui)
            .match_type_name("SidebarItem")
            .match_accessible_label("File Routing")
            .find_first()
            .is_none(),
        "a read-only config should not offer the File Routing page"
    );

    drop(app);
    let routing = TestApp::new_outside_home_in_section(
        "packaged-routing",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
        "routing",
    );
    assert_eq!(
        routing.ui.get_page_title().as_str(),
        "Dashboard",
        "a read-only config should not open the File Routing page directly"
    );
    assert!(!routing.ui.get_editing_enabled());
}

#[test]
fn settings_groups_fold_one_at_a_time() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].blur", "type": "bool", "default": false},
            {"path": "window_rule[].effects.blur", "type": "bool", "default": false}
        ]
    }"#;
    let app = TestApp::new(
        "groups",
        "[[window_rule]]\nmatch.app_id = \"^kitty$\"\nblur = false\n",
        schema,
    );
    app.click_sidebar("Window Rules");

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 3);
    assert_eq!(groups.row_data(0).unwrap().title.as_str(), "Match");
    assert!(!groups.row_data(0).unwrap().collapsed);
    assert!(groups.row_data(1).unwrap().collapsed);

    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    let groups = app.ui.get_groups();
    assert!(groups.row_data(0).unwrap().collapsed);
    assert!(!groups.row_data(1).unwrap().collapsed);
    assert!(groups.row_data(2).unwrap().collapsed);
}

#[test]
fn clicking_a_group_tab_scrolls_its_section_into_view() {
    let mut options = Vec::new();
    for group in 0..20 {
        for key in ["one", "two"] {
            options.push(format!(
                r#"{{"path": "appearance.group_{group}.{key}", "type": "bool", "default": false}}"#
            ));
        }
    }
    let schema = format!(
        r#"{{"version": "test", "options": [{}]}}"#,
        options.join(",")
    );

    let app = TestApp::new("group-scroll", "[appearance]\n", &schema);
    set_window_size(&app, 1180, 780);
    assert_eq!(
        logical_window_size(&app),
        (1180.0, 780.0),
        "the geometry journey needs the component laid out at 1180x780"
    );
    app.click_sidebar("Appearance");

    app.find_group_tab("Group 10")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let header = app.find_group_header("Group 10").absolute_position();
    let (_, window_height) = logical_window_size(&app);
    assert!(
        header.y >= 88.0,
        "the Group 10 header was scrolled above the page header: y={}",
        header.y
    );
    assert!(
        header.y < 300.0,
        "expected the Group 10 header near the top of the {} px window, got y={}",
        window_height,
        header.y
    );
}

#[test]
fn advanced_filter_reveals_and_hides_raw_toml() {
    let app = TestApp::new("advanced", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    let sections = |app: &TestApp| -> Vec<String> {
        app.ui
            .get_sections()
            .iter()
            .map(|section| section.label.to_string())
            .collect()
    };

    assert!(!sections(&app).iter().any(|label| label == "Raw TOML"));
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    assert!(sections(&app).iter().any(|label| label == "Raw TOML"));
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    assert!(!sections(&app).iter().any(|label| label == "Raw TOML"));
}

#[test]
fn window_picker_adds_match_fields_without_replacing_them() {
    let app = TestApp::new(
        "picker",
        "[[window_rule]]\nmatch.app_id = \"^kitty$\"\nblur = false\n",
        RULE_SCHEMA,
    );
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"app_id": "firefox", "title": "Docs", "workspace": "DP-1:1", "floating": false}]"#,
    )
    .unwrap();

    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Window Rules");
    app.find_button("Detect").invoke_accessible_default_action();
    assert!(app.ui.get_picker_open());
    assert_eq!(app.ui.get_picker_items().row_count(), 1);

    app.find_button("firefox Docs")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_picker_open());
    assert!(app.ui.get_dirty());
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    assert_eq!(
        app.find_text_input("List item 1")
            .accessible_value()
            .as_deref(),
        Some("^kitty$")
    );
    assert_eq!(
        app.find_text_input("List item 2")
            .accessible_value()
            .as_deref(),
        Some("firefox")
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let app_ids = saved
        .get("window_rule")
        .and_then(|rules| rules.get(0))
        .and_then(|rule| rule.get("match"))
        .and_then(|matcher| matcher.get("app_id"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        app_ids,
        &[
            toml::Value::String("^kitty$".into()),
            toml::Value::String("firefox".into())
        ]
    );
}

#[test]
fn autostart_picker_adds_a_running_application() {
    let app = TestApp::new(
        "autostart-picker",
        "[general]\nautostart = [\"kitty\"]\n",
        SCHEMA,
    );
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"app_id": "firefox", "title": "Docs", "pid": 0}]"#,
    )
    .unwrap();

    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("General");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    app.find_button("Pick app…")
        .invoke_accessible_default_action();
    assert!(app.ui.get_picker_open());
    assert!(app.ui.get_picker_autostart());
    assert_eq!(app.ui.get_picker_items().row_count(), 1);

    app.find_button("firefox Docs")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_picker_open());
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let items = saved
        .get("general")
        .and_then(|table| table.get("autostart"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        items,
        &[
            toml::Value::String("kitty".into()),
            toml::Value::String("firefox".into())
        ]
    );
}

/// Mirrors the app's private `shell_quote` helper: an already-safe token is
/// returned as is, and anything else is single-quoted with embedded quotes
/// escaped. The journey uses it to pin *which* command the picker stages; the
/// quoting rule itself is unit-tested in `src/app.rs`.
fn quoted_launch_command(command: &str) -> String {
    if !command.is_empty()
        && command
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_./:@".contains(character))
    {
        command.to_string()
    } else {
        format!("'{}'", command.replace('\'', "'\\''"))
    }
}

/// The picker's PID branch must stage the bare app ID reported by
/// `umbriel windows`, not the process's `/proc/<pid>/exe`.
#[test]
fn autostart_picker_pid_branch_uses_the_window_app_id() {
    let app = TestApp::new(
        "autostart-picker-pid",
        "[general]\nautostart = [\"kitty\"]\n",
        SCHEMA,
    );
    // The test process itself stands in for the running application. Its
    // `/proc/<pid>/exe` is this test binary, but the picker must not read it.
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        format!(
            r#"[{{"app_id": "firefox", "title": "Docs", "pid": {}}}]"#,
            std::process::id()
        ),
    )
    .unwrap();

    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("General");
    settle(500);
    app.find_button("Pick app…")
        .invoke_accessible_default_action();
    assert!(app.ui.get_picker_open());
    assert!(app.ui.get_picker_autostart());
    assert_eq!(app.ui.get_picker_items().row_count(), 1);

    app.find_button("firefox Docs")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_picker_open());
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let items = saved
        .get("general")
        .and_then(|table| table.get("autostart"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        items,
        &[
            toml::Value::String("kitty".into()),
            toml::Value::String("firefox".into())
        ],
        "the picker's PID branch must save the window app ID"
    );
    let exe = std::env::current_exe().expect("the test process has an executable path");
    let exe = exe
        .to_str()
        .expect("the test executable path is UTF-8 in this build");
    let host_exe = quoted_launch_command(exe);
    assert!(
        !items
            .iter()
            .any(|item| item.as_str() == Some(host_exe.as_str())),
        "the picker must not save the host executable {host_exe:?}, got {items:?}"
    );
}

#[test]
fn environment_named_entries_are_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "environment.<name>", "type": "string", "default": ""}
        ]
    }"#;
    let app = TestApp::new("environment", "[environment]\nFOO = \"bar\"\n", schema);
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Environment");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 1);
    let row = groups.row_data(0).unwrap().rows.row_data(0).unwrap();
    assert_eq!(row.label.as_str(), "FOO");
    assert!(row.editable);

    let value = app.find_text_input("FOO");
    value.mock_single_click(slint::platform::PointerEventButton::Left);
    value.set_accessible_value("baz");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("environment")
            .and_then(|table| table.get("FOO"))
            .and_then(toml::Value::as_str),
        Some("baz")
    );
}

#[test]
fn effects_named_entries_are_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "effects.preset.<name>.radius", "type": "int", "min": 0, "max": 100},
            {"path": "effects.pool.<name>.selection", "type": "enum", "values": ["unused_first", "round_robin", "random"], "default": "unused_first"}
        ]
    }"#;
    let app = TestApp::new(
        "effects-named",
        "[effects.preset.glow]\nradius = 12\n\n[effects.pool.main]\nselection = \"random\"\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Effects");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 2);
    assert_eq!(groups.row_data(0).unwrap().title.as_str(), "Preset · glow");
    assert_eq!(groups.row_data(1).unwrap().title.as_str(), "Pool · main");
    assert_eq!(
        groups.row_data(0).unwrap().rows.row_data(0).unwrap().label,
        "Radius"
    );
    assert!(
        groups
            .row_data(0)
            .unwrap()
            .rows
            .row_data(0)
            .unwrap()
            .editable
    );
    assert!(
        groups
            .row_data(1)
            .unwrap()
            .rows
            .row_data(0)
            .unwrap()
            .editable
    );

    let radius = app.find_slider("Radius");
    radius.invoke_accessible_increment_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert!(
        saved
            .get("effects")
            .and_then(|effects| effects.get("preset"))
            .and_then(|presets| presets.get("glow"))
            .and_then(|preset| preset.get("radius"))
            .and_then(toml::Value::as_integer)
            .is_some_and(|radius| radius > 12)
    );
}

#[test]
fn animation_named_entries_are_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.springs.<name>.damping", "type": "float", "min": 0.01, "max": 5.0},
            {"path": "animation.beziers.<name>", "type": "float_array", "format": "bezier"}
        ]
    }"#;
    let app = TestApp::new(
        "animation-named",
        "[animation.springs.bouncy]\ndamping = 1.5\n\n[animation.beziers]\nease = [0.1, 0.2, 0.3, 1.0]\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Animation");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 2);
    assert_eq!(
        groups.row_data(0).unwrap().title.as_str(),
        "Spring · bouncy"
    );
    assert_eq!(groups.row_data(1).unwrap().title.as_str(), "Beziers");
    assert_eq!(
        groups.row_data(0).unwrap().rows.row_data(0).unwrap().label,
        "Damping"
    );
    assert_eq!(
        groups.row_data(1).unwrap().rows.row_data(0).unwrap().label,
        "ease"
    );
    assert!(
        groups
            .row_data(0)
            .unwrap()
            .rows
            .row_data(0)
            .unwrap()
            .editable
    );
    assert!(
        groups
            .row_data(1)
            .unwrap()
            .rows
            .row_data(0)
            .unwrap()
            .editable
    );

    app.find_group_header("Beziers")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    let item = app.find_text_input("List item 1");
    item.mock_single_click(slint::platform::PointerEventButton::Left);
    item.set_accessible_value("0.2");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("animation")
            .and_then(|animation| animation.get("beziers"))
            .and_then(|beziers| beziers.get("ease"))
            .and_then(toml::Value::as_array)
            .and_then(|values| values.first())
            .and_then(toml::Value::as_float),
        Some(0.2)
    );
}

#[test]
fn input_device_rows_edit_by_index() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "input.device[].name", "type": "string", "default": ""},
            {"path": "input.device[].tap", "type": "bool", "default": true}
        ]
    }"#;
    let app = TestApp::new(
        "input-device",
        "[[input.device]]\nname = \"Touchpad\"\ntap = true\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Input");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    let group = groups
        .iter()
        .find(|group| group.title.as_str() == "Device · Touchpad")
        .expect("Touchpad group");
    assert_eq!(group.rows.row_count(), 2);
    assert!(group.rows.row_data(1).unwrap().editable);

    app.find_switch("Tap").invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("input")
            .and_then(|input| input.get("device"))
            .and_then(toml::Value::as_array)
            .and_then(|devices| devices.first())
            .and_then(|device| device.get("tap"))
            .and_then(toml::Value::as_bool),
        Some(false)
    );
}

#[test]
fn global_shortcuts_named_entries_are_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "global_shortcuts.<name>.<name>", "type": "string", "format": "chord", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "global-shortcuts",
        "[global_shortcuts.\"org.example.App\"]\n\"push-to-talk\" = \"Mod+Shift+M\"\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Global Shortcuts");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 1);
    assert_eq!(
        groups.row_data(0).unwrap().title.as_str(),
        "org.example.App"
    );
    assert_eq!(
        groups.row_data(0).unwrap().rows.row_data(0).unwrap().label,
        "push-to-talk"
    );

    let chord = app.find_text_input("push-to-talk");
    chord.mock_single_click(slint::platform::PointerEventButton::Left);
    chord.set_accessible_value("Mod+Shift+T");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("global_shortcuts")
            .and_then(|shortcuts| shortcuts.get("org.example.App"))
            .and_then(|app| app.get("push-to-talk"))
            .and_then(toml::Value::as_str),
        Some("Mod+Shift+T")
    );
}

#[test]
fn search_hides_contextual_placeholder_rows() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "window_rule[].blur", "type": "bool", "default": false},
            {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}
        ]
    }"#;
    let app = TestApp::new(
        "search-placeholders",
        "[appearance]\ncorner_radius = 8\n",
        schema,
    );

    app.type_into("Search settings", "hdr");
    assert_eq!(app.ui.get_groups().row_count(), 0);

    app.type_into("Search settings", "corner_radius");
    assert_eq!(app.ui.get_groups().row_count(), 1);
}

#[test]
fn float_or_table_scalar_is_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "input.touchpad.scroll_factor", "type": "float_or_table", "min": 0.1, "max": 10.0}
        ]
    }"#;
    let app = TestApp::new(
        "scroll-factor",
        "[input.touchpad]\nscroll_factor = 1.5\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Input");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let row = app
        .ui
        .get_groups()
        .row_data(0)
        .unwrap()
        .rows
        .row_data(0)
        .unwrap();
    assert_eq!(row.kind.as_str(), "number");
    assert!(row.editable);
    assert!(row.use_slider);

    app.find_slider("Scroll factor")
        .invoke_accessible_increment_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert!(
        saved
            .get("input")
            .and_then(|input| input.get("touchpad"))
            .and_then(|touchpad| touchpad.get("scroll_factor"))
            .and_then(toml::Value::as_float)
            .is_some_and(|value| value > 1.5)
    );
}

#[test]
fn float_or_table_table_value_is_read_only() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "input.touchpad.scroll_factor", "type": "float_or_table", "min": 0.1, "max": 10.0}
        ]
    }"#;
    let app = TestApp::new(
        "scroll-factor-table",
        "[input.touchpad.scroll_factor]\nhorizontal = 1.5\nvertical = 2.0\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Input");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let row = app
        .ui
        .get_groups()
        .row_data(0)
        .unwrap()
        .rows
        .row_data(0)
        .unwrap();
    assert_eq!(row.kind.as_str(), "text");
    assert!(!row.editable);
}

#[test]
fn formatted_string_rows_have_text_controls() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.curve", "type": "string", "format": "curve", "default": "spring:1,900"},
            {"path": "effects.border", "type": "string", "format": "effect", "default": "none"},
            {"path": "hot_corners.top_left.action", "type": "string", "format": "action", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "formatted-strings",
        "[animation]\ncurve = \"spring:1,900\"\n\n[effects]\nborder = \"none\"\n\n[hot_corners.top_left]\naction = \"spawn kitty\"\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));

    app.click_sidebar("Animation");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    let curve = app.find_text_input("Curve");
    curve.mock_single_click(slint::platform::PointerEventButton::Left);
    curve.set_accessible_value("spring:1,500");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });

    app.click_sidebar("Effects");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    assert_eq!(
        app.find_text_input("Border").accessible_value().as_deref(),
        Some("none")
    );

    app.click_sidebar("Hot Corners");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("spawn kitty")
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("animation")
            .and_then(|animation| animation.get("curve"))
            .and_then(toml::Value::as_str),
        Some("spring:1,500")
    );
}

#[test]
fn search_finds_concrete_contextual_entries() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "environment.<name>", "type": "string", "default": ""},
            {"path": "window_rule[].blur", "type": "bool", "default": false},
            {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}
        ]
    }"#;
    let app = TestApp::new(
        "search-concrete",
        "[output.DP-1]\nhdr = \"on\"\n\n[environment]\nQT_QPA_PLATFORMTHEME = \"qt6ct\"\n\n[[window_rule]]\nmatch.app_id = \"^kitty$\"\nblur = true\n\n[appearance]\ncorner_radius = 8\n",
        schema,
    );

    let keys = |app: &TestApp| -> Vec<String> {
        app.ui
            .get_groups()
            .iter()
            .flat_map(|group| {
                group
                    .rows
                    .iter()
                    .map(|row| row.key.to_string())
                    .collect::<Vec<_>>()
            })
            .collect()
    };

    app.type_into("Search settings", "hdr");
    assert!(keys(&app).iter().any(|key| key == "output.DP-1.hdr"));

    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.type_into("Search settings", "QT_QPA");
    assert!(
        keys(&app)
            .iter()
            .any(|key| key == "environment.QT_QPA_PLATFORMTHEME")
    );

    app.type_into("Search settings", "kitty");
    assert!(keys(&app).iter().any(|key| key == "window_rule[0].blur"));
}

#[test]
fn keybind_table_fields_are_editable() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "keybinds.<name>", "type": "string_or_table", "default": ""},
            {"path": "keybinds.<name>.action", "type": "string", "default": ""},
            {"path": "keybinds.<name>.repeat", "type": "bool", "default": false},
            {"path": "keybinds.<name>.cooldown_ms", "type": "int", "min": 0, "max": 10000, "default": 0}
        ]
    }"#;
    let app = TestApp::new(
        "keybind-table",
        "[keybinds.\"Super+T\"]\naction = \"spawn foot\"\nrepeat = false\ncooldown_ms = 250\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+T");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 1);
    assert_eq!(
        groups.row_data(0).unwrap().title.as_str(),
        "Advanced · Super+T"
    );
    assert_eq!(groups.row_data(0).unwrap().rows.row_count(), 2);

    app.find_switch("Repeat").invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|keybinds| keybinds.get("Super+T"))
            .and_then(|keybind| keybind.get("repeat"))
            .and_then(toml::Value::as_bool),
        Some(true)
    );
}

#[test]
fn keybind_string_form_converts_when_editing_advanced_fields() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "keybinds.<name>", "type": "string_or_table", "default": ""},
            {"path": "keybinds.<name>.action", "type": "string", "default": ""},
            {"path": "keybinds.<name>.repeat", "type": "bool", "default": false}
        ]
    }"#;
    let app = TestApp::new(
        "keybind-convert",
        "[keybinds]\n\"Super+T\" = \"spawn foot\"\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+T");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 1);
    assert_eq!(
        groups.row_data(0).unwrap().title.as_str(),
        "Advanced · Super+T"
    );

    app.find_switch("Repeat").invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let keybind = saved
        .get("keybinds")
        .and_then(|keybinds| keybinds.get("Super+T"))
        .unwrap();
    assert_eq!(
        keybind.get("action").and_then(toml::Value::as_str),
        Some("spawn foot")
    );
    assert_eq!(
        keybind.get("repeat").and_then(toml::Value::as_bool),
        Some(true)
    );
}

#[test]
fn workspace_rule_layout_mode_edits() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new(
        "workspace-layout",
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Workspace Rules");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    app.find_group_header("Layout")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let groups = app.ui.get_groups();
    let mode_row = groups
        .iter()
        .find(|group| group.title.as_str() == "Layout")
        .and_then(|group| group.rows.iter().find(|row| row.label.as_str() == "Mode"))
        .expect("mode row");
    assert!(mode_row.description.contains("scrolling"));
    assert!(mode_row.description.contains("dwindle"));
    assert!(mode_row.description.contains("master"));
    assert!(mode_row.description.contains("stacking"));

    let mode = app.find_combobox("Mode");
    assert_eq!(mode.accessible_value().as_deref(), Some("dwindle"));
    mode.invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("master")
    );
    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("stacking")
    );
    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("scrolling")
    );
    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("dwindle")
    );
    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("master")
    );
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("workspace")
            .and_then(toml::Value::as_array)
            .and_then(|workspaces| workspaces.first())
            .and_then(|workspace| workspace.get("layout"))
            .and_then(|layout| layout.get("mode"))
            .and_then(toml::Value::as_str),
        Some("master")
    );
}

#[test]
fn rules_add_button_stays_inside_the_list_panel() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new(
        "rules-add-layout",
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1236, 882));
    app.click_sidebar("Workspace Rules");
    app.find_button("Add").invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let add = app.find_button("Add");
    let row = app.find_rule("Workspace web");
    let add_right = add.absolute_position().x + add.size().width;
    let row_right = row.absolute_position().x + row.size().width;
    assert!(
        add_right <= row_right + 1.0,
        "Add button ({add_right}) escaped the rule list ({row_right})"
    );
}

#[test]
fn workspace_layout_mode_dropdown_lists_all_modes() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new(
        "workspace-layout-menu",
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Workspace Rules");
    app.find_group_header("Layout")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    app.find_combobox("Mode")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    for value in ["scrolling", "dwindle", "master", "stacking"] {
        assert_eq!(
            app.find_button(value).accessible_label().as_deref(),
            Some(value)
        );
    }
    app.find_button("scrolling")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("scrolling")
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("workspace")
            .and_then(toml::Value::as_array)
            .and_then(|workspaces| workspaces.first())
            .and_then(|workspace| workspace.get("layout"))
            .and_then(|layout| layout.get("mode"))
            .and_then(toml::Value::as_str),
        Some("scrolling")
    );
}

#[test]
fn new_workspace_rule_saves_layout_mode() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new("workspace-new", "[layout]\nstacking = false\n", schema);
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Workspace Rules");
    app.find_button("Add").invoke_accessible_default_action();
    let name = app.find_text_input("Name");
    name.mock_single_click(slint::platform::PointerEventButton::Left);
    name.set_accessible_value("main");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });

    app.find_group_header("Layout")
        .invoke_accessible_default_action();
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(
        app.ui.get_error_message().is_empty(),
        "unexpected error: {}",
        app.ui.get_error_message()
    );

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("workspace")
            .and_then(toml::Value::as_array)
            .and_then(|workspaces| workspaces.first())
            .and_then(|workspace| workspace.get("layout"))
            .and_then(|layout| layout.get("mode"))
            .and_then(toml::Value::as_str),
        Some("dwindle")
    );
}

#[test]
fn rules_editor_stays_inside_minimum_window() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new(
        "rules-min-width",
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n",
        schema,
    );
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    app.click_sidebar("Workspace Rules");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    for width in [920, 1024, 1180, 1262, 1400, 1998] {
        app.ui
            .window()
            .set_size(slint::PhysicalSize::new(width, 900));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));
        let field = app.find_text_input("Name");
        let right = field.absolute_position().x + field.size().width;
        assert!(
            right <= width as f32,
            "rule editor field clipped at width {width}: {right}"
        );
    }

    // An external change rebuilds the rules page under the conflict banner.
    // The editor pane and its fields must keep the centered column width.
    set_window_size(&app, 920, 600);
    let expected_scroll = rule_scroll_width(920.0);
    let before = rule_editor_scroll(&app).size().width;
    assert!(
        (before - expected_scroll).abs() <= 1.0,
        "rule editor pane width {before} != {expected_scroll} at 920x600"
    );
    app.find_text_input("Name");

    std::fs::write(
        &app.config,
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n# external change\n",
    )
    .unwrap();
    app.ui.invoke_check_files();
    settle(300);
    assert!(
        app.ui.get_external_change_message().contains("config.toml"),
        "the external edit was not detected"
    );
    assert!(
        app.find_text_input_opt("Name").is_some(),
        "the rule editor's Name field disappeared after the external-change rebuild"
    );
    let after = rule_editor_scroll(&app).size().width;
    assert_eq!(
        after, before,
        "the rule editor pane width changed after the external-change rebuild"
    );
    assert!(
        (after - expected_scroll).abs() <= 1.0,
        "rebuilt rule editor pane width {after} != {expected_scroll} at 920x600"
    );
    assert_eq!(
        content_page_shell(&app).size().width,
        920.0 - KEYBIND_SHELL_INSET,
        "the rules page should fill the main column after the rebuild"
    );
}

#[test]
fn keybind_composer_stays_inside_minimum_window() {
    let app = TestApp::new(
        "keybind-composer-min-width",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    // A three-argument action exercises the scrolling argument list.
    std::fs::write(
        app.config.parent().unwrap().join("actions.txt"),
        "Usage: umbriel msg <action> [arguments]\n\nComposer:\n  composer-multi <one> <two> <three>    Composer layout check\n",
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    app.click_action("composer-multi <one> <two> <three>");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    assert!(app.ui.get_action_composer_open());
    assert_eq!(app.ui.get_action_args().row_count(), 3);

    for (width, height) in [(920, 600), (1024, 600), (1180, 600)] {
        app.ui
            .window()
            .set_size(slint::PhysicalSize::new(width, height));
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(200));

        let viewport = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &app.ui,
            "AppWindow::args-viewport",
        )
        .next()
        .expect("composer argument viewport");
        let chord = app.find_text_input("Chord");
        let action = app.find_text_input("Action");
        let editor_width = keybind_viewport_width(width as f32);
        // The Action and Chord fields share the full-width editor row with a
        // stretch of 2:1, so the Action field takes about half the editor while
        // the Chord field takes about a quarter. Compare against the editor
        // width instead of a pixel floor: the fields' minimum widths and the
        // Record button's label follow the UI font, so absolute pixels differ
        // between fonts (font-dependent text used to make Action 298.33 px on a
        // 591 px editor).
        assert!(
            action.size().width >= editor_width * 0.45,
            "the New keybind Action field is cramped at {width}x{height}: {} of \
             the {editor_width} px editor",
            action.size().width
        );
        assert!(
            action.size().width >= chord.size().width * 1.5,
            "the New keybind Action field lost its two-thirds share at \
             {width}x{height}: {} vs Chord {}",
            action.size().width,
            chord.size().width
        );
        assert!(
            chord.size().width >= editor_width * 0.22,
            "the New keybind Chord field is cramped at {width}x{height}: {} of \
             the {editor_width} px editor",
            chord.size().width
        );
        let add = app.find_button("Add keybind");
        let cancel_new = app.find_button("Cancel new keybind");

        let mut editor_elements = vec![
            ("argument viewport", viewport),
            ("Add keybind", add),
            ("Cancel new keybind", cancel_new),
            ("Action field", action),
            ("Chord field", chord),
        ];
        editor_elements.extend(
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(
                &app.ui,
                "ActionArgRow",
            )
            .map(|row| ("argument row", row)),
        );

        for (label, element) in editor_elements {
            let right = element.absolute_position().x + element.size().width;
            let bottom = element.absolute_position().y + element.size().height;
            assert!(
                right <= width as f32 + 1.0,
                "{label} clipped horizontally at {width}x{height}: {right}"
            );
            assert!(
                bottom <= height as f32 + 1.0,
                "{label} clipped vertically at {width}x{height}: {bottom}"
            );
        }

        let apply = app.find_button("Use action");
        let cancel = app.find_button("Cancel action arguments");
        let mut composer_elements =
            vec![("Use action", apply), ("Cancel action arguments", cancel)];
        composer_elements.extend(
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(
                &app.ui,
                "ActionArgRow",
            )
            .map(|row| ("argument row", row)),
        );

        for (label, element) in composer_elements {
            let right = element.absolute_position().x + element.size().width;
            let bottom = element.absolute_position().y + element.size().height;
            assert!(
                right <= width as f32 + 1.0,
                "{label} clipped horizontally at {width}x{height}: {right}"
            );
            assert!(
                bottom <= height as f32 + 1.0,
                "{label} clipped vertically at {width}x{height}: {bottom}"
            );
        }
    }
}

#[test]
fn outputs_expand_per_live_output() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "output.<name>.scale", "type": "float", "min": 0.5, "max": 3.0, "default": 1.0},
            {"path": "output.<name>.mode", "type": "string", "format": "output_mode", "default": "1920x1080"},
            {"path": "output.<name>.workspaces", "type": "int_or_string_array", "values": ["dynamic"], "min": 1, "max": 64, "default": "dynamic"},
            {"path": "output.<name>.position", "type": "int_array", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new(
        "outputs",
        "[output.DP-1]\nhdr = \"on\"\nscale = 1.0\nmode = \"1920x1080\"\nworkspaces = [2, \"web\"]\nposition = [0, 0]\n",
        schema,
    );
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name": "DP-1"}, {"name": "HDMI-A-1"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();

    app.click_sidebar("Outputs");
    let groups = app.ui.get_groups();
    assert_eq!(groups.row_count(), 2);
    assert_eq!(groups.row_data(0).unwrap().title.as_str(), "DP-1");
    assert_eq!(groups.row_data(1).unwrap().title.as_str(), "HDMI-A-1");
    assert_eq!(groups.row_data(0).unwrap().rows.row_count(), 5);
    let rows = groups.row_data(0).unwrap().rows;
    for label in ["Workspaces", "Position"] {
        let row = rows
            .iter()
            .find(|row| row.label.as_str() == label)
            .unwrap_or_else(|| panic!("{label} row missing"));
        // Output workspaces use the named/dynamic model editor; position uses
        // its own two-field editor because Umbriel requires exactly [x, y].
        let expected = if label == "Workspaces" {
            "workspace-model"
        } else {
            "position"
        };
        assert_eq!(row.kind.as_str(), expected);
        assert!(row.editable);
    }
    let mode = rows
        .iter()
        .find(|row| row.label.as_str() == "Mode")
        .expect("mode row");
    assert_eq!(mode.kind.as_str(), "text");
    assert!(mode.editable);
}

/// A live output that advertises modes turns its `mode` row into a dropdown of
/// the advertised strings plus the two Umbriel keywords; an output without
/// modes keeps the plain text field.
#[test]
fn outputs_mode_row_becomes_a_dropdown_with_live_modes() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.mode", "type": "string", "format": "output_mode", "default": "1920x1080"}
        ]
    }"#;
    let app = TestApp::new(
        "outputs-mode-choices",
        "[output.DP-1]\nmode = \"1920x1080\"\n",
        schema,
    );
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[
            {"name":"DP-1","modes":[
                {"width":2560,"height":1440,"refresh_mhz":59978,
                 "preferred":true,"current":true},
                {"width":1920,"height":1080,"refresh_mhz":60000}
            ]},
            {"name":"HDMI-A-1"}
        ]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    open_outputs_page(&app);

    let mode = output_row(&app, "output.DP-1.mode");
    assert_eq!(mode.kind.as_str(), "enum");
    let advertised: Vec<String> = mode
        .enum_values
        .iter()
        .map(|value| value.to_string())
        .collect();
    assert_eq!(
        advertised,
        [
            "2560x1440@59.978",
            "1920x1080@60",
            "highest_refresh",
            "highest_resolution"
        ]
    );
    let _ = app.find_combobox("Mode");

    let plain = output_row(&app, "output.HDMI-A-1.mode");
    assert_eq!(plain.kind.as_str(), "text");
    assert_eq!(plain.enum_values.row_count(), 0);
    // Only the active output group is expanded, and a collapsed group's rows are
    // never materialized, so open HDMI-A-1 before looking for its text field.
    // Selecting DP-1 again would remove it.
    app.find_group_tab("HDMI-A-1")
        .invoke_accessible_default_action();
    settle(250);
    let _ = app.find_text_input("Mode");
}

const OUTPUT_POSITION_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "output.<name>.position", "type": "int_array", "min": -100000, "max": 100000}
    ]
}"#;

/// One live output with an unset `position`, on a window tall enough to
/// materialize the row.
fn output_position_app(name: &str, config: &str) -> TestApp {
    let app = TestApp::new(name, config, OUTPUT_POSITION_SCHEMA);
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name": "DP-1"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    set_window_size(&app, 1180, 1400);
    open_outputs_page(&app);
    settle(250);
    app
}

/// The Position row's numeric fields, in left-to-right order. The row exposes
/// no accessible label per field, so the title row locates them.
fn output_position_fields(app: &TestApp) -> Vec<ElementHandle> {
    let mut fields: Vec<ElementHandle> = setting_entry_labelled(app, "Position")
        .query_descendants()
        .match_accessible_role(AccessibleRole::TextInput)
        .find_all();
    fields.sort_by(|left, right| {
        left.absolute_position()
            .x
            .total_cmp(&right.absolute_position().x)
    });
    fields
}

/// Commits one Position field through the accessibility tree, like other text
/// rows: click, set the value, then Enter.
fn commit_position_field(app: &TestApp, index: usize, value: &str) {
    let fields = output_position_fields(app);
    assert_eq!(
        fields.len(),
        2,
        "the Position row must render two numeric fields, got {}",
        fields.len()
    );
    let field = &fields[index];
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value(value);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    settle(250);
}

/// The Position row edits an `[x, y]` pair through two fields and saves it as
/// exactly that array. Umbriel requires two integers and treats a missing key
/// as automatic placement.
#[test]
fn output_position_row_accepts_two_fields_and_writes_an_xy_pair() {
    let app = output_position_app("output-position-pair", "[output.DP-1]\n");

    assert_eq!(
        output_row(&app, "output.DP-1.position").kind.as_str(),
        "position"
    );
    let entry = setting_entry_labelled(&app, "Position");
    assert!(
        entry
            .query_descendants()
            .match_type_name("ListControl")
            .find_first()
            .is_none(),
        "the Position row still renders the generic list editor"
    );
    assert_eq!(output_position_fields(&app).len(), 2);

    commit_position_field(&app, 0, "10");
    commit_position_field(&app, 1, "-20");
    assert!(
        app.ui.get_dirty(),
        "the two fields must stage a pending edit"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    let error = app.ui.get_error_message();
    assert!(error.is_empty(), "{error}");

    let saved = std::fs::read_to_string(&app.config).unwrap();
    assert!(saved.contains("position = [10, -20]"), "{saved}");
    assert!(!saved.contains("position = []"), "{saved}");
    let parsed: toml::Value = toml::from_str(&saved).unwrap();
    assert_eq!(
        parsed
            .get("output")
            .and_then(|outputs| outputs.get("DP-1"))
            .and_then(|output| output.get("position")),
        Some(&toml::Value::Array(vec![
            toml::Value::Integer(10),
            toml::Value::Integer(-20)
        ]))
    );
}

/// One filled field is not a position: the commit is rejected immediately and
/// stages nothing, so there is no pending edit, no preview, and no Save.
#[test]
fn output_position_row_refuses_partial_input() {
    let app = output_position_app("output-position-partial", "[output.DP-1]\n");
    let before = std::fs::read_to_string(&app.config).unwrap();

    commit_position_field(&app, 0, "10");

    let error = app.ui.get_error_message();
    assert!(
        error.contains("both X and Y"),
        "committing one field must name both fields: {error:?}"
    );
    assert!(
        !app.ui.get_dirty(),
        "partial input must stage nothing, but the app is dirty"
    );
    assert_eq!(
        app.ui.get_pending_line(),
        "No pending changes",
        "partial input staged a pending edit"
    );
    assert!(
        !output_row(&app, "output.DP-1.position").dirty,
        "the position row kept a pending edit"
    );
    assert!(
        app.find_button_opt("Save config").is_none(),
        "the header still offers Save with no pending edit"
    );

    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), before);
    let parsed: toml::Value = toml::from_str(&before).unwrap();
    assert_eq!(
        parsed
            .get("output")
            .and_then(|outputs| outputs.get("DP-1"))
            .and_then(|output| output.get("position")),
        None,
        "a position array was written for partial input"
    );
}

const OUTPUT_WORKSPACES_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
        {"path": "output.<name>.workspaces", "type": "int_or_string_array", "values": ["dynamic"], "min": 1, "max": 64, "default": "dynamic"},
        {"path": "output.<name>.min_workspaces", "type": "int", "min": 1, "max": 64}
    ]
}"#;

fn open_outputs_page(app: &TestApp) {
    app.click_sidebar("Outputs");
    settle(250);
}

/// A concrete Outputs row, in whichever configured group holds it.
fn output_row(app: &TestApp, key: &str) -> vespera::RowItem {
    for group in app.ui.get_groups().iter() {
        for row in group.rows.iter() {
            if row.key.as_str() == key {
                return row;
            }
        }
    }
    panic!("{key} row not found on the Outputs page");
}

/// The concrete `output.DP-1.workspaces` row.
fn output_workspaces_row(app: &TestApp) -> vespera::RowItem {
    output_row(app, "output.DP-1.workspaces")
}

/// The `SettingEntry` row that contains `element`, matched by geometry.
fn setting_row_containing(app: &TestApp, element: &ElementHandle) -> ElementHandle {
    let target = element.absolute_position();
    let target_size = element.size();
    ElementHandle::find_by_element_type_name(&app.ui, "SettingEntry")
        .find(|row| {
            let position = row.absolute_position();
            let size = row.size();
            target.x >= position.x - 0.5
                && target.x + target_size.width <= position.x + size.width + 0.5
                && target.y >= position.y - 0.5
                && target.y + target_size.height <= position.y + size.height + 0.5
        })
        .expect("element should be inside a SettingEntry row")
}

fn output_workspaces_items(app: &TestApp) -> Vec<String> {
    output_workspaces_row(app)
        .items
        .iter()
        .map(|item| item.to_string())
        .collect()
}

fn workspace_model_label(app: &TestApp) -> String {
    app.find_combobox("Workspace model")
        .accessible_value()
        .expect("workspace model combobox value")
        .to_string()
}

/// Steps the model combobox through its three labels.
fn step_workspace_model(app: &TestApp, steps: i32) {
    for _ in 0..steps.abs() {
        let model = app.find_combobox("Workspace model");
        if steps > 0 {
            model.invoke_accessible_increment_action();
        } else {
            model.invoke_accessible_decrement_action();
        }
    }
}

fn find_slider_opt(app: &TestApp, label: &str) -> Option<ElementHandle> {
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Slider)
        .match_accessible_label(label)
        .find_first()
}

/// Opens the model menu and selects `label`.
fn select_workspace_model(app: &TestApp, label: &str) {
    app.find_combobox("Workspace model")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    settle(300);
    app.find_button(label).invoke_accessible_default_action();
    settle(300);
}

/// Renames one inline list row through its accessible text field.
fn rename_list_item(app: &TestApp, index: usize, name: &str) {
    let item = app.find_text_input(&format!("List item {index}"));
    item.mock_single_click(slint::platform::PointerEventButton::Left);
    item.set_accessible_value(name);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
}

/// Every file kept under the app's backup root.
fn backup_texts(app: &TestApp) -> Vec<String> {
    let root = app.state_root().join("vespera").join("backups");
    let mut texts = Vec::new();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return texts;
    };
    for entry in entries.flatten() {
        let Ok(files) = std::fs::read_dir(entry.path()) else {
            continue;
        };
        for file in files.flatten() {
            if let Ok(text) = std::fs::read_to_string(file.path()) {
                texts.push(text);
            }
        }
    }
    texts
}

/// The fake `umbriel` lines recorded for one `config set`/`unset` key.
fn preview_calls_for(app: &TestApp, key: &str) -> Vec<String> {
    app.preview_calls()
        .lines()
        .filter(|line| {
            let mut parts = line.split_whitespace();
            matches!(parts.next(), Some("set") | Some("unset")) && parts.next() == Some(key)
        })
        .map(str::to_string)
        .collect()
}

/// No live override may be created or restored for the inventory keys.
fn assert_no_inventory_preview_calls(app: &TestApp, context: &str) {
    for key in ["output.DP-1.workspaces", "output.DP-1.min_workspaces"] {
        let calls = preview_calls_for(app, key);
        assert!(
            calls.is_empty(),
            "{context}: inventory key {key} was previewed: {calls:?}"
        );
    }
}

#[test]
fn output_workspaces_defaults_to_dynamic_and_explains_the_sentinel() {
    let app = TestApp::new(
        "output-workspaces-dynamic",
        "[output.DP-1]\nhdr = \"on\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);

    let row = output_workspaces_row(&app);
    assert_eq!(row.kind.as_str(), "workspace-model");
    assert_eq!(row.text_value.as_str(), "Dynamic");
    assert!(row.editable);
    assert_eq!(output_workspaces_items(&app), Vec::<String>::new());

    assert_eq!(workspace_model_label(&app), "Dynamic");
    assert!(
        find_slider_opt(&app, "Workspace count").is_none(),
        "a dynamic inventory must not show the count slider"
    );
    assert!(
        app.find_text_input_opt("New list item").is_none(),
        "a dynamic inventory must not show the named-list editor"
    );

    let hint = find_accessible_text_containing(&app, "empty workspace at the end")
        .expect("the dynamic hint should explain the trailing empty workspace");
    assert!(
        hint.accessible_label()
            .as_deref()
            .is_some_and(|label| label.starts_with("Workspaces: ")),
        "the hint should be labelled by its row: {:?}",
        hint.accessible_label()
    );

    let description = row.description.to_string();
    assert!(
        description.contains("Workspace inventory: dynamic, a fixed count, or a named list."),
        "the curated inventory description is missing: {description}"
    );
    assert!(
        !description.contains("occupancy") && !description.contains("Inventory, layout"),
        "the old selector list leaked into the description: {description}"
    );
    assert!(
        description.len() <= 180,
        "the description should stay a single curated sentence: {description}"
    );
}

#[test]
fn output_workspaces_renders_true_as_fixed_and_empty_array_as_invalid() {
    let fixed = TestApp::new(
        "output-workspaces-true",
        "[output.DP-1]\nworkspaces = true\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&fixed);
    assert_eq!(workspace_model_label(&fixed), "Fixed count");
    assert_eq!(
        fixed
            .find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("1"),
        "Umbriel coerces true to one anonymous position"
    );
    drop(fixed);

    let invalid = TestApp::new(
        "output-workspaces-empty-array",
        "[output.DP-1]\nworkspaces = []\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&invalid);
    assert_eq!(workspace_model_label(&invalid), "Invalid value");
    assert!(
        find_accessible_text_containing(&invalid, "not a workspace inventory").is_some(),
        "an empty array is not a workspace inventory"
    );
    assert!(find_slider_opt(&invalid, "Workspace count").is_none());
    assert!(invalid.find_text_input_opt("New list item").is_none());
}

#[test]
fn output_workspaces_named_list_edits_and_saves_preserving_comments() {
    let original = "# output settings\n[output.DP-1]\n# workspace inventory\nworkspaces = [\"main\", \"social\", \"game\"]\nhdr = \"on\"\n";
    let app = TestApp::new(
        "output-workspaces-named",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);

    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app), ["main", "social", "game"]);

    app.type_into("New list item", "web");
    app.find_button("Add").invoke_accessible_default_action();
    rename_list_item(&app, 2, "work");
    app.find_button("Remove item 4")
        .invoke_accessible_default_action();
    assert_eq!(output_workspaces_items(&app), ["main", "work", "game"]);
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("# output settings\n[output.DP-1]\n# workspace inventory\n"),
        "the comments and table header must survive: {text}"
    );
    assert!(
        text.contains("\nworkspaces = [\"main\", \"work\", \"game\"]\n"),
        "unexpected saved array: {text}"
    );
    assert!(
        text.contains("\nhdr = \"on\"\n"),
        "the unrelated setting must survive byte-for-byte: {text}"
    );
    let saved: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        saved["output"]["DP-1"]["workspaces"],
        toml::Value::Array(vec![
            toml::Value::String("main".into()),
            toml::Value::String("work".into()),
            toml::Value::String("game".into()),
        ])
    );

    let backups = backup_texts(&app);
    assert!(
        backups
            .iter()
            .any(|backup| backup.contains("workspaces = [\"main\", \"social\", \"game\"]")),
        "the pre-save inventory should be backed up: {backups:?}"
    );

    assert_eq!(output_workspaces_items(&app), ["main", "work", "game"]);
    assert!(
        app.find_button_opt("Reset Workspaces").is_none(),
        "the saved row must be clean"
    );
}

#[test]
fn output_workspaces_switches_between_dynamic_count_and_names() {
    let app = TestApp::new(
        "output-workspaces-switch",
        "[output.DP-1]\nhdr = \"on\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    assert_eq!(workspace_model_label(&app), "Dynamic");

    // Dynamic -> Fixed count.
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("1")
    );
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("3")
    );
    assert_eq!(output_workspaces_row(&app).number_value, 3.0);

    // Reset restores the previous value and the model label.
    app.find_button("Reset Workspaces")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    assert_eq!(workspace_model_label(&app), "Dynamic");
    assert!(find_slider_opt(&app, "Workspace count").is_none());

    // Re-apply Fixed count = 3 and save the integer form.
    step_workspace_model(&app, 1);
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("\nworkspaces = 3\n"),
        "the fixed count must be an integer, not a string or array: {text}"
    );
    let saved: toml::Value = toml::from_str(&text).unwrap();
    assert_eq!(
        saved["output"]["DP-1"]["workspaces"],
        toml::Value::Integer(3)
    );

    // Fixed count -> Named list seeds a name per position.
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app), ["1", "2", "3"]);
    rename_list_item(&app, 1, "main");
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("\nworkspaces = [\"main\", \"2\", \"3\"]\n"),
        "unexpected seeded-and-renamed array: {text}"
    );

    // Named list -> Dynamic saves the sentinel.
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Dynamic");
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("\nworkspaces = \"dynamic\"\n"),
        "the dynamic sentinel must be a string: {text}"
    );
    assert!(
        app.find_button_opt("Reset Workspaces").is_none(),
        "the saved row must be clean"
    );
}

#[test]
fn output_workspaces_refuses_empty_duplicate_and_last_names() {
    let original = "[output.DP-1]\nworkspaces = [\"main\"]\n";
    let app = TestApp::new(
        "output-workspaces-refusals",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    assert_eq!(output_workspaces_items(&app), ["main"]);

    app.find_button("Remove item 1")
        .invoke_accessible_default_action();
    assert!(
        app.ui
            .get_error_message()
            .contains("needs at least one name"),
        "removing the last name: {:?}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty());
    assert_eq!(output_workspaces_items(&app), ["main"]);
    assert!(app.find_button_opt("Reset Workspaces").is_none());

    app.type_into("New list item", "main");
    app.find_button("Add").invoke_accessible_default_action();
    assert!(
        app.ui.get_error_message().contains("already used"),
        "adding a duplicate: {:?}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty());
    assert_eq!(output_workspaces_items(&app), ["main"]);

    rename_list_item(&app, 1, "");
    assert!(
        app.ui.get_error_message().contains("cannot be empty"),
        "emptying a name: {:?}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty());
    assert_eq!(output_workspaces_items(&app), ["main"]);
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

#[test]
fn output_workspaces_warns_when_min_workspaces_conflicts() {
    let original = "[output.DP-1]\nhdr = \"on\"\nworkspaces = \"dynamic\"\nmin_workspaces = 2\n";
    let app = TestApp::new(
        "output-workspaces-min-workspaces",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    assert_eq!(workspace_model_label(&app), "Dynamic");
    assert!(
        !output_workspaces_row(&app)
            .description
            .contains("min_workspaces requires dynamic"),
        "the dynamic row should not warn"
    );

    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    let description = output_workspaces_row(&app).description.to_string();
    assert!(
        description.contains("min_workspaces requires dynamic workspaces."),
        "the row should warn about the conflict: {description}"
    );

    std::fs::write(
        app.config.parent().unwrap().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"min_workspaces requires dynamic workspaces","file":"config.toml","line":4,"column":1}]}"#,
    )
    .unwrap();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(
        app.ui
            .get_error_message()
            .contains("min_workspaces requires dynamic workspaces"),
        "the failed save should report the diagnostic: {:?}",
        app.ui.get_error_message()
    );
    assert!(app.ui.get_dirty(), "a failed save keeps the pending edit");
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    assert_eq!(workspace_model_label(&app), "Fixed count");
}

#[test]
fn output_workspaces_keyboard_stepping_cycles_models_and_counts() {
    let app = TestApp::new(
        "output-workspaces-steps",
        "[output.DP-1]\nhdr = \"on\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);

    for expected in ["Fixed count", "Named list", "Dynamic"] {
        step_workspace_model(&app, 1);
        assert_eq!(workspace_model_label(&app), expected);
    }

    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    let slider = app.find_slider("Workspace count");
    assert_eq!(slider.accessible_value_minimum(), Some(1.0));
    assert_eq!(slider.accessible_value_maximum(), Some(64.0));
    assert_eq!(slider.accessible_value_step(), Some(1.0));
    assert_eq!(slider.accessible_value().as_deref(), Some("1"));

    slider.invoke_accessible_decrement_action();
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("1"),
        "the count must not go below 1"
    );
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    app.find_slider("Workspace count")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("3")
    );
    assert_eq!(output_workspaces_row(&app).number_value, 3.0);
    app.find_slider("Workspace count")
        .invoke_accessible_decrement_action();
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("2")
    );
    assert_eq!(output_workspaces_row(&app).number_value, 2.0);
    assert!(app.ui.get_dirty());
}

#[test]
fn output_workspaces_invalid_value_is_visible_and_fixable() {
    let app = TestApp::new(
        "output-workspaces-invalid",
        "[output.DP-1]\nhdr = \"on\"\nworkspaces = \"fixed\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);

    let row = output_workspaces_row(&app);
    assert_eq!(row.kind.as_str(), "workspace-model");
    assert_eq!(row.text_value.as_str(), "Invalid value");
    assert_eq!(workspace_model_label(&app), "Invalid value");
    assert!(
        find_slider_opt(&app, "Workspace count").is_none(),
        "an invalid inventory must not show the count slider"
    );
    assert!(
        app.find_text_input_opt("New list item").is_none(),
        "an invalid inventory must not show the named-list editor"
    );
    let hint = find_accessible_text_containing(&app, "not a workspace inventory")
        .expect("the invalid hint should explain the value");
    assert!(
        hint.accessible_label()
            .as_deref()
            .is_some_and(|label| label.starts_with("Workspaces: ")),
        "the hint should be labelled by its row: {:?}",
        hint.accessible_label()
    );

    // The menu still offers the three real models, and picking one fixes it.
    app.find_combobox("Workspace model")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    settle(300);
    for model in ["Dynamic", "Fixed count", "Named list"] {
        app.find_button(model);
    }
    app.find_button("Dynamic")
        .invoke_accessible_default_action();
    settle(300);
    assert_eq!(workspace_model_label(&app), "Dynamic");
    assert!(app.ui.get_dirty());
    assert!(
        find_accessible_text_containing(&app, "not a workspace inventory").is_none(),
        "fixing the model should replace the invalid hint"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("\nworkspaces = \"dynamic\"\n"),
        "the fixed value should be the dynamic sentinel: {text}"
    );
    assert!(
        app.find_button_opt("Reset Workspaces").is_none(),
        "the saved row must be clean"
    );
}

#[test]
fn output_workspaces_refuses_more_than_64_names() {
    let names: Vec<String> = (1..=64).map(|index| format!("ws{index}")).collect();
    let array = names
        .iter()
        .map(|name| format!("{name:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let original = format!("[output.DP-1]\nworkspaces = [{array}]\n");
    let app = TestApp::new("output-workspaces-64", &original, OUTPUT_WORKSPACES_SCHEMA);
    open_outputs_page(&app);

    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app).len(), 64);
    assert!(
        app.ui.get_error_message().is_empty(),
        "a 64-name inventory is valid: {:?}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty());

    // The editor is taller than the viewport; the add field lives at its end.
    settings_page_shell(&app).scroll(0.0, -100_000.0);
    settle(300);
    app.type_into("New list item", "ws65");
    app.find_button("Add").invoke_accessible_default_action();
    assert!(
        app.ui.get_error_message().contains("at most 64"),
        "adding a 65th name: {:?}",
        app.ui.get_error_message()
    );
    assert!(!app.ui.get_dirty());
    assert_eq!(output_workspaces_items(&app).len(), 64);
    assert!(app.find_button_opt("Reset Workspaces").is_none());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);

    // A 64-name list remains saveable.
    settings_page_shell(&app).scroll(0.0, 100_000.0);
    settle(300);
    rename_list_item(&app, 1, "main");
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let saved_names = saved["output"]["DP-1"]["workspaces"]
        .as_array()
        .expect("saved workspaces array");
    assert_eq!(saved_names.len(), 64);
    assert_eq!(
        saved_names.first(),
        Some(&toml::Value::String("main".into()))
    );
    assert_eq!(
        saved_names.last(),
        Some(&toml::Value::String("ws64".into()))
    );
}

#[test]
fn output_workspaces_min_workspaces_warning_is_visible() {
    let app = TestApp::new(
        "output-workspaces-warning-visible",
        "[output.DP-1]\nhdr = \"on\"\nworkspaces = \"dynamic\"\nmin_workspaces = 2\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    set_window_size(&app, 1180, 780);
    open_outputs_page(&app);
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    settle(200);

    let description = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_predicate(|element| {
            element.accessible_label().is_some_and(|label| {
                label.starts_with("min_workspaces requires dynamic workspaces.")
            })
        })
        .find_first()
        .expect("the rendered description should expose the warning");
    let label = description
        .accessible_label()
        .expect("rendered description label");
    assert!(
        label.starts_with("min_workspaces requires dynamic workspaces."),
        "the warning must be prepended: {label}"
    );
    assert!(
        label.contains("Workspace inventory: dynamic, a fixed count, or a named list."),
        "the curated description should follow the warning: {label}"
    );
    let description_size = description.size();
    assert!(
        description_size.width > 0.0 && description_size.height > 0.0,
        "the description must be laid out: {description_size:?}"
    );

    let row = setting_row_containing(&app, &description);
    let row_position = row.absolute_position();
    let row_size = row.size();
    let description_position = description.absolute_position();
    assert!(row_size.width > 0.0);
    assert!(
        description_position.x >= row_position.x - 0.5
            && description_position.x + description_size.width
                <= row_position.x + row_size.width + 0.5
            && description_position.y >= row_position.y - 0.5
            && description_position.y + description_size.height
                <= row_position.y + row_size.height + 0.5,
        "the description must stay inside its row: {description_position:?} {description_size:?} in {row_position:?} {row_size:?}"
    );
}

#[test]
fn output_workspaces_hint_and_row_height_fit_at_the_minimum_window() {
    for (name, array) in [
        (
            "output-workspaces-fit-short",
            r#"["main", "social", "game"]"#,
        ),
        (
            "output-workspaces-fit-long",
            r#"["a-very-long-workspace-name-that-would-widen-the-row", "another-very-long-workspace-name", "thirdverylongworkspacename"]"#,
        ),
    ] {
        let config = format!("[output.DP-1]\nworkspaces = {array}\n");
        let app = TestApp::new(name, &config, OUTPUT_WORKSPACES_SCHEMA);
        set_window_size(&app, 920, 600);
        open_outputs_page(&app);

        let hint = find_accessible_text_containing(&app, "A fixed named inventory")
            .expect("the named-list hint should be rendered");
        let hint_position = hint.absolute_position();
        let hint_size = hint.size();
        assert!(
            hint_size.width > 0.0 && hint_size.height > 0.0,
            "{name}: the hint must be laid out: {hint_size:?}"
        );

        let row = setting_row_containing(&app, &hint);
        let row_position = row.absolute_position();
        let row_size = row.size();
        assert!(
            (row_size.width - content_column(920.0).1).abs() <= 1.0,
            "{name}: row width {} != content column {}",
            row_size.width,
            content_column(920.0).1
        );
        assert!(
            hint_position.y + hint_size.height <= row_position.y + row_size.height + 0.5,
            "{name}: hint bottom {} exceeds row bottom {}",
            hint_position.y + hint_size.height,
            row_position.y + row_size.height
        );
        assert!(
            hint_position.x >= row_position.x - 0.5
                && hint_position.x + hint_size.width <= row_position.x + row_size.width + 0.5,
            "{name}: hint spans outside the row"
        );

        drop(app);
    }
}

/// A string-array row first: it keeps the generic `ListControl` with its
/// "No items" line and inline add row, so its containment still proves the
/// list-row height formula covers the editor. `scale` is the next row, matching
/// the shipped overlap.
const OUTPUT_STRING_LIST_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "output.<name>.tags", "type": "string_array", "default": []},
        {"path": "output.<name>.scale", "type": "float", "min": 0.5, "max": 3.0, "default": 1.0},
        {"path": "output.<name>.mode", "type": "string", "format": "output_mode", "default": "1920x1080"}
    ]
}"#;

/// The `SettingEntry` whose title text is exactly `label`. The row root exposes
/// no accessible label of its own, so the title `Text` (whose default
/// accessible label is its text) identifies the row.
fn setting_entry_labelled(app: &TestApp, label: &str) -> ElementHandle {
    ElementHandle::find_by_element_type_name(&app.ui, "SettingEntry")
        .find(|row| {
            row.query_descendants()
                .match_accessible_role(AccessibleRole::Text)
                .match_accessible_label(label)
                .find_first()
                .is_some()
        })
        .unwrap_or_else(|| panic!("no SettingEntry row titled {label:?} is materialized"))
}

/// A one-line description of an element's vertical placement, for failure
/// messages.
fn vertical_geometry(name: &str, element: &ElementHandle) -> String {
    let position = element.absolute_position();
    let size = element.size();
    format!(
        "{name} top={} bottom={} height={}",
        position.y,
        position.y + size.height,
        size.height
    )
}

/// A row's own height must contain every child it lays out, and the next row
/// must start below the row above. `SettingEntry`'s list-row `default-height`
/// formula leaves no room for a notice line, so an invisible-but-laid-out
/// notice pushes `ListControl` past the row bottom and into the next row.
#[test]
fn output_list_rows_contain_their_children_and_do_not_overlap() {
    let app = TestApp::new(
        "output-list-containment",
        "[output.DP-1]\nscale = 1.0\nmode = \"1920x1080\"\n",
        OUTPUT_STRING_LIST_SCHEMA,
    );
    // A tall window so the Outputs rows materialize above the fold.
    set_window_size(&app, 1180, 1400);
    open_outputs_page(&app);
    settle(300);

    assert_eq!(
        output_row(&app, "output.DP-1.tags").kind.as_str(),
        "list",
        "the Tags row must use the generic list editor"
    );
    let tags_row = setting_entry_labelled(&app, "Tags");
    let scale_row = setting_entry_labelled(&app, "Scale");
    let list = tags_row
        .query_descendants()
        .match_type_name("ListControl")
        .find_first()
        .unwrap_or_else(|| {
            panic!(
                "the Tags row rendered no ListControl; its row kind is {:?}",
                output_row(&app, "output.DP-1.tags").kind
            )
        });

    let tags_top = tags_row.absolute_position().y;
    let tags_height = tags_row.size().height;
    let list_position = list.absolute_position();
    let list_height = list.size().height;
    let scale_top = scale_row.absolute_position().y;
    let scale_height = scale_row.size().height;

    let measured = format!(
        "{}; {}; {}",
        vertical_geometry("Tags row", &tags_row),
        vertical_geometry("ListControl", &list),
        vertical_geometry("Scale row", &scale_row),
    );

    // (a) The row contains its editor.
    assert!(
        list_position.y + list_height <= tags_top + tags_height + 0.5,
        "the Tags row does not contain its ListControl: ListControl bottom {} \
         exceeds Tags row bottom {} by {} px. {measured}",
        list_position.y + list_height,
        tags_top + tags_height,
        list_position.y + list_height - (tags_top + tags_height),
    );

    // (b) The next row starts below the editor, not on top of it.
    assert!(
        scale_top >= list_position.y + list_height - 0.5,
        "the Scale row overlaps the Tags row's ListControl by {} px: \
         Scale top {scale_top} is above ListControl bottom {}. {measured}",
        list_position.y + list_height - scale_top,
        list_position.y + list_height,
    );

    // (c) The overlap added the hidden notice line plus `Theme.gap-controls` to
    // the Scale row's inner layout: measured 89 px before the fix at this
    // window. The token floor is `Theme.card-padding` * 2 (24 px) plus
    // `Theme.control-height` (32 px) plus `Theme.space-xs` (4 px) = 60 px; the
    // measured post-fix height is 63 px, and 64 px is the ceiling with one font
    // line of slack. Anything above 64 px means the row reserved the hidden
    // notice line and `Theme.gap-controls` again.
    assert!(
        (60.0..=64.0).contains(&scale_height),
        "the Scale row is {scale_height} px tall; its token floor is 60 px \
         (`Theme.card-padding` * 2 + `Theme.control-height` + `Theme.space-xs`) \
         and its measured post-fix height is 63 px, so 64 px is the ceiling. \
         The overlapped measurement was 89 px at this window; a row with no \
         notice line must not reserve the hidden notice line and gap-controls. \
         {measured}",
    );
}

/// The prerequisite notice must stay in the layout: hiding the notice `Text`
/// is not a fix, so its sentence stays exposed and the row keeps a line for it.
#[test]
fn a_row_with_a_notice_still_reserves_its_notice_line() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.enabled", "type": "bool", "default": true},
            {"path": "animation.duration_ms", "type": "int", "min": 1, "max": 2000, "default": 200}
        ]
    }"#;
    let note = "Only used while animations are enabled.";
    let app = TestApp::new(
        "row-notice-reserves-line",
        "[animation]\nenabled = false\nduration_ms = 350\n",
        schema,
    );
    set_window_size(&app, 1180, 1400);
    app.click_sidebar("Animation");
    settle(300);

    // The configured row stays visible with the notice, plus its badge.
    assert_row_notice_parts(&app, "animation.duration_ms", "Needs animations", note);
    let row = setting_entry_labelled(&app, "Duration ms");
    let notice = row
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label(note)
        .find_first()
        .unwrap_or_else(|| panic!("the Duration row does not expose its notice {note:?} as text"));

    let row_position = row.absolute_position();
    let row_height = row.size().height;
    let notice_position = notice.absolute_position();
    let notice_height = notice.size().height;
    let measured = format!(
        "{}; {}",
        vertical_geometry("Duration row", &row),
        vertical_geometry("notice line", &notice),
    );

    assert!(
        notice_height > 0.0 && notice.size().width > 0.0,
        "the notice line has no size, so it is not laid out. {measured}"
    );
    assert!(
        notice_position.y >= row_position.y - 0.5
            && notice_position.y + notice_height <= row_position.y + row_height + 0.5,
        "the notice line leaves its row. {measured}"
    );
    // Card padding (12 * 2) + the title block (control-height 32 + space-xs 4)
    // + gap-controls 8 = 68 above the notice line.
    assert!(
        row_height >= notice_height + 68.0 - 0.5,
        "the Duration row is {row_height} px tall, shorter than its content \
         (68 px above the notice plus {notice_height} px of notice). {measured}",
    );
}

#[test]
fn output_workspaces_model_round_trip_seeds_and_keeps_undo() {
    let dynamic = TestApp::new(
        "output-workspaces-roundtrip-dynamic",
        "[output.DP-1]\nhdr = \"on\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&dynamic);
    assert_eq!(workspace_model_label(&dynamic), "Dynamic");
    select_workspace_model(&dynamic, "Named list");
    assert_eq!(workspace_model_label(&dynamic), "Named list");
    assert_eq!(output_workspaces_items(&dynamic), ["1"]);
    assert!(dynamic.ui.get_dirty());

    dynamic
        .find_button("Reset Workspaces")
        .invoke_accessible_default_action();
    assert!(!dynamic.ui.get_dirty());
    assert_eq!(workspace_model_label(&dynamic), "Dynamic");
    assert_eq!(output_workspaces_items(&dynamic), Vec::<String>::new());
    drop(dynamic);

    let original = "[output.DP-1]\nworkspaces = [\"main\", \"social\", \"game\"]\n";
    let app = TestApp::new(
        "output-workspaces-roundtrip-named",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app), ["main", "social", "game"]);

    step_workspace_model(&app, -1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("3")
    );
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app), ["1", "2", "3"]);
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);

    app.find_button("Undo").invoke_accessible_default_action();
    assert_eq!(workspace_model_label(&app), "Fixed count");
    app.find_button("Reset Workspaces")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    assert_eq!(workspace_model_label(&app), "Named list");
    assert_eq!(output_workspaces_items(&app), ["main", "social", "game"]);
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

#[test]
fn output_workspaces_inventory_edits_do_not_preview() {
    let app = TestApp::new(
        "output-workspaces-no-preview",
        "[output.DP-1]\nhdr = \"off\"\nworkspaces = \"dynamic\"\nmin_workspaces = 2\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    let calls = app.config.parent().unwrap().join("calls.log");
    let _ = std::fs::remove_file(&calls);

    step_workspace_model(&app, 1);
    let min_label = output_row(&app, "output.DP-1.min_workspaces")
        .label
        .to_string();
    app.find_slider(&min_label)
        .invoke_accessible_increment_action();
    assert!(app.ui.get_dirty());

    let journal_path = app
        .state_root()
        .join("vespera")
        .join("preview-journal.json");
    assert!(
        !journal_path.exists(),
        "inventory edits must not write a preview journal"
    );
    let inventory_calls = app.preview_calls();
    assert!(
        !inventory_calls.contains("workspaces"),
        "inventory edits must not call config set: {inventory_calls}"
    );

    // An ordinary setting in the same output still previews.
    app.find_combobox("HDR")
        .invoke_accessible_increment_action();
    assert!(app.preview_calls().contains("set output.DP-1.hdr"));
    let journal = std::fs::read_to_string(&journal_path).unwrap_or_default();
    assert!(
        journal.contains("output.DP-1.hdr"),
        "the ordinary setting should be journaled: {journal}"
    );
    assert!(
        !journal.contains("workspaces"),
        "inventory keys must stay out of the journal: {journal}"
    );
    assert!(
        !app.preview_calls().contains("output.DP-1.workspaces")
            && !app.preview_calls().contains("output.DP-1.min_workspaces"),
        "inventory keys must never be previewed: {}",
        app.preview_calls()
    );
}

/// A failed or successful save must never leave a live `config set` override for
/// the inventory keys: restoring it would not undo created or pruned workspaces.
#[test]
fn output_workspaces_save_failure_does_not_touch_live_inventory() {
    let original = "[output.DP-1]\nhdr = \"on\"\nworkspaces = \"dynamic\"\nmin_workspaces = 2\n";
    let app = TestApp::new(
        "output-workspaces-save-failure",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    let calls = app.config.parent().unwrap().join("calls.log");
    let _ = std::fs::remove_file(&calls);

    // A pending inventory change and one ordinary key so the pre-save loop runs
    // for a non-inventory path.
    step_workspace_model(&app, 1);
    assert_eq!(workspace_model_label(&app), "Fixed count");
    let min_label = output_row(&app, "output.DP-1.min_workspaces")
        .label
        .to_string();
    app.find_slider(&min_label)
        .invoke_accessible_increment_action();
    app.find_combobox("HDR")
        .invoke_accessible_increment_action();
    assert_no_inventory_preview_calls(&app, "after editing");
    assert!(
        !preview_calls_for(&app, "output.DP-1.hdr").is_empty(),
        "the ordinary key should still preview: {}",
        app.preview_calls()
    );

    std::fs::write(
        app.config.parent().unwrap().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"inventory is out of range","file":"config.toml","line":2,"column":1}]}"#,
    )
    .unwrap();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    // The failed save rebuilds the model and re-folds the group; the fold
    // animation clips the now-shorter body until it ends, hiding the slider.
    settle(300);

    assert!(
        app.ui
            .get_error_message()
            .contains("inventory is out of range"),
        "the failed save should report the diagnostic: {:?}",
        app.ui.get_error_message()
    );
    assert_no_inventory_preview_calls(&app, "after a failed save");
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    assert!(app.ui.get_dirty(), "the pending edits must survive");
    assert_eq!(workspace_model_label(&app), "Fixed count");
    assert_eq!(
        app.find_slider(&min_label).accessible_value().as_deref(),
        Some("3")
    );

    app.find_button("Discard")
        .invoke_accessible_default_action();
    assert_no_inventory_preview_calls(&app, "after Discard");
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
    assert_eq!(workspace_model_label(&app), "Dynamic");
    assert_eq!(
        app.find_slider(&min_label).accessible_value().as_deref(),
        Some("2")
    );
    assert!(!app.ui.get_dirty());
    assert!(
        !preview_calls_for(&app, "output.DP-1.hdr").is_empty(),
        "Discard should restore the ordinary preview"
    );
    drop(app);

    // The same exclusion holds on a successful save of an inventory change.
    let app = TestApp::new(
        "output-workspaces-save-success",
        original,
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    let _ = std::fs::remove_file(app.config.parent().unwrap().join("calls.log"));
    step_workspace_model(&app, 1);
    app.find_combobox("HDR")
        .invoke_accessible_increment_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());
    assert_no_inventory_preview_calls(&app, "after a successful save");
    let hdr_calls = preview_calls_for(&app, "output.DP-1.hdr");
    assert!(
        hdr_calls.iter().any(|line| line.starts_with("set ")),
        "the ordinary key should still preview: {hdr_calls:?}"
    );
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved["output"]["DP-1"]["workspaces"],
        toml::Value::Integer(1)
    );
    assert_eq!(
        saved["output"]["DP-1"]["hdr"],
        toml::Value::String("off".into())
    );
}

#[test]
fn numeric_list_edits_and_saves() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.extent_presets", "type": "float_array", "min": 0.1, "max": 4.0}
        ]
    }"#;
    let app = TestApp::new(
        "numeric-list",
        "[layout]\nextent_presets = [0.25, 0.5]\n",
        schema,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Layout");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let item = app.find_text_input("List item 1");
    item.mock_single_click(slint::platform::PointerEventButton::Left);
    item.set_accessible_value("0.75");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    assert!(app.ui.get_dirty());

    app.type_into("New list item", "1.25");
    app.find_button("Add").invoke_accessible_default_action();

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let items = saved
        .get("layout")
        .and_then(|table| table.get("extent_presets"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        items,
        &[
            toml::Value::Float(0.75),
            toml::Value::Float(0.5),
            toml::Value::Float(1.25)
        ]
    );
}

#[test]
fn close_is_refused_while_changes_are_pending() {
    let app = TestApp::new(
        "close-guard",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    assert!(app.ui.get_dirty());

    let result = app
        .ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert_eq!(result, slint::platform::WindowEventDispatchResult::Rejected);
    assert!(
        app.ui
            .get_error_message()
            .contains("Save config or discard your changes before closing.")
    );

    app.find_button("Discard")
        .invoke_accessible_default_action();
    let result = app
        .ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert_eq!(result, slint::platform::WindowEventDispatchResult::Accepted);
}

#[test]
fn close_is_refused_while_raw_toml_is_unsaved() {
    let app = TestApp::new("close-raw", "[appearance]\ncorner_radius = 8\n", SCHEMA);
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.show_section("raw");
    app.find_editor("Raw TOML")
        .set_accessible_value("[appearance]\ncorner_radius = 12\n");
    assert!(app.ui.get_raw_dirty());
    let result = app
        .ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert_eq!(result, slint::platform::WindowEventDispatchResult::Rejected);
    assert!(app.ui.get_raw_dirty());
    assert!(
        app.ui
            .get_error_message()
            .contains("Save or reload raw TOML before closing.")
    );
    app.find_button("Revert buffer to the file on disk")
        .invoke_accessible_default_action();
    let result = app
        .ui
        .window()
        .dispatch_event_with_result(slint::platform::WindowEvent::CloseRequested)
        .unwrap();
    assert_eq!(result, slint::platform::WindowEventDispatchResult::Accepted);
}

#[test]
fn string_list_adds_edits_removes_and_saves() {
    let app = TestApp::new("list", "[general]\nautostart = [\"kitty\"]\n", SCHEMA);
    app.click_sidebar("General");

    app.type_into("New list item", "steam");
    app.find_button("Add").invoke_accessible_default_action();
    assert!(app.ui.get_dirty());

    let item = app.find_text_input("List item 1");
    item.mock_single_click(slint::platform::PointerEventButton::Left);
    item.set_accessible_value("kitty --single");
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });

    app.find_button("Remove item 2")
        .invoke_accessible_default_action();
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_dirty());

    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let items = saved
        .get("general")
        .and_then(|table| table.get("autostart"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(items, &[toml::Value::String("kitty --single".into())]);
}

#[test]
fn long_text_values_do_not_widen_setting_rows() {
    let app = TestApp::new(
        "long-text-overflow",
        "[[window_rule]]\nmatch.app_id = \"^notalia-(bar-[^]]+|notification|dock|panel|attached-panel|launcher)$\"\nblur = false\n",
        RULE_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    assert_eq!(
        logical_window_size(&app),
        (920.0, 600.0),
        "the geometry journey needs the component laid out at 920x600"
    );
    app.click_sidebar("Window Rules");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));

    let input = app.find_text_input("Application ID");
    let position = input.absolute_position();
    let size = input.size();
    let (window_width, _) = logical_window_size(&app);
    assert!(
        position.x + size.width <= window_width + 0.5,
        "a long value widened the row: input right {} vs window {window_width}",
        position.x + size.width
    );
}

#[test]
fn rule_editor_keeps_its_right_padding() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]}
        ]
    }"#;
    let app = TestApp::new(
        "rules-right-padding",
        "[[workspace]]\nname = \"web\"\nlayout = { mode = \"dwindle\" }\n",
        schema,
    );

    for width in [920, 1024, 1262] {
        set_window_size(&app, width, 780);
        assert_eq!(
            logical_window_size(&app),
            (width as f32, 780.0),
            "the geometry journey needs the component laid out at {width}x780"
        );
        app.click_sidebar("Workspace Rules");
        app.find_group_header("Layout")
            .invoke_accessible_default_action();
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));

        let scroll = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &app.ui,
            "AppWindow::rule_scroll",
        )
        .next()
        .expect("rule editor scroll view");
        let scroll_right = scroll.absolute_position().x + scroll.size().width;
        let field = app.find_combobox("Mode");
        let field_right = field.absolute_position().x + field.size().width;
        assert!(
            field_right <= scroll_right - 11.0,
            "field padding clipped at width {width}: field ends at {field_right}, viewport at {scroll_right}"
        );
    }
}

#[test]
fn catalog_delta_and_fraction_presets_use_documented_ranges() {
    let app = TestApp::new(
        "catalog-delta-fraction",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("window-modify-primary-extent <delta>");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let delta = args.row_data(0).unwrap();
    assert_eq!(delta.label.as_str(), "Delta");
    assert_eq!(delta.placeholder.as_str(), "<delta>");
    assert!(delta.required);
    assert_eq!(delta.value.as_str(), "");
    let options: Vec<String> = (0..delta.options.row_count())
        .map(|index| delta.options.row_data(index).unwrap().to_string())
        .collect();
    assert!(options.iter().any(|option| option == "-0.5"));
    assert!(options.iter().any(|option| option == "0.5"));
    assert!(
        !options
            .iter()
            .any(|option| option == "10" || option == "-10"),
        "delta presets must be fractions, got {options:?}"
    );

    app.find_combobox("Delta (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "-0.5"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "window-modify-primary-extent -0.5"
    );
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("window-modify-primary-extent -0.5")
    );

    app.click_action("window-set-primary-extent <fraction>");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let fraction = args.row_data(0).unwrap();
    assert_eq!(fraction.label.as_str(), "Fraction");
    assert_eq!(fraction.placeholder.as_str(), "<fraction>");
    let options: Vec<String> = (0..fraction.options.row_count())
        .map(|index| fraction.options.row_data(index).unwrap().to_string())
        .collect();
    for expected in ["0.1", "1.0", "4.0"] {
        assert!(
            options.iter().any(|option| option == expected),
            "missing fraction preset {expected} in {options:?}"
        );
    }

    app.find_combobox("Fraction (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "window-set-primary-extent 0.1"
    );
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("window-set-primary-extent 0.1")
    );
}

#[test]
fn catalog_custom_preset_switches_to_text_entry() {
    let app = TestApp::new(
        "catalog-custom",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal"},{"id":"win-2","app_id":"foot","title":"Notes"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("window-focus <window-id>");
    assert!(app.ui.get_action_composer_open());
    for _ in 0..2 {
        app.find_combobox("Window id (required)")
            .invoke_accessible_increment_action();
    }
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "win-2"
    );

    app.find_combobox("Window id (required)")
        .invoke_accessible_increment_action();
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let window = args.row_data(0).unwrap();
    assert_eq!(window.options.row_count(), 0);
    assert_eq!(window.value.as_str(), "win-2");
    assert_eq!(window.placeholder.as_str(), "<window-id>");
    let line = app.ui.get_new_keybind_action();
    assert_eq!(line.as_str(), "window-focus win-2");
    assert!(!line.contains("Custom…"));

    for (typed, line) in [
        ("win-m", "window-focus win-m"),
        ("win-manual", "window-focus win-manual"),
    ] {
        app.type_into("Window id (required)", typed);
        let args = app.ui.get_action_args();
        let window = args.row_data(0).unwrap();
        assert_eq!(
            window.options.row_count(),
            0,
            "text edits must keep the argument a text entry"
        );
        assert_eq!(window.value.as_str(), typed);
        assert_eq!(app.ui.get_new_keybind_action().as_str(), line);
        assert!(app.ui.get_action_composer_ready());
    }
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("window-focus win-manual")
    );
}

#[test]
fn catalog_keyboard_stepping_keeps_choice_dropdown() {
    let app = TestApp::new(
        "catalog-step-choice",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>");
    assert!(app.ui.get_action_composer_open());
    let value = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(value.value.as_str(), "scrolling");
    assert_eq!(value.options.row_count(), 5);
    assert!(app.ui.get_action_composer_ready());

    app.find_combobox("Value (required)")
        .invoke_accessible_increment_action();
    let value = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(value.value.as_str(), "dwindle");
    assert_eq!(
        value.options.row_count(),
        5,
        "keyboard stepping must keep the choice dropdown"
    );
    let options: Vec<String> = (0..value.options.row_count())
        .map(|index| value.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        options,
        ["scrolling", "dwindle", "master", "stacking", "toggle"].map(str::to_string)
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "layout-set dwindle"
    );
}

#[test]
fn catalog_clear_keeps_the_optional_argument_a_dropdown() {
    let app = TestApp::new(
        "catalog-clear-dropdown",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name":"DP-1"},{"name":"DP-2"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("screencast-set-output [<output>]");
    assert!(app.ui.get_action_composer_open());
    app.find_combobox("Output")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "DP-1"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "screencast-set-output DP-1"
    );

    app.find_button("Clear Output")
        .invoke_accessible_default_action();
    let output = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(output.value.as_str(), "");
    let options: Vec<String> = (0..output.options.row_count())
        .map(|index| output.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(options, ["DP-1", "DP-2", "Custom…"].map(str::to_string));
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "screencast-set-output"
    );
    assert!(app.ui.get_action_composer_open());
}

#[test]
fn catalog_prefills_a_layout_set_toggle_tail_verbatim() {
    let action = "layout-set toggle scrolling master";
    let app = TestApp::new(
        "catalog-toggle-tail",
        &format!("[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+T\" = \"{action}\"\n"),
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+T");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    app.click_action("layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>");
    assert!(app.ui.get_action_composer_open());
    let value = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(value.value.as_str(), "toggle scrolling master");
    assert_eq!(
        value.options.row_count(),
        0,
        "an unlisted toggle tail must edit as custom text"
    );
    assert_eq!(app.ui.get_new_keybind_action().as_str(), action);

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+T"))
            .and_then(toml::Value::as_str),
        Some(action)
    );
}

#[test]
fn catalog_refuses_to_prefill_an_unsupported_argument_form() {
    let app = TestApp::new(
        "catalog-unsupported-form",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+N\" = \"workspace-switch --bogus 2\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+N");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    app.click_action("workspace-switch <workspace> [--output <output>]");
    assert!(!app.ui.get_action_composer_open());
    let error = app.ui.get_error_message();
    assert!(
        error.contains("Open Raw TOML and change the binding's action there"),
        "the error must point at the raw-editor recovery path: {error}"
    );
    assert!(
        error.contains("pick a different action"),
        "the error must offer picking another action: {error}"
    );
    assert!(!app.ui.get_dirty());
    assert!(app.ui.get_pending_label().is_empty());
    let keybinds = app.ui.get_keybinds();
    let binding = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+N")
        .expect("selected binding");
    assert_eq!(binding.action.as_str(), "workspace-switch --bogus 2");
}

#[test]
fn catalog_prefills_workspace_name_flag() {
    let action = "workspace-switch --name 2 --output DP-1";
    let app = TestApp::new(
        "catalog-workspace-name-prefill",
        &format!("[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+N\" = \"{action}\"\n"),
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("workspaces.json"),
        r#"[{"id":"DP-2:2","name":"2","index":2,"named":true},{"id":"DP-2:1","name":"main","index":1,"named":true}]"#,
    )
    .unwrap();
    std::fs::write(
        app.config.parent().unwrap().join("outputs.json"),
        r#"[{"name":"DP-1"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+N");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    app.click_action("workspace-switch <workspace> [--output <output>]");
    assert!(
        app.ui.get_action_composer_open(),
        "a --name prefill must open the composer: {}",
        app.ui.get_error_message()
    );
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 2);

    let workspace = args.row_data(0).unwrap();
    assert_eq!(workspace.value.as_str(), "2");
    assert!(workspace.name_mode);

    let output = args.row_data(1).unwrap();
    assert_eq!(output.value.as_str(), "DP-1");

    assert_eq!(app.ui.get_new_keybind_action().as_str(), action);

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+N"))
            .and_then(toml::Value::as_str),
        Some(action)
    );
}

#[test]
fn catalog_prefills_a_spawn_flag_tail_verbatim() {
    let action = "spawn --single-instance kitty";
    let app = TestApp::new(
        "catalog-spawn-flag-tail",
        &format!("[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+I\" = \"{action}\"\n"),
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+I");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    let cmd = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(cmd.value.as_str(), "--single-instance kitty");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), action);

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+I"))
            .and_then(toml::Value::as_str),
        Some(action)
    );
}

#[test]
fn catalog_decrement_from_blank_selects_the_custom_sentinel() {
    let app = TestApp::new(
        "catalog-decrement-custom",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal"},{"id":"win-2","app_id":"foot","title":"Notes"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("window-focus <window-id>");
    assert!(app.ui.get_action_composer_open());
    let window = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(window.value.as_str(), "");

    app.find_combobox("Window id (required)")
        .invoke_accessible_decrement_action();
    let window = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(
        window.options.row_count(),
        0,
        "the custom sentinel must switch the row to text entry"
    );
    assert_eq!(window.value.as_str(), "");
    assert!(!window.value.contains("Custom"));
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "window-focus");
    assert_eq!(
        app.find_text_input("Window id (required)")
            .accessible_value()
            .as_deref(),
        Some("")
    );
}

#[test]
fn catalog_workspace_name_mode_toggles_and_auto_enables() {
    let app = TestApp::new(
        "catalog-workspace-name-mode",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("workspaces.json"),
        r#"[{"id":"DP-2:2","name":"2","index":2,"named":true},{"id":"DP-2:1","name":"main","index":1,"named":true}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("workspace-switch <workspace> [--output <output>]");
    assert!(app.ui.get_action_composer_open());

    app.find_combobox("Workspace (required)")
        .invoke_accessible_increment_action();
    let workspace = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(workspace.value.as_str(), "2");
    assert!(workspace.name_mode);
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch --name 2"
    );

    app.find_button("Stop using --name for Workspace")
        .invoke_accessible_default_action();
    let workspace = app.ui.get_action_args().row_data(0).unwrap();
    assert!(!workspace.name_mode);
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch 2"
    );

    app.find_button("Use --name for Workspace")
        .invoke_accessible_default_action();
    let workspace = app.ui.get_action_args().row_data(0).unwrap();
    assert!(workspace.name_mode);
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch --name 2"
    );

    app.find_combobox("Workspace (required)")
        .invoke_accessible_increment_action();
    let workspace = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(workspace.value.as_str(), "main");
    assert!(!workspace.name_mode);
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch main"
    );
}

#[test]
fn catalog_workspace_name_with_spaces_is_quoted() {
    let app = TestApp::new(
        "catalog-workspace-space",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("workspaces.json"),
        r#"[{"id":"DP-2:1","name":"My web","index":1,"active":true}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("workspace-switch <workspace> [--output <output>]");
    assert!(app.ui.get_action_composer_open());
    app.find_combobox("Workspace (required)")
        .invoke_accessible_increment_action();
    let workspace = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(workspace.value.as_str(), "My web");
    assert!(
        !workspace.name_mode,
        "a non-numeric workspace name must not enable --name"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "workspace-switch \"My web\""
    );
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("workspace-switch \"My web\"")
    );

    app.type_into("Chord", "Super+W");
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+W"))
            .and_then(toml::Value::as_str),
        Some("workspace-switch \"My web\"")
    );
}

#[test]
fn catalog_add_is_blocked_until_required_arguments_are_filled() {
    let app = TestApp::new(
        "catalog-add-guard",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal"},{"id":"win-2","app_id":"foot","title":"Notes"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();

    app.click_action("window-focus <window-id>");
    app.type_into("Chord", "Super+F");
    assert!(
        !app.ui.get_keybind_editor_ready(),
        "Add keybind must stay disabled while arguments are incomplete"
    );
    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert!(app.ui.get_action_composer_open());

    app.ui
        .invoke_add_keybind("Super+F".into(), "window-focus".into());
    assert_eq!(app.ui.get_keybinds().row_count(), 0);
    assert!(app.ui.get_action_composer_open());
    assert!(!app.ui.get_error_message().is_empty());

    app.find_combobox("Window id (required)")
        .invoke_accessible_increment_action();
    assert!(app.ui.get_action_composer_ready());
    app.find_button("Use action")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "window-focus win-1"
    );

    app.find_button("Add keybind")
        .invoke_accessible_default_action();
    assert_eq!(app.ui.get_keybinds().row_count(), 1);
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert_eq!(app.ui.get_new_keybind_chord().as_str(), "");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "");

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+F"))
            .and_then(toml::Value::as_str),
        Some("window-focus win-1")
    );
}

#[test]
fn catalog_prefills_a_bound_actions_current_arguments() {
    let app = TestApp::new(
        "catalog-prefill",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set master\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();

    app.click_action("layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    assert_eq!(args.row_data(0).unwrap().value.as_str(), "master");
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "layout-set master"
    );
    assert_eq!(
        app.ui.get_action_composer_apply_label().as_str(),
        "Update binding"
    );

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("keybinds")
            .and_then(|bindings| bindings.get("Super+L"))
            .and_then(toml::Value::as_str),
        Some("layout-set master")
    );
}

#[test]
fn catalog_cancel_restores_the_previous_action_text() {
    // The merged Action field is also the catalog query, so a raw draft line
    // ("spawn kitty") filters its own catalog row away. Reach the composer
    // through the bound action instead, where the field holds the same line and
    // the catalog is unfiltered; this keeps the prefill and cancel guarantees.
    let app = TestApp::new(
        "catalog-cancel",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert_eq!(
        keybind_action_field(&app).accessible_value().as_deref(),
        Some("spawn kitty"),
        "the merged field must hold the bound action"
    );

    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "spawn kitty",
        "the composer must prefill the bound action's existing argument"
    );
    app.type_into("Cmd (required)", "foot");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");

    app.find_button("Cancel action arguments")
        .invoke_accessible_default_action();
    assert!(!app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_dirty());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("spawn kitty")
    );
}

#[test]
fn catalog_apply_keeps_arguments_when_raw_buffer_is_dirty() {
    let app = TestApp::new(
        "catalog-raw-guard",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Raw TOML");
    app.find_editor("Raw TOML").set_accessible_value(
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n# raw draft\n",
    );
    assert!(app.ui.get_raw_dirty());

    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_keybind_editor_is_new());
    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.type_into("Cmd (required)", "foot");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");

    app.find_button("Update binding")
        .invoke_accessible_default_action();
    assert!(app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert!(!app.ui.get_keybind_editor_is_new());
    assert_eq!(
        app.find_text_input("Chord").accessible_value().as_deref(),
        Some("Super+L"),
        "the change-action editor must render the bound chord in its Chord field"
    );
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "foot"
    );
    assert!(
        app.ui.get_error_message().contains("raw TOML"),
        "unexpected error: {}",
        app.ui.get_error_message()
    );
    let keybinds = app.ui.get_keybinds();
    let binding = keybinds
        .iter()
        .find(|binding| binding.chord.as_str() == "Super+L")
        .expect("selected binding");
    assert_eq!(binding.action.as_str(), "spawn kitty");
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n"
    );
}

#[test]
fn catalog_add_keeps_arguments_when_raw_buffer_is_dirty() {
    let app = TestApp::new(
        "catalog-raw-add-guard",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Raw TOML");
    app.find_editor("Raw TOML").set_accessible_value(
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n# raw draft\n",
    );
    assert!(app.ui.get_raw_dirty());

    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    assert!(app.ui.get_keybind_editor_open());
    app.click_action("spawn <cmd...>");
    assert!(app.ui.get_action_composer_open());
    app.type_into("Cmd (required)", "foot");
    app.type_into("Chord", "Super+F");
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");

    app.ui
        .invoke_add_keybind("Super+F".into(), "spawn foot".into());
    assert!(app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());
    assert_eq!(
        app.find_text_input("Action").accessible_value().as_deref(),
        Some("spawn foot")
    );
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "foot"
    );
    assert_eq!(app.ui.get_new_keybind_action().as_str(), "spawn foot");
    assert!(
        app.ui.get_error_message().contains("raw TOML"),
        "unexpected error: {}",
        app.ui.get_error_message()
    );
    let keybinds = app.ui.get_keybinds();
    assert_eq!(keybinds.row_count(), 1);
    assert!(
        keybinds
            .iter()
            .all(|binding| binding.chord.as_str() != "Super+F")
    );
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"spawn kitty\"\n"
    );
}

#[test]
fn deleting_the_edited_binding_closes_the_editor_and_composer() {
    let app = TestApp::new(
        "catalog-delete-close",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+L\" = \"layout-set scrolling\"\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Keybinds");
    open_keybind(&app, "Super+L");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("layout-set <scrolling|dwindle|master|stacking|toggle [mode1 mode2 ...]>");
    assert!(app.ui.get_action_composer_open());
    assert!(app.ui.get_keybind_editor_open());

    app.ui.invoke_delete_keybind("Super+L".into());
    assert!(!app.ui.get_action_composer_open());
    assert!(!app.ui.get_keybind_editor_open());
    assert_eq!(app.ui.get_keybinds().row_count(), 0);

    app.find_button("Save config")
        .invoke_accessible_default_action();
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    if let Some(bindings) = saved.get("keybinds").and_then(toml::Value::as_table) {
        assert!(bindings.is_empty());
    }
}

#[test]
fn catalog_pool_presets_come_from_live_effects() {
    let app = TestApp::new(
        "catalog-effect-pool",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("effects.json"),
        r#"{"presets":[{"name":"glow","kind":"border"}],"pools":[{"name":"borders","kind":"border"},{"name":"screens","kind":"screen"}],"cursor":{},"owners":[]}"#,
    )
    .unwrap();
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "effect-border-cycle");

    app.click_action("effect-border-cycle [<pool>] [--window <window-id>]");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 2);

    let pool = args.row_data(0).unwrap();
    assert_eq!(pool.label.as_str(), "Pool");
    assert!(!pool.required);
    assert_eq!(pool.value.as_str(), "");
    assert_eq!(pool.placeholder.as_str(), "optional");
    let pool_options: Vec<String> = (0..pool.options.row_count())
        .map(|index| pool.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(pool_options, ["borders", "Custom…"].map(str::to_string));

    let window = args.row_data(1).unwrap();
    assert_eq!(window.label.as_str(), "Window id");
    assert!(!window.required);
    assert_eq!(window.value.as_str(), "");
    let window_options: Vec<String> = (0..window.options.row_count())
        .map(|index| window.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(window_options, ["win-1", "Custom…"].map(str::to_string));

    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "effect-border-cycle"
    );

    app.find_combobox("Pool")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "borders"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "effect-border-cycle borders"
    );

    app.find_combobox("Window id")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(1).unwrap().value.as_str(),
        "win-1"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "effect-border-cycle borders --window win-1"
    );
}

#[test]
fn catalog_effect_name_presets_include_presets_pools_and_off() {
    let app = TestApp::new(
        "catalog-effect-name",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("effects.json"),
        r#"{"presets":[{"name":"glow","kind":"border"}],"pools":[{"name":"borders","kind":"border"}],"cursor":{},"owners":[]}"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "effect-border-set");

    app.click_action("effect-border-set <name> [--window <window-id>]");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 2);
    let name = args.row_data(0).unwrap();
    assert_eq!(name.label.as_str(), "Name");
    assert!(name.required);
    assert_eq!(name.value.as_str(), "");
    assert_eq!(name.placeholder.as_str(), "<name>");
    let options: Vec<String> = (0..name.options.row_count())
        .map(|index| name.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        options,
        ["glow", "borders", "off", "Custom…"].map(str::to_string)
    );
    assert!(!app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "effect-border-set"
    );

    app.find_combobox("Name (required)")
        .invoke_accessible_increment_action();
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "glow"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "effect-border-set glow"
    );
}

#[test]
fn catalog_scratchpad_presets_come_from_config_and_windows() {
    let app = TestApp::new(
        "catalog-scratchpad",
        "[general]\nmod_key = \"Super\"\n\n[[scratchpad]]\nname = \"terminal\"\n\n[[scratchpad]]\nname = \"music\"\n\n[keybinds]\n",
        KEYBIND_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    std::fs::write(
        app.config.parent().unwrap().join("windows.json"),
        r#"[{"id":"win-1","app_id":"kitty","title":"Terminal","scratchpad":"terminal"},{"id":"win-2","app_id":"music","title":"Player","scratchpad":"monitor"}]"#,
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    app.click_sidebar("Keybinds");
    app.find_button("New keybind")
        .invoke_accessible_default_action();
    app.type_into("Action", "scratchpad-toggle");

    app.click_action("scratchpad-toggle [<scratchpad>]");
    assert!(app.ui.get_action_composer_open());
    let args = app.ui.get_action_args();
    assert_eq!(args.row_count(), 1);
    let scratchpad = args.row_data(0).unwrap();
    assert_eq!(scratchpad.label.as_str(), "Scratchpad");
    assert!(!scratchpad.required);
    assert_eq!(scratchpad.value.as_str(), "");
    assert_eq!(scratchpad.placeholder.as_str(), "optional");
    let options: Vec<String> = (0..scratchpad.options.row_count())
        .map(|index| scratchpad.options.row_data(index).unwrap().to_string())
        .collect();
    assert_eq!(
        options,
        ["terminal", "music", "monitor", "Custom…"].map(str::to_string)
    );
    assert_eq!(
        options
            .iter()
            .filter(|option| option.as_str() == "terminal")
            .count(),
        1,
        "duplicate scratchpad names must be deduplicated"
    );
    assert!(app.ui.get_action_composer_ready());
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "scratchpad-toggle"
    );

    for _ in 0..2 {
        app.find_combobox("Scratchpad")
            .invoke_accessible_increment_action();
    }
    assert_eq!(
        app.ui.get_action_args().row_data(0).unwrap().value.as_str(),
        "music"
    );
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "scratchpad-toggle music"
    );

    for _ in 0..2 {
        app.find_combobox("Scratchpad")
            .invoke_accessible_increment_action();
    }
    let scratchpad = app.ui.get_action_args().row_data(0).unwrap();
    assert_eq!(
        scratchpad.options.row_count(),
        0,
        "the custom sentinel must switch the row to text entry"
    );
    app.type_into("Scratchpad", "my pad");
    assert_eq!(
        app.ui.get_new_keybind_action().as_str(),
        "scratchpad-toggle \"my pad\""
    );
}

#[test]
fn config_inventory_lists_main_includes_and_unloaded() {
    let app = TestApp::with_files(
        "inventory-list",
        "[include]\nfiles=[\"appearance.toml\"]\n",
        SCHEMA,
        &[
            ("appearance.toml", "[appearance]\nrounded_corners = true\n"),
            ("extra.toml", "[appearance]\ncorner_radius = 4\n"),
        ],
    );
    app.click_sidebar("Dashboard");

    let files = app.ui.get_config_files();
    assert_eq!(files.row_count(), 3);
    let main = files.row_data(0).unwrap();
    assert_eq!(main.path.as_str(), "config.toml");
    assert_eq!(main.status.as_str(), "Main config");
    assert!(main.loaded);
    let appearance = files.row_data(1).unwrap();
    assert_eq!(appearance.path.as_str(), "appearance.toml");
    assert_eq!(appearance.status.as_str(), "Included");
    assert!(appearance.loaded);
    let extra = files.row_data(2).unwrap();
    assert_eq!(extra.path.as_str(), "extra.toml");
    assert_eq!(extra.status.as_str(), "Not loaded");
    assert!(!extra.loaded);
    assert!(extra.loadable);
    assert!(
        extra.summary.contains("section") || extra.summary.contains("setting"),
        "extra.toml summary: {}",
        extra.summary.as_str()
    );
}

#[test]
fn config_inventory_load_ignore_and_unignore() {
    let app = TestApp::with_files(
        "inventory-actions",
        "[include]\nfiles=[\"appearance.toml\"]\n",
        SCHEMA,
        &[
            ("appearance.toml", "[appearance]\nrounded_corners = true\n"),
            ("extra.toml", "[appearance]\ncorner_radius = 4\n"),
        ],
    );
    // The accessible tree only sees rows inside the window, so scroll the
    // Dashboard to its end, where the Config files inventory sits.
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Dashboard");
    scroll_dashboard_to_inventory(&app);

    app.find_button("Include extra.toml")
        .invoke_accessible_default_action();

    let saved = std::fs::read_to_string(&app.config).unwrap();
    let include_files = toml::from_str::<toml::Value>(&saved)
        .unwrap()
        .get("include")
        .and_then(|include| include.get("files"))
        .and_then(toml::Value::as_array)
        .unwrap()
        .clone();
    assert!(
        include_files.iter().any(|entry| entry
            .as_str()
            .is_some_and(|path| path.ends_with("extra.toml"))),
        "include.files should list extra.toml: {include_files:?}"
    );
    let extra = app
        .ui
        .get_config_files()
        .iter()
        .find(|file| file.path.as_str() == "extra.toml")
        .expect("extra.toml in the inventory");
    assert_eq!(extra.status.as_str(), "Included");
    assert!(extra.loaded);
    assert!(
        !app.ui
            .get_discovered_rules()
            .iter()
            .any(|file| file.path.as_str() == "extra.toml")
    );

    std::fs::write(
        app.config.parent().unwrap().join("ignored.toml"),
        "[appearance]\ncorner_radius = 5\n",
    )
    .unwrap();
    app.find_button("Refresh")
        .invoke_accessible_default_action();
    scroll_dashboard_to_inventory(&app);
    app.find_button("Exclude ignored.toml")
        .invoke_accessible_default_action();
    let ignored = app
        .ui
        .get_config_files()
        .iter()
        .find(|file| file.path.as_str() == "ignored.toml")
        .expect("ignored.toml in the inventory");
    assert_eq!(ignored.status.as_str(), "Ignored");
    assert!(ignored.ignored);
    assert!(
        !app.ui
            .get_discovered_rules()
            .iter()
            .any(|file| file.path.as_str() == "ignored.toml")
    );

    scroll_dashboard_to_inventory(&app);
    app.find_button("Unignore ignored.toml")
        .invoke_accessible_default_action();
    let unignored = app
        .ui
        .get_config_files()
        .iter()
        .find(|file| file.path.as_str() == "ignored.toml")
        .expect("ignored.toml still in the inventory");
    assert_eq!(unignored.status.as_str(), "Not loaded");
    assert!(unignored.loadable);
    assert!(!unignored.ignored);
}

#[test]
fn config_inventory_fits_the_minimum_window() {
    let app = TestApp::with_files(
        "inventory-width",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
        &[
            ("appearance.toml", "[appearance]\ncorner_radius = 4\n"),
            ("extra.toml", "[appearance]\ncorner_radius = 5\n"),
        ],
    );
    app.ui.window().set_size(slint::PhysicalSize::new(920, 600));
    app.click_sidebar("Dashboard");
    settle(300);

    // The Configuration and Compositor cards put the inventory below the first
    // viewport at 600 px, so scroll the Dashboard the way a user must. Every
    // action below is then asserted inside the scrolled viewport: reachable,
    // not merely present somewhere in the layout.
    let shell = dashboard_page_shell(&app);
    scroll_dashboard_to_inventory(&app);
    let viewport = shell.absolute_position();
    let viewport_bottom = viewport.y + shell.size().height;
    assert!(
        viewport_bottom <= 600.5,
        "the Dashboard shell overflows the minimum window: {viewport_bottom}"
    );

    for label in [
        "Rescan the config folder",
        "Open the Umbriel config folder",
        "Export a copy of the config files",
        "Include extra.toml",
        "Exclude extra.toml",
    ] {
        let button = app.find_button(label);
        let position = button.absolute_position();
        let size = button.size();
        let right = position.x + size.width;
        assert!(
            right <= 920.0,
            "{label} overflows the minimum window: {right}"
        );
        assert!(
            position.x >= viewport.x - 0.5,
            "{label} starts left of the Dashboard column: {} < {}",
            position.x,
            viewport.x
        );
        assert!(
            position.y >= viewport.y - 0.5 && position.y + size.height <= viewport_bottom + 0.5,
            "{label} is not reachable inside the scrolled Dashboard viewport: \
             {}..{} vs {}..{}",
            position.y,
            position.y + size.height,
            viewport.y,
            viewport_bottom
        );
    }
}

#[test]
fn config_inventory_edit_opens_raw_editor() {
    let app = TestApp::with_files(
        "inventory-edit",
        "[include]\nfiles=[\"appearance.toml\"]\n",
        SCHEMA,
        &[("appearance.toml", "[appearance]\nrounded_corners = true\n")],
    );
    app.click_sidebar("Dashboard");
    scroll_dashboard_to_inventory(&app);

    app.find_button("Edit config.toml")
        .invoke_accessible_default_action();

    assert_eq!(app.ui.get_page_title().as_str(), "Raw TOML");
    assert!(app.ui.get_raw_path_label().contains("config.toml"));
    let editor = app.find_editor("Raw TOML");
    let content = editor
        .accessible_value()
        .map(|value| value.as_str().to_string());
    assert!(
        content
            .as_deref()
            .is_some_and(|text| text.contains("[include]")),
        "editor content: {content:?}"
    );
    assert!(
        content
            .as_deref()
            .is_some_and(|text| text.contains("appearance.toml")),
        "editor content: {content:?}"
    );
}

// --- Config-option prerequisites -------------------------------------------
//
// `src/dependencies.rs` hides rows whose same-page prerequisite is off and
// prefixes a notice on rows whose prerequisite is decided elsewhere. A row
// that is configured or has a pending edit stays visible. These journeys assert
// both presence and absence through the rendered group model, and the notice
// through the description Text's accessible label.

const BLUR_NOTE: &str = "Only used while blur is enabled.";

const BLUR_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "appearance.blur.enabled", "type": "bool", "default": true},
        {"path": "appearance.blur.radius", "type": "int", "min": 0, "max": 100, "default": 20},
        {"path": "appearance.blur.passes", "type": "int", "min": 1, "max": 8, "default": 2}
    ]
}"#;

/// A rendered row from the current page's group model, across all groups.
fn row_by_key(app: &TestApp, key: &str) -> Option<vespera::RowItem> {
    for group in app.ui.get_groups().iter() {
        for row in group.rows.iter() {
            if row.key.as_str() == key {
                return Some(row);
            }
        }
    }
    None
}

fn visible_row(app: &TestApp, key: &str) -> vespera::RowItem {
    row_by_key(app, key).unwrap_or_else(|| panic!("row {key} is not rendered"))
}

fn assert_row_visible(app: &TestApp, key: &str) {
    assert!(
        row_by_key(app, key).is_some(),
        "row {key} should be visible"
    );
}

fn assert_row_hidden(app: &TestApp, key: &str) {
    assert!(row_by_key(app, key).is_none(), "row {key} should be hidden");
}

fn assert_row_description_omits(app: &TestApp, key: &str, note: &str) {
    let description = visible_row(app, key).description.to_string();
    assert!(
        !description.contains(note),
        "row {key} description {description:?} unexpectedly contains {note:?}"
    );
}

fn assert_row_notice(app: &TestApp, key: &str, sentence: &str) {
    let row = visible_row(app, key);
    assert_eq!(
        row.notice.as_str(),
        sentence,
        "row {key} notice {:?} != {sentence:?}",
        row.notice
    );
}

fn assert_row_notice_without_badge(app: &TestApp, key: &str, sentence: &str) {
    let row = visible_row(app, key);
    assert_eq!(
        row.notice.as_str(),
        sentence,
        "row {key} notice {:?} != {sentence:?}",
        row.notice
    );
    assert!(
        row.notice_label.is_empty(),
        "row {key} notice badge {:?} should be empty",
        row.notice_label
    );
}

fn assert_row_notice_label(app: &TestApp, key: &str, label: &str) {
    let row = visible_row(app, key);
    assert_eq!(
        row.notice_label.as_str(),
        label,
        "row {key} notice badge {:?} != {label:?}",
        row.notice_label
    );
}

fn assert_row_notice_parts(app: &TestApp, key: &str, label: &str, sentence: &str) {
    assert_row_notice_label(app, key, label);
    assert_row_notice(app, key, sentence);
}

fn assert_row_no_notice(app: &TestApp, key: &str) {
    let row = visible_row(app, key);
    assert!(
        row.notice.is_empty(),
        "row {key} unexpectedly has notice {:?}",
        row.notice
    );
    assert!(
        row.notice_label.is_empty(),
        "row {key} unexpectedly has badge {:?}",
        row.notice_label
    );
}

fn assert_row_notice_omits(app: &TestApp, key: &str, fragment: &str) {
    let notice = visible_row(app, key).notice.to_string();
    assert!(
        !notice.contains(fragment),
        "row {key} notice {notice:?} unexpectedly contains {fragment:?}"
    );
}

fn assert_accessible_notice(app: &TestApp, sentence: &str) {
    assert!(
        find_accessible_text(app, sentence).is_some(),
        "notice line {sentence:?} is not exposed to assistive technology"
    );
}

fn assert_no_accessible_notice(app: &TestApp, sentence: &str) {
    assert!(
        find_accessible_text(app, sentence).is_none(),
        "notice line {sentence:?} should be absent"
    );
}

fn group_header_present(app: &TestApp, label: &str) -> bool {
    ElementHandle::find_by_element_id(&app.ui, "SettingGroupPanel::group_header")
        .find(|element| element.accessible_label().as_deref() == Some(label))
        .is_some()
}

fn commit_text_input(app: &TestApp, label: &str, text: &str) {
    let field = app.find_text_input(label);
    field.mock_single_click(slint::platform::PointerEventButton::Left);
    field.set_accessible_value(text);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
    settle(250);
}

/// Expands a settings group unless it is already open.
fn ensure_group_expanded(app: &TestApp, title: &str) {
    let collapsed = app
        .ui
        .get_groups()
        .iter()
        .find(|group| group.title.as_str() == title)
        .map(|group| group.collapsed)
        .unwrap_or(true);
    if collapsed {
        app.find_group_header(title)
            .invoke_accessible_default_action();
        settle(250);
    }
}

#[test]
fn blur_sub_options_hide_until_blur_is_enabled() {
    let app = TestApp::new("prereq-blur-toggle", "# default settings\n", BLUR_SCHEMA);
    app.click_sidebar("Appearance");

    assert_row_visible(&app, "appearance.blur.enabled");
    assert_row_visible(&app, "appearance.blur.radius");
    assert_row_visible(&app, "appearance.blur.passes");

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_dirty(), "the master toggle should be pending");
    assert_row_visible(&app, "appearance.blur.enabled");
    assert_row_hidden(&app, "appearance.blur.radius");
    assert_row_hidden(&app, "appearance.blur.passes");

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "appearance.blur.radius");
    assert_row_visible(&app, "appearance.blur.passes");
}

#[test]
fn configured_row_survives_a_disabled_prerequisite_with_a_notice() {
    let app = TestApp::new(
        "prereq-blur-configured",
        "[appearance.blur]\nenabled = false\nradius = 12\n",
        BLUR_SCHEMA,
    );
    app.click_sidebar("Appearance");

    let radius = visible_row(&app, "appearance.blur.radius");
    assert!(radius.editable, "a configured radius must stay editable");
    assert_row_notice_parts(&app, "appearance.blur.radius", "Needs blur", BLUR_NOTE);
    assert_row_description_omits(&app, "appearance.blur.radius", BLUR_NOTE);
    assert_row_hidden(&app, "appearance.blur.passes");
    assert!(
        app.find_slider("Radius").accessible_value().as_deref() == Some("12"),
        "the configured radius should keep its value"
    );
    assert_accessible_notice(&app, BLUR_NOTE);
}

#[test]
fn pending_child_edit_keeps_its_row_when_the_parent_turns_off() {
    let app = TestApp::new(
        "prereq-blur-pending",
        "[appearance.blur]\nenabled = true\n",
        BLUR_SCHEMA,
    );
    app.click_sidebar("Appearance");

    app.find_slider("Radius")
        .invoke_accessible_increment_action();
    settle(200);
    assert!(app.ui.get_dirty());

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);

    let radius = visible_row(&app, "appearance.blur.radius");
    assert!(radius.dirty, "the radius edit should still be pending");
    assert_row_notice_parts(&app, "appearance.blur.radius", "Needs blur", BLUR_NOTE);
    assert!(
        find_slider_opt(&app, "Radius").is_some(),
        "a pending child edit must stay editable"
    );
    assert_accessible_notice(&app, BLUR_NOTE);
}

#[test]
fn title_bar_options_appear_when_a_mode_is_chosen() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "appearance.title_bar.buttons", "type": "string_array", "default": []}
        ]
    }"#;
    let app = TestApp::new("prereq-title-bar", "# default settings\n", schema);
    app.click_sidebar("Appearance");

    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("off")
    );
    assert_row_visible(&app, "appearance.title_bar.mode");
    assert_row_hidden(&app, "appearance.title_bar.height");
    assert_row_hidden(&app, "appearance.title_bar.buttons");

    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        app.find_combobox("Mode").accessible_value().as_deref(),
        Some("forced")
    );
    assert_row_visible(&app, "appearance.title_bar.height");
    assert_row_visible(&app, "appearance.title_bar.buttons");

    app.find_combobox("Mode")
        .invoke_accessible_decrement_action();
    settle(250);
    assert_row_hidden(&app, "appearance.title_bar.height");
    assert_row_hidden(&app, "appearance.title_bar.buttons");
}

#[test]
fn animation_event_options_follow_the_event_switch() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.blur.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_in.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_in.duration_ms", "type": "int", "min": 0, "max": 2000, "default": 200},
            {"path": "animation.windows_in.curve", "type": "string", "format": "curve", "default": "ease"},
            {"path": "animation.windows_in.effect", "type": "string", "default": ""},
            {"path": "animation.scratchpad.enabled", "type": "bool", "default": true},
            {"path": "animation.scratchpad.dim", "type": "bool", "default": true},
            {"path": "animation.scratchpad.blur", "type": "bool", "default": true}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-animation-event",
        "[animation.windows_in]\nenabled = false\n\n[animation.scratchpad]\nenabled = false\n",
        schema,
    );
    app.click_sidebar("Animation");

    assert_row_visible(&app, "animation.windows_in.enabled");
    assert_row_hidden(&app, "animation.windows_in.duration_ms");
    assert_row_hidden(&app, "animation.windows_in.curve");
    assert_row_hidden(&app, "animation.windows_in.effect");

    assert_row_visible(&app, "animation.scratchpad.enabled");
    assert_row_visible(&app, "animation.scratchpad.dim");
    assert_row_visible(&app, "animation.scratchpad.blur");
}

#[test]
fn animation_style_and_scale_hide_when_an_effect_is_set() {
    // Umbriel's animation docs: windows_in/windows_out keep their built-in
    // fade and style only while no effect is selected; with an effect selected
    // `style` and `scale` are ignored.
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.windows_in.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_in.effect", "type": "string", "default": ""},
            {"path": "animation.windows_in.style", "type": "enum", "values": ["popin", "zoom", "slide", "fade", "none"], "default": "popin"},
            {"path": "animation.windows_in.scale", "type": "float", "min": 0.0, "max": 1.0, "default": 0.5},
            {"path": "effects.preset.<name>.kind", "type": "string", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-animation-effect",
        "[effects.preset.swirl]\nkind = \"animation\"\n\n[animation.windows_in]\neffect = \"swirl\"\n",
        schema,
    );
    app.click_sidebar("Animation");

    assert_row_hidden(&app, "animation.windows_in.style");
    assert_row_hidden(&app, "animation.windows_in.scale");

    commit_text_input(&app, "Effect", "");
    assert_row_visible(&app, "animation.windows_in.style");
    assert_row_visible(&app, "animation.windows_in.scale");

    commit_text_input(&app, "Effect", "swirl");
    assert_row_hidden(&app, "animation.windows_in.style");
    assert_row_hidden(&app, "animation.windows_in.scale");
}

#[test]
fn hot_corner_options_follow_enabled() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "hot_corners.top_left.enabled", "type": "bool", "default": true},
            {"path": "hot_corners.top_left.delay_ms", "type": "int", "min": 0, "max": 2000, "default": 250},
            {"path": "hot_corners.top_left.action", "type": "string", "format": "action", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-hot-corner",
        "[hot_corners.top_left]\nenabled = false\n",
        schema,
    );
    app.click_sidebar("Hot Corners");

    assert_row_visible(&app, "hot_corners.top_left.enabled");
    assert_row_hidden(&app, "hot_corners.top_left.delay_ms");
    assert_row_hidden(&app, "hot_corners.top_left.action");

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "hot_corners.top_left.delay_ms");
    assert_row_visible(&app, "hot_corners.top_left.action");
}

#[test]
fn window_rule_position_notices_only_when_it_can_be_wrong() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.anchor", "type": "enum", "values": ["center", "top_left"], "default": "center"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000},
            {"path": "window_rule[].default_position.y", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let config = "\
[[window_rule]]
match.app_id = \"clean\"

[[window_rule]]
match.app_id = \"tiling\"
default_floating = false
default_position = { x = 10, y = 20 }

[[window_rule]]
match.app_id = \"floating\"
default_floating = true
default_position = { x = 10, y = 20 }
";
    let note = "Only applies to floating windows; enable Default floating for this rule.";
    let app = TestApp::new("prereq-rule-placement", config, schema);
    app.click_sidebar("Window Rules");
    assert_eq!(app.ui.get_rules().row_count(), 3);

    app.find_rule("clean").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rule_selected_title().as_str(), "clean");
    assert_row_visible(&app, "window_rule[0].default_position.x");
    assert_row_visible(&app, "window_rule[0].default_position.y");
    assert_row_no_notice(&app, "window_rule[0].default_position.x");
    assert_row_no_notice(&app, "window_rule[0].default_position.y");

    app.find_rule("tiling").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rule_selected_title().as_str(), "tiling");
    assert_row_visible(&app, "window_rule[1].default_position.x");
    assert_row_visible(&app, "window_rule[1].default_position.y");
    assert_row_notice_parts(
        &app,
        "window_rule[1].default_position.x",
        "Needs Default floating",
        note,
    );
    assert_row_notice_parts(
        &app,
        "window_rule[1].default_position.y",
        "Needs Default floating",
        note,
    );

    app.find_rule("floating").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rule_selected_title().as_str(), "floating");
    assert_row_visible(&app, "window_rule[2].default_position.x");
    assert_row_visible(&app, "window_rule[2].default_position.y");
    assert_row_no_notice(&app, "window_rule[2].default_position.x");
    assert_row_no_notice(&app, "window_rule[2].default_position.y");
}

#[test]
fn rule_blur_options_follow_the_global_switch() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.blur.enabled", "type": "bool", "default": true},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].blur_popups", "type": "bool", "default": false},
            {"path": "window_rule[].blur_optimized", "type": "bool", "default": false},
            {"path": "layer_rule[].match.namespace", "type": "string", "default": ""},
            {"path": "layer_rule[].blur_popups", "type": "bool", "default": false}
        ]
    }"#;
    let config = "\
[appearance.blur]
enabled = false

[[window_rule]]
match.app_id = \"kitty\"

[[layer_rule]]
match.namespace = \"bar\"
";
    let app = TestApp::new("prereq-rule-blur", config, schema);

    app.click_sidebar("Window Rules");
    assert_row_hidden(&app, "window_rule[0].blur_popups");
    assert_row_hidden(&app, "window_rule[0].blur_optimized");
    app.click_sidebar("Layer Rules");
    assert_row_hidden(&app, "layer_rule[0].blur_popups");

    app.click_sidebar("Appearance");
    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);

    app.click_sidebar("Window Rules");
    assert_row_visible(&app, "window_rule[0].blur_popups");
    assert_row_visible(&app, "window_rule[0].blur_optimized");
    app.click_sidebar("Layer Rules");
    assert_row_visible(&app, "layer_rule[0].blur_popups");
}

#[test]
fn scratchpad_layout_fields_follow_the_effective_mode() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "scratchpad[].name", "type": "string", "default": ""},
            {"path": "scratchpad[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "stacking"},
            {"path": "scratchpad[].layout.master.position", "type": "enum", "values": ["left", "center", "right"], "default": "left"}
        ]
    }"#;
    let config = "\
[[scratchpad]]
name = \"notes\"

[[scratchpad]]
name = \"mastered\"
layout.mode = \"master\"
";
    let app = TestApp::new("prereq-scratchpad-layout", config, schema);
    app.click_sidebar("Scratchpads");
    assert_eq!(app.ui.get_rules().row_count(), 2);

    app.find_rule("Scratchpad notes")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "scratchpad[0].layout.mode");
    assert_row_hidden(&app, "scratchpad[0].layout.master.position");

    app.find_rule("Scratchpad mastered")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "scratchpad[1].layout.mode");
    assert_row_visible(&app, "scratchpad[1].layout.master.position");
}

#[test]
fn output_sdr_options_notice_without_hdr() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "output.<name>.sdr_white", "type": "int", "min": 80, "max": 1000, "default": 200}
        ]
    }"#;
    let note = "Only applies while HDR is active.";
    let app = TestApp::new(
        "prereq-output-hdr",
        "[output.DP-1]\nhdr = \"off\"\n",
        schema,
    );
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Outputs");

    assert_row_visible(&app, "output.DP-1.sdr_white");
    assert_row_notice_parts(&app, "output.DP-1.sdr_white", "Needs HDR", note);
    assert_accessible_notice(&app, note);

    app.find_combobox("HDR")
        .invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        app.find_combobox("HDR").accessible_value().as_deref(),
        Some("on")
    );
    assert_row_visible(&app, "output.DP-1.sdr_white");
    assert_row_no_notice(&app, "output.DP-1.sdr_white");
    assert_no_accessible_notice(&app, note);
}

#[test]
fn hidden_rows_are_absent_from_search() {
    let hidden = TestApp::new(
        "prereq-search-hidden",
        "[appearance.blur]\nenabled = false\n",
        BLUR_SCHEMA,
    );
    hidden.type_into("Search settings", "radius");
    settle(250);
    assert_row_hidden(&hidden, "appearance.blur.radius");
    drop(hidden);

    let configured = TestApp::new(
        "prereq-search-configured",
        "[appearance.blur]\nenabled = false\nradius = 12\n",
        BLUR_SCHEMA,
    );
    configured.type_into("Search settings", "radius");
    settle(250);
    assert_row_notice_parts(
        &configured,
        "appearance.blur.radius",
        "Needs blur",
        BLUR_NOTE,
    );
    assert_accessible_notice(&configured, BLUR_NOTE);
}

#[test]
fn completely_gated_group_is_not_rendered() {
    // The Master fields are the only rows in the Master group, and the
    // scratchpad/workspace layout gate hides all of them outside master mode.
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "stacking"},
            {"path": "workspace[].layout.master.position", "type": "enum", "values": ["left", "center", "right"], "default": "left"},
            {"path": "workspace[].layout.dwindle.preserve_split", "type": "bool", "default": false}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-gated-group",
        "[[workspace]]\nname = \"dev\"\nlayout.mode = \"dwindle\"\n",
        schema,
    );
    app.click_sidebar("Workspace Rules");
    assert_eq!(app.ui.get_rules().row_count(), 1);
    assert_eq!(
        app.ui.get_rules().row_data(0).unwrap().title.as_str(),
        "Workspace dev"
    );

    assert_row_hidden(&app, "workspace[0].layout.master.position");
    assert_row_visible(&app, "workspace[0].layout.dwindle.preserve_split");
    assert!(!group_header_present(&app, "Master"));
    assert!(!group_tab_titles(&app).iter().any(|title| title == "Master"));
    assert!(group_header_present(&app, "Dwindle"));

    // The Layout group is collapsed by default, so its control is not mounted.
    app.find_group_header("Layout")
        .invoke_accessible_default_action();
    settle(250);
    app.find_combobox("Mode")
        .invoke_accessible_increment_action();
    settle(250);
    assert_row_visible(&app, "workspace[0].layout.master.position");
    assert_row_hidden(&app, "workspace[0].layout.dwindle.preserve_split");
    assert!(group_header_present(&app, "Master"));
    assert!(!group_header_present(&app, "Dwindle"));
    assert_eq!(app.ui.get_rules().row_count(), 1);
}

#[test]
fn rule_forced_title_bar_keeps_global_options_visible() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "appearance.title_bar.buttons", "type": "string_array", "default": []},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar", "type": "enum", "values": ["off", "forced"], "default": "off"}
        ]
    }"#;
    let note = "Only used when a title bar is enabled globally or by a window rule.";

    let plain = TestApp::new(
        "prereq-rule-title-bar-plain",
        "[appearance.title_bar]\nmode = \"off\"\n",
        schema,
    );
    plain.click_sidebar("Appearance");
    assert_row_hidden(&plain, "appearance.title_bar.height");
    assert_row_hidden(&plain, "appearance.title_bar.buttons");
    drop(plain);

    let saved = TestApp::new(
        "prereq-rule-title-bar",
        "[appearance.title_bar]\nmode = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\ntitle_bar = \"forced\"\n",
        schema,
    );
    saved.click_sidebar("Appearance");
    for key in [
        "appearance.title_bar.height",
        "appearance.title_bar.buttons",
    ] {
        assert_row_notice_without_badge(&saved, key, note);
        assert_row_description_omits(&saved, key, note);
    }
    drop(saved);

    let draft = TestApp::new(
        "prereq-rule-title-bar-draft",
        "[appearance.title_bar]\nmode = \"off\"\n",
        schema,
    );
    draft.click_sidebar("Window Rules");
    draft.find_button("Add").invoke_accessible_default_action();
    settle(250);
    draft
        .find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);
    draft
        .find_combobox("Title Bar")
        .invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        draft
            .find_combobox("Title Bar")
            .accessible_value()
            .as_deref(),
        Some("forced")
    );
    draft.click_sidebar("Appearance");
    for key in [
        "appearance.title_bar.height",
        "appearance.title_bar.buttons",
    ] {
        assert_row_notice_without_badge(&draft, key, note);
        assert_row_description_omits(&draft, key, note);
    }
}

#[test]
fn rule_enabled_shadow_keeps_softness_visible() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.shadow.enabled", "type": "bool", "default": true},
            {"path": "appearance.shadow.softness", "type": "int", "min": 0, "max": 100, "default": 10},
            {"path": "appearance.shadow.offset_x", "type": "int", "min": -20, "max": 20, "default": 2},
            {"path": "appearance.shadow.offset_y", "type": "int", "min": -20, "max": 20, "default": 4},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].shadow", "type": "bool", "default": false}
        ]
    }"#;
    let note = "Only used while shadows are enabled globally or by a window rule.";

    let plain = TestApp::new(
        "prereq-rule-shadow-plain",
        "[appearance.shadow]\nenabled = false\n",
        schema,
    );
    plain.click_sidebar("Appearance");
    for key in [
        "appearance.shadow.softness",
        "appearance.shadow.offset_x",
        "appearance.shadow.offset_y",
    ] {
        assert_row_hidden(&plain, key);
    }
    drop(plain);

    let saved = TestApp::new(
        "prereq-rule-shadow",
        "[appearance.shadow]\nenabled = false\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\nshadow = true\n",
        schema,
    );
    saved.click_sidebar("Appearance");
    for key in [
        "appearance.shadow.softness",
        "appearance.shadow.offset_x",
        "appearance.shadow.offset_y",
    ] {
        assert_row_notice_without_badge(&saved, key, note);
        assert_row_description_omits(&saved, key, note);
    }
}

#[test]
fn sdr_gamut_follows_the_color_profile() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "output.<name>.color_profile", "type": "enum", "values": ["edid", "none"], "default": "none"},
            {"path": "output.<name>.sdr_white", "type": "int", "min": 80, "max": 1000, "default": 200},
            {"path": "output.<name>.sdr_gamut", "type": "enum", "values": ["srgb", "p3"], "default": "srgb"}
        ]
    }"#;
    let hdr_note = "Only applies while HDR is active.";
    let profile_note = "Only applies while a color profile is active.";
    let app = TestApp::new(
        "prereq-sdr-gamut",
        "[output.DP-1]\nhdr = \"off\"\ncolor_profile = \"edid\"\n",
        schema,
    );
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    app.click_sidebar("Outputs");

    assert_row_visible(&app, "output.DP-1.sdr_gamut");
    assert_row_no_notice(&app, "output.DP-1.sdr_gamut");
    assert_row_notice_parts(&app, "output.DP-1.sdr_white", "Needs HDR", hdr_note);

    app.find_combobox("Color Profile")
        .invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        app.find_combobox("Color Profile")
            .accessible_value()
            .as_deref(),
        Some("none")
    );
    assert_row_visible(&app, "output.DP-1.sdr_gamut");
    assert_row_notice_parts(
        &app,
        "output.DP-1.sdr_gamut",
        "Needs a color profile",
        profile_note,
    );
    assert_row_notice_parts(&app, "output.DP-1.sdr_white", "Needs HDR", hdr_note);
}

#[test]
fn drag_physics_options_need_animations() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_drag.physics", "type": "bool", "default": true},
            {"path": "animation.windows_drag.stiffness", "type": "float", "min": 1.0, "max": 100.0, "default": 20.0},
            {"path": "animation.windows_drag.damping", "type": "float", "min": 1.0, "max": 100.0, "default": 20.0},
            {"path": "animation.windows_drag.max_displacement_px", "type": "int", "min": 0, "max": 1000, "default": 200}
        ]
    }"#;
    let note = "Physics needs animations enabled.";
    let app = TestApp::new(
        "prereq-drag-physics",
        "[animation]\nenabled = false\n\n[animation.windows_drag]\nphysics = true\n",
        schema,
    );
    app.find_button("Advanced")
        .invoke_accessible_default_action();
    settle(250);
    assert!(
        app.ui.get_advanced(),
        "the Advanced filter did not enable before opening Animation"
    );
    app.click_sidebar("Animation");
    settle(250);

    assert_row_visible(&app, "animation.enabled");
    assert_row_notice_parts(
        &app,
        "animation.windows_drag.physics",
        "Needs animations",
        note,
    );
    assert_row_hidden(&app, "animation.windows_drag.stiffness");
    assert_row_hidden(&app, "animation.windows_drag.damping");
    assert_row_hidden(&app, "animation.windows_drag.max_displacement_px");

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_no_notice(&app, "animation.windows_drag.physics");
    assert_row_visible(&app, "animation.windows_drag.stiffness");
    assert_row_visible(&app, "animation.windows_drag.damping");
    assert_row_visible(&app, "animation.windows_drag.max_displacement_px");
}

#[test]
fn unfocused_dim_hides_under_either_switch() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.enabled", "type": "bool", "default": true},
            {"path": "animation.dim_unfocused.enabled", "type": "bool", "default": true},
            {"path": "animation.dim_unfocused.dim", "type": "float", "min": 0.0, "max": 1.0, "default": 0.5}
        ]
    }"#;

    let animations_off = TestApp::new(
        "prereq-dim-animations-off",
        "[animation]\nenabled = false\n\n[animation.dim_unfocused]\nenabled = true\n",
        schema,
    );
    animations_off.click_sidebar("Animation");
    assert_row_hidden(&animations_off, "animation.dim_unfocused.dim");
    drop(animations_off);

    let dim_off = TestApp::new(
        "prereq-dim-switch-off",
        "[animation]\nenabled = true\n\n[animation.dim_unfocused]\nenabled = false\n",
        schema,
    );
    dim_off.click_sidebar("Animation");
    assert_row_hidden(&dim_off, "animation.dim_unfocused.dim");
    drop(dim_off);

    let both_on = TestApp::new(
        "prereq-dim-on",
        "[animation]\nenabled = true\n\n[animation.dim_unfocused]\nenabled = true\n",
        schema,
    );
    both_on.click_sidebar("Animation");
    assert_row_visible(&both_on, "animation.dim_unfocused.dim");
    assert_row_no_notice(&both_on, "animation.dim_unfocused.dim");
}

#[test]
fn rule_border_effect_satisfies_the_unfocused_flag() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "effects.border", "type": "string", "format": "effect", "default": ""},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].border_effect", "type": "string", "format": "effect", "default": ""},
            {"path": "window_rule[].border_effect_unfocused", "type": "bool", "default": false}
        ]
    }"#;
    let global_note = "Requires a border effect in effects.border.";
    let rule_note = "This rule disables border effects.";

    let empty_global = TestApp::new(
        "prereq-rule-border-effect",
        "[effects]\nborder = \"\"\n\n[[window_rule]]\nmatch.app_id = \"pulse\"\nborder_effect = \"pulse\"\n\n[[window_rule]]\nmatch.app_id = \"off\"\nborder_effect = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"inherit\"\n",
        schema,
    );
    empty_global.click_sidebar("Window Rules");

    empty_global
        .find_rule("pulse")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&empty_global, "window_rule[0].border_effect_unfocused");
    assert_row_no_notice(&empty_global, "window_rule[0].border_effect_unfocused");

    empty_global
        .find_rule("off")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&empty_global, "window_rule[1].border_effect_unfocused");
    assert_row_notice_parts(
        &empty_global,
        "window_rule[1].border_effect_unfocused",
        "Needs border effects on",
        rule_note,
    );
    assert_row_notice_omits(
        &empty_global,
        "window_rule[1].border_effect_unfocused",
        global_note,
    );

    empty_global
        .find_rule("inherit")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&empty_global, "window_rule[2].border_effect_unfocused");
    assert_row_notice_parts(
        &empty_global,
        "window_rule[2].border_effect_unfocused",
        "Needs a border effect",
        global_note,
    );
    assert_row_notice_omits(
        &empty_global,
        "window_rule[2].border_effect_unfocused",
        rule_note,
    );
    drop(empty_global);

    let enabled_global = TestApp::new(
        "prereq-rule-border-effect-global",
        "[effects]\nborder = \"pulse\"\n\n[[window_rule]]\nmatch.app_id = \"off\"\nborder_effect = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"inherit\"\n",
        schema,
    );
    enabled_global.click_sidebar("Window Rules");

    enabled_global
        .find_rule("off")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&enabled_global, "window_rule[0].border_effect_unfocused");
    assert_row_notice_parts(
        &enabled_global,
        "window_rule[0].border_effect_unfocused",
        "Needs border effects on",
        rule_note,
    );
    assert_row_notice_omits(
        &enabled_global,
        "window_rule[0].border_effect_unfocused",
        global_note,
    );

    enabled_global
        .find_rule("inherit")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&enabled_global, "window_rule[1].border_effect_unfocused");
    assert_row_no_notice(&enabled_global, "window_rule[1].border_effect_unfocused");
}

#[test]
fn workspace_layout_inherits_the_output_mode() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "output.<name>.layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].output", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]},
            {"path": "workspace[].layout.master.position", "type": "enum", "values": ["left", "center", "right"], "default": "left"},
            {"path": "workspace[].layout.dwindle.preserve_split", "type": "bool", "default": false}
        ]
    }"#;
    let master_note = "Only used in the master layout.";
    let dwindle_note = "Only used in the dwindle layout.";
    let app = TestApp::new(
        "prereq-workspace-inherit",
        "[layout]\nmode = \"scrolling\"\n\n[output.DP-1.layout]\nmode = \"master\"\n\n[[workspace]]\nname = \"inherited\"\noutput = \"DP-1\"\n\n[[workspace]]\nname = \"explicit\"\noutput = \"DP-1\"\nlayout.mode = \"dwindle\"\n",
        schema,
    );
    app.click_sidebar("Workspace Rules");
    assert_eq!(app.ui.get_rules().row_count(), 2);

    app.find_rule("Workspace explicit")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_hidden(&app, "workspace[1].layout.master.position");
    assert_row_visible(&app, "workspace[1].layout.dwindle.preserve_split");
    assert!(!group_header_present(&app, "Master"));

    app.find_rule("Workspace inherited")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "workspace[0].layout.master.position");
    assert_row_visible(&app, "workspace[0].layout.dwindle.preserve_split");
    assert!(group_header_present(&app, "Master"));
    assert_row_notice_parts(
        &app,
        "workspace[0].layout.dwindle.preserve_split",
        "Needs dwindle layout",
        dwindle_note,
    );
    assert_row_notice_without_badge(&app, "workspace[0].layout.master.position", master_note);
}

#[test]
fn deleting_the_rule_that_forces_a_title_bar_hides_the_global_rows() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "appearance.title_bar.buttons", "type": "string_array", "default": []},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar", "type": "enum", "values": ["off", "forced"], "default": "off"}
        ]
    }"#;
    let note = "Only used when a title bar is enabled globally or by a window rule.";
    let app = TestApp::new(
        "prereq-title-bar-delete",
        "[appearance.title_bar]\nmode = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\ntitle_bar = \"forced\"\n",
        schema,
    );
    app.click_sidebar("Appearance");
    assert_row_visible(&app, "appearance.title_bar.height");
    assert_row_visible(&app, "appearance.title_bar.buttons");

    app.click_sidebar("Window Rules");
    app.find_button("Delete").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 0);

    app.click_sidebar("Appearance");
    assert_row_hidden(&app, "appearance.title_bar.height");
    assert_row_hidden(&app, "appearance.title_bar.buttons");

    app.find_button("Undo").invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&app, "appearance.title_bar.height");
    assert_row_visible(&app, "appearance.title_bar.buttons");
    assert_row_notice_without_badge(&app, "appearance.title_bar.height", note);
}

#[test]
fn cancelling_a_forced_title_bar_draft_hides_the_global_rows() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "appearance.title_bar.buttons", "type": "string_array", "default": []},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar", "type": "enum", "values": ["off", "forced"], "default": "off"}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-title-bar-draft-cancel",
        "[appearance.title_bar]\nmode = \"off\"\n",
        schema,
    );
    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);
    app.find_combobox("Title Bar")
        .invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        app.find_combobox("Title Bar").accessible_value().as_deref(),
        Some("forced")
    );

    app.click_sidebar("Appearance");
    assert_row_visible(&app, "appearance.title_bar.height");
    assert_row_visible(&app, "appearance.title_bar.buttons");

    app.click_sidebar("Window Rules");
    app.find_rule("Any window")
        .invoke_accessible_default_action();
    settle(250);
    app.find_button("Delete").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 0);

    app.click_sidebar("Appearance");
    assert_row_hidden(&app, "appearance.title_bar.height");
    assert_row_hidden(&app, "appearance.title_bar.buttons");
}

#[test]
fn pending_title_bar_off_overrides_a_saved_forced_rule() {
    let title_schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "appearance.title_bar.buttons", "type": "string_array", "default": []},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar", "type": "enum", "values": ["off", "forced"], "default": "off"}
        ]
    }"#;
    let title = TestApp::new(
        "prereq-title-bar-pending-off",
        "[appearance.title_bar]\nmode = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\ntitle_bar = \"forced\"\n",
        title_schema,
    );
    title.click_sidebar("Window Rules");
    title.find_rule("kitty").invoke_accessible_default_action();
    settle(250);
    title
        .find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        title
            .find_combobox("Title Bar")
            .accessible_value()
            .as_deref(),
        Some("forced")
    );
    title
        .find_combobox("Title Bar")
        .invoke_accessible_decrement_action();
    settle(250);
    assert_eq!(
        title
            .find_combobox("Title Bar")
            .accessible_value()
            .as_deref(),
        Some("off")
    );

    title.click_sidebar("Appearance");
    assert_row_hidden(&title, "appearance.title_bar.height");
    assert_row_hidden(&title, "appearance.title_bar.buttons");
    title.find_button("Undo").invoke_accessible_default_action();
    settle(250);
    assert_row_visible(&title, "appearance.title_bar.height");
    assert_row_visible(&title, "appearance.title_bar.buttons");
    drop(title);

    let shadow_schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.shadow.enabled", "type": "bool", "default": true},
            {"path": "appearance.shadow.softness", "type": "int", "min": 0, "max": 100, "default": 10},
            {"path": "appearance.shadow.offset_x", "type": "int", "min": -20, "max": 20, "default": 2},
            {"path": "appearance.shadow.offset_y", "type": "int", "min": -20, "max": 20, "default": 4},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].shadow", "type": "bool", "default": false}
        ]
    }"#;
    let shadow = TestApp::new(
        "prereq-shadow-pending-off",
        "[appearance.shadow]\nenabled = false\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\nshadow = true\n",
        shadow_schema,
    );
    shadow.click_sidebar("Window Rules");
    shadow.find_rule("kitty").invoke_accessible_default_action();
    settle(250);
    shadow
        .find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        shadow.find_switch("Shadow").accessible_checked(),
        Some(true)
    );
    shadow
        .find_switch("Shadow")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        shadow.find_switch("Shadow").accessible_checked(),
        Some(false)
    );

    shadow.click_sidebar("Appearance");
    for key in [
        "appearance.shadow.softness",
        "appearance.shadow.offset_x",
        "appearance.shadow.offset_y",
    ] {
        assert_row_hidden(&shadow, key);
    }
    shadow
        .find_button("Undo")
        .invoke_accessible_default_action();
    settle(250);
    for key in [
        "appearance.shadow.softness",
        "appearance.shadow.offset_x",
        "appearance.shadow.offset_y",
    ] {
        assert_row_visible(&shadow, key);
    }
}

#[test]
fn workspace_layout_falls_back_to_global_without_an_output() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]},
            {"path": "workspace[].layout.master.position", "type": "enum", "values": ["left", "center", "right"], "default": "left"},
            {"path": "workspace[].layout.dwindle.preserve_split", "type": "bool", "default": false}
        ]
    }"#;
    let master_note = "Only used in the master layout.";
    let dwindle_note = "Only used in the dwindle layout.";
    let app = TestApp::new(
        "prereq-workspace-global-fallback",
        "[layout]\nmode = \"dwindle\"\n\n[[workspace]]\nname = \"global\"\n",
        schema,
    );
    app.click_sidebar("Workspace Rules");
    assert_eq!(app.ui.get_rules().row_count(), 1);

    assert_row_visible(&app, "workspace[0].layout.dwindle.preserve_split");
    assert_row_notice_without_badge(
        &app,
        "workspace[0].layout.dwindle.preserve_split",
        dwindle_note,
    );
    assert_row_visible(&app, "workspace[0].layout.master.position");
    assert_row_notice_parts(
        &app,
        "workspace[0].layout.master.position",
        "Needs master layout",
        master_note,
    );
}

#[test]
fn output_without_its_own_mode_keeps_scrolling_extent_visible() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "output.<name>.layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]},
            {"path": "output.<name>.layout.scrolling.default_extent_fraction", "type": "float", "min": 0.1, "max": 4.0, "default": 0.5}
        ]
    }"#;
    let note = "Only used in the scrolling layout.";
    let app = TestApp::new(
        "prereq-output-inherit-mode",
        "[layout]\nmode = \"dwindle\"\n\n[output.DP-1]\nhdr = \"on\"\n\n[output.DP-2.layout]\nmode = \"dwindle\"\n\n[output.DP-3.layout]\nmode = \"scrolling\"\n",
        schema,
    );
    app.click_sidebar("Outputs");

    assert_row_visible(&app, "output.DP-1.layout.scrolling.default_extent_fraction");
    assert_row_notice_without_badge(
        &app,
        "output.DP-1.layout.scrolling.default_extent_fraction",
        note,
    );
    assert_row_hidden(&app, "output.DP-2.layout.scrolling.default_extent_fraction");
    assert_row_visible(&app, "output.DP-3.layout.scrolling.default_extent_fraction");
    assert_row_no_notice(&app, "output.DP-3.layout.scrolling.default_extent_fraction");
}

const DRAFT_POSITION_NOTE: &str =
    "Only applies to floating windows; enable Default floating for this rule.";

const DRAFT_POSITION_X: &str = "rule_draft::rule_add::window_rule::0::default_position.x";
const DRAFT_POSITION_Y: &str = "rule_draft::rule_add::window_rule::0::default_position.y";

fn add_window_rule_draft(app: &TestApp) {
    app.click_sidebar("Window Rules");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 1);
    assert_eq!(app.ui.get_rule_selected_title().as_str(), "Any window");
}

#[test]
fn new_rule_draft_position_fields_show_the_floating_notice() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.anchor", "type": "enum", "values": ["center", "top_left"], "default": "center"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000},
            {"path": "window_rule[].default_position.y", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new("prereq-draft-position", "# no rules\n", schema);
    set_window_size(&app, 1180, 780);
    add_window_rule_draft(&app);

    app.find_group_header("Default Position")
        .invoke_accessible_default_action();
    settle(250);
    // Set the lower row first: the notice line makes each row taller, so the
    // next row can move below the rule-editor viewport.
    commit_text_input(&app, "Y offset", "20");
    commit_text_input(&app, "X offset", "10");

    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_Y,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    assert_eq!(visible_row(&app, DRAFT_POSITION_X).value.as_str(), "10");
    assert_eq!(visible_row(&app, DRAFT_POSITION_Y).value.as_str(), "20");

    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        app.find_switch("Default Floating").accessible_checked(),
        Some(false)
    );
    app.find_switch("Default Floating")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        app.find_switch("Default Floating").accessible_checked(),
        Some(true)
    );
    assert_row_no_notice(&app, DRAFT_POSITION_X);
    assert_row_no_notice(&app, DRAFT_POSITION_Y);
    assert_eq!(visible_row(&app, DRAFT_POSITION_X).value.as_str(), "10");
    assert_eq!(visible_row(&app, DRAFT_POSITION_Y).value.as_str(), "20");

    app.find_switch("Default Floating")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        app.find_switch("Default Floating").accessible_checked(),
        Some(false)
    );
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_Y,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
}

#[test]
fn new_rule_draft_floating_size_fields_follow_the_same_notice() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_floating_size.width", "type": "float"}
        ]
    }"#;
    let key = "rule_draft::rule_add::window_rule::0::default_floating_size.width";
    let app = TestApp::new("prereq-draft-floating-size", "# no rules\n", schema);
    add_window_rule_draft(&app);

    app.find_group_header("Default Floating Size")
        .invoke_accessible_default_action();
    settle(250);
    commit_text_input(&app, "Width", "0.5");
    assert_row_notice_parts(&app, key, "Needs Default floating", DRAFT_POSITION_NOTE);
    assert!(visible_row(&app, key).editable);

    commit_text_input(&app, "Width", "");
    assert_row_visible(&app, key);
    assert_row_no_notice(&app, key);
}

#[test]
fn clearing_a_draft_position_field_removes_the_notice() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.anchor", "type": "enum", "values": ["center", "top_left"], "default": "center"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000},
            {"path": "window_rule[].default_position.y", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new("prereq-draft-position-clear", "# no rules\n", schema);
    set_window_size(&app, 1180, 780);
    add_window_rule_draft(&app);

    app.find_group_header("Default Position")
        .invoke_accessible_default_action();
    settle(250);
    commit_text_input(&app, "Y offset", "20");
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_Y,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    commit_text_input(&app, "X offset", "10");
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );

    commit_text_input(&app, "X offset", "");
    commit_text_input(&app, "Y offset", "");
    assert_row_visible(&app, DRAFT_POSITION_X);
    assert_row_visible(&app, DRAFT_POSITION_Y);
    assert_row_no_notice(&app, DRAFT_POSITION_X);
    assert_row_no_notice(&app, DRAFT_POSITION_Y);
}

#[test]
fn draft_rule_blur_rows_never_hide() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.blur.enabled", "type": "bool", "default": true},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].blur", "type": "bool", "default": false},
            {"path": "window_rule[].blur_popups", "type": "bool", "default": false},
            {"path": "window_rule[].blur_ignore_alpha", "type": "float", "min": 0.0, "max": 1.0, "default": 0.0}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-draft-blur",
        "[appearance.blur]\nenabled = false\n",
        schema,
    );
    add_window_rule_draft(&app);

    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(250);

    assert_row_visible(&app, "rule_draft::rule_add::window_rule::0::blur");
    assert_row_visible(&app, "rule_draft::rule_add::window_rule::0::blur_popups");
    assert_row_visible(
        &app,
        "rule_draft::rule_add::window_rule::0::blur_ignore_alpha",
    );
    assert_row_notice_parts(
        &app,
        "rule_draft::rule_add::window_rule::0::blur",
        "Needs blur",
        "Blur is disabled globally.",
    );
    assert_row_no_notice(&app, "rule_draft::rule_add::window_rule::0::blur_popups");
    assert_row_no_notice(
        &app,
        "rule_draft::rule_add::window_rule::0::blur_ignore_alpha",
    );
    assert_row_description_omits(
        &app,
        "rule_draft::rule_add::window_rule::0::blur_popups",
        "Only used while blur is enabled and not disabled for this rule.",
    );
    assert_row_description_omits(
        &app,
        "rule_draft::rule_add::window_rule::0::blur_ignore_alpha",
        "Only used while blur is enabled and not disabled for this rule.",
    );
}

#[test]
fn draft_pinned_or_scratchpad_suppresses_the_floating_notice() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_pinned", "type": "bool"},
            {"path": "window_rule[].default_scratchpad", "type": "string", "default": ""},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new("prereq-draft-pinned", "# no rules\n", schema);
    add_window_rule_draft(&app);
    ensure_group_expanded(&app, "Default Position");
    commit_text_input(&app, "X offset", "10");
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );

    ensure_group_expanded(&app, "Behavior");
    assert_eq!(
        app.find_switch("Default Pinned").accessible_checked(),
        Some(false)
    );
    app.find_switch("Default Pinned")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_no_notice(&app, DRAFT_POSITION_X);

    app.find_switch("Default Pinned")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );

    commit_text_input(&app, "Default Scratchpad", "notes");
    assert_row_no_notice(&app, DRAFT_POSITION_X);
    assert_eq!(visible_row(&app, DRAFT_POSITION_X).value.as_str(), "10");
}

#[test]
fn draft_explicit_tiling_and_cleared_fields_follow_floating_placement() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;

    let tiling = TestApp::new("prereq-draft-explicit-tiling", "# no rules\n", schema);
    add_window_rule_draft(&tiling);
    ensure_group_expanded(&tiling, "Behavior");
    tiling
        .find_switch("Default Floating")
        .invoke_accessible_default_action();
    settle(250);
    tiling
        .find_switch("Default Floating")
        .invoke_accessible_default_action();
    settle(250);
    assert_eq!(
        tiling.find_switch("Default Floating").accessible_checked(),
        Some(false)
    );
    assert_row_notice_parts(
        &tiling,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    drop(tiling);

    let cleared = TestApp::new("prereq-draft-cleared-position", "# no rules\n", schema);
    add_window_rule_draft(&cleared);
    ensure_group_expanded(&cleared, "Default Position");
    commit_text_input(&cleared, "X offset", "10");
    assert_row_notice_parts(
        &cleared,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    commit_text_input(&cleared, "X offset", "");
    assert_row_visible(&cleared, DRAFT_POSITION_X);
    assert_row_no_notice(&cleared, DRAFT_POSITION_X);
}

#[test]
fn second_rule_draft_owns_its_values_and_notice() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new("prereq-draft-sequence", "# no rules\n", schema);
    add_window_rule_draft(&app);
    ensure_group_expanded(&app, "Default Position");
    commit_text_input(&app, "X offset", "10");
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
    assert_eq!(visible_row(&app, DRAFT_POSITION_X).value.as_str(), "10");

    app.find_button("Delete").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 0);

    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    assert_eq!(app.ui.get_rules().row_count(), 1);
    assert!(row_by_key(&app, DRAFT_POSITION_X).is_none());
    ensure_group_expanded(&app, "Default Position");
    let second = "rule_draft::rule_add::window_rule::1::default_position.x";
    assert_row_visible(&app, second);
    commit_text_input(&app, "X offset", "20");
    assert_row_notice_parts(&app, second, "Needs Default floating", DRAFT_POSITION_NOTE);
    assert_eq!(visible_row(&app, second).value.as_str(), "20");
    assert!(row_by_key(&app, DRAFT_POSITION_X).is_none());
}

#[test]
fn saved_floating_rule_is_not_affected_by_a_pending_draft() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000},
            {"path": "window_rule[].default_position.y", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-draft-saved-rule",
        "[[window_rule]]\nmatch.app_id = \"saved\"\ndefault_floating = true\ndefault_position = { x = 1, y = 2 }\n",
        schema,
    );
    app.click_sidebar("Window Rules");
    app.find_rule("saved").invoke_accessible_default_action();
    settle(250);
    assert_row_no_notice(&app, "window_rule[0].default_position.x");

    app.find_button("Add").invoke_accessible_default_action();
    settle(250);
    ensure_group_expanded(&app, "Default Position");
    commit_text_input(&app, "X offset", "10");
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );

    app.find_rule("saved").invoke_accessible_default_action();
    settle(250);
    assert_row_no_notice(&app, "window_rule[0].default_position.x");
    app.find_rule("Any window")
        .invoke_accessible_default_action();
    settle(250);
    assert_row_notice_parts(
        &app,
        DRAFT_POSITION_X,
        "Needs Default floating",
        DRAFT_POSITION_NOTE,
    );
}

#[test]
fn draft_hide_only_rows_stay_visible() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar_buttons", "type": "string", "default": ""},
            {"path": "window_rule[].default_scrolling_column", "type": "string", "default": ""},
            {"path": "window_rule[].default_scrolling_column_order", "type": "string", "default": ""}
        ]
    }"#;
    let app = TestApp::new(
        "prereq-draft-hide-only",
        "[appearance.title_bar]\nmode = \"off\"\n",
        schema,
    );
    add_window_rule_draft(&app);

    assert_row_visible(
        &app,
        "rule_draft::rule_add::window_rule::0::title_bar_buttons",
    );
    assert_row_visible(
        &app,
        "rule_draft::rule_add::window_rule::0::default_scrolling_column_order",
    );
    assert_row_no_notice(
        &app,
        "rule_draft::rule_add::window_rule::0::title_bar_buttons",
    );
    assert_row_no_notice(
        &app,
        "rule_draft::rule_add::window_rule::0::default_scrolling_column_order",
    );
}

#[test]
fn prerequisite_badge_and_notice_line_render_for_a_configured_inactive_row() {
    let app = TestApp::new(
        "prereq-badge-configured",
        "[appearance.blur]\nenabled = false\nradius = 12\n",
        BLUR_SCHEMA,
    );
    app.click_sidebar("Appearance");

    let radius = visible_row(&app, "appearance.blur.radius");
    assert!(radius.editable, "a configured radius must stay editable");
    assert_row_notice_parts(&app, "appearance.blur.radius", "Needs blur", BLUR_NOTE);
    assert!(
        find_accessible_text(&app, "Needs blur").is_some(),
        "the badge text should be exposed to assistive technology"
    );
    assert_accessible_notice(&app, BLUR_NOTE);
    assert_row_description_omits(&app, "appearance.blur.radius", BLUR_NOTE);
    assert_eq!(
        radius.description.as_str(),
        "Blur radius in logical pixels."
    );
    assert_eq!(
        app.find_slider("Radius").accessible_value().as_deref(),
        Some("12")
    );
}

#[test]
fn prerequisite_badge_disappears_when_the_prerequisite_is_enabled() {
    let app = TestApp::new(
        "prereq-badge-enabled",
        "[appearance.blur]\nenabled = false\nradius = 12\n",
        BLUR_SCHEMA,
    );
    app.click_sidebar("Appearance");
    assert_row_notice_parts(&app, "appearance.blur.radius", "Needs blur", BLUR_NOTE);

    app.find_switch("Enabled")
        .invoke_accessible_default_action();
    settle(250);

    let radius = visible_row(&app, "appearance.blur.radius");
    assert_row_no_notice(&app, "appearance.blur.radius");
    assert_no_accessible_notice(&app, BLUR_NOTE);
    assert!(
        find_accessible_text(&app, "Needs blur").is_none(),
        "the badge should disappear with the prerequisite enabled"
    );
    assert_eq!(
        radius.description.as_str(),
        "Blur radius in logical pixels."
    );
    assert_eq!(
        app.find_slider("Radius").accessible_value().as_deref(),
        Some("12")
    );
}

#[test]
fn hidden_rows_have_no_badge_or_notice() {
    let app = TestApp::new(
        "prereq-badge-hidden",
        "[appearance.blur]\nenabled = false\n",
        BLUR_SCHEMA,
    );
    app.click_sidebar("Appearance");

    assert_row_hidden(&app, "appearance.blur.radius");
    assert_row_hidden(&app, "appearance.blur.passes");
    assert_no_accessible_notice(&app, BLUR_NOTE);
    assert!(
        find_accessible_text(&app, "Needs blur").is_none(),
        "hidden rows must not render a prerequisite badge"
    );
    assert_row_no_notice(&app, "appearance.blur.enabled");
}

#[test]
fn notice_line_wraps_at_the_minimum_window() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_position.x", "type": "int", "min": -100000, "max": 100000}
        ]
    }"#;
    let note = "Only applies to floating windows; enable Default floating for this rule.";
    let app = TestApp::new(
        "prereq-notice-wrap",
        "[[window_rule]]\nmatch.app_id = \"tiling\"\ndefault_position = { x = 10 }\n",
        schema,
    );
    set_window_size(&app, 920, 600);
    assert_eq!(logical_window_size(&app), (920.0, 600.0));
    app.click_sidebar("Window Rules");
    ensure_group_expanded(&app, "Default Position");

    assert_row_notice_parts(
        &app,
        "window_rule[0].default_position.x",
        "Needs Default floating",
        note,
    );
    let notice = find_accessible_text(&app, note).expect("notice line");
    let input = app.find_text_input("X offset");
    let row = setting_row_containing(&app, &input);
    let row_position = row.absolute_position();
    let row_size = row.size();
    assert!(
        row_position.x >= 0.0 && row_position.x + row_size.width <= 920.0,
        "notice row overflows the window horizontally: {}..{}",
        row_position.x,
        row_position.x + row_size.width
    );
    let notice_position = notice.absolute_position();
    let notice_size = notice.size();
    assert!(
        notice_position.x >= row_position.x - 1.0
            && notice_position.x + notice_size.width <= row_position.x + row_size.width + 1.0,
        "notice line overflows the row: {}..{} in {}..{}",
        notice_position.x,
        notice_position.x + notice_size.width,
        row_position.x,
        row_position.x + row_size.width
    );
    assert!(
        notice_size.height > 20.0,
        "the long notice should wrap at 920 px, height {}",
        notice_size.height
    );
    let input_position = input.absolute_position();
    assert!(
        input_position.x + input.size().width <= row_position.x + row_size.width + 1.0,
        "value control is clipped by the row"
    );
    let viewport = rule_editor_scroll(&app);
    let viewport_position = viewport.absolute_position();
    let viewport_size = viewport.size();
    assert!(
        row_position.y >= viewport_position.y - 1.0
            && row_position.y + row_size.height <= viewport_position.y + viewport_size.height + 1.0,
        "notice row falls outside the rule editor viewport: {}..{} in {}..{}",
        row_position.y,
        row_position.y + row_size.height,
        viewport_position.y,
        viewport_position.y + viewport_size.height
    );
}

#[test]
fn multi_prerequisite_badge_uses_plus_suffix() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "animation.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_in.enabled", "type": "bool", "default": true},
            {"path": "animation.windows_in.effect", "type": "string", "default": ""},
            {"path": "animation.windows_in.style", "type": "enum", "values": ["popin", "slide"], "default": "popin"}
        ]
    }"#;
    let note =
        "Only used while this transition is enabled. Only used when no transition effect is set.";
    let app = TestApp::new(
        "prereq-badge-plus",
        "[animation.windows_in]\nenabled = false\neffect = \"swirl\"\nstyle = \"slide\"\n",
        schema,
    );
    app.click_sidebar("Animation");
    ensure_group_expanded(&app, "Windows In");

    assert_row_visible(&app, "animation.windows_in.style");
    assert_row_notice_parts(
        &app,
        "animation.windows_in.style",
        "Needs this transition +1 more",
        note,
    );
    assert_accessible_notice(&app, note);
}

#[test]
fn prerequisite_badge_stays_inside_the_rule_pane_at_minimum_size() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].default_floating", "type": "bool"},
            {"path": "window_rule[].default_floating_size.width", "type": "float", "min": 0.1, "max": 1.0},
            {"path": "window_rule[].default_floating_size.height", "type": "float", "min": 0.1, "max": 1.0}
        ]
    }"#;
    let note = "Only applies to floating windows; enable Default floating for this rule.";
    let app = TestApp::new(
        "prereq-rule-badge-fit",
        "[[window_rule]]\nmatch.app_id = \"floating-size\"\ndefault_floating_size = { width = 0.5 }\n",
        schema,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Window Rules");
    ensure_group_expanded(&app, "Default Floating Size");

    let key = "window_rule[0].default_floating_size.width";
    assert_row_notice_parts(&app, key, "Needs Default floating", note);
    let row_item = visible_row(&app, key);
    assert_eq!(row_item.number_range.as_str(), "0.1–1");

    let row = setting_row_containing(&app, &app.find_slider("Width"));
    let row_position = row.absolute_position();
    let row_size = row.size();
    let notice_badge = row
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("Needs Default floating")
        .find_first()
        .expect("notice badge");
    let range_badge = row
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("0.1–1")
        .find_first()
        .expect("range badge");
    let label = row
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("Width")
        .find_first()
        .expect("row label");
    let slider = app.find_slider("Width");
    let notice = find_accessible_text(&app, note).expect("notice line");

    assert!(
        label.size().width > 0.0,
        "the row label must keep a non-zero width"
    );
    for (name, element) in [
        ("notice badge", notice_badge),
        ("range badge", range_badge),
        ("value control", slider),
        ("notice line", notice),
    ] {
        let position = element.absolute_position();
        let size = element.size();
        assert!(
            position.x >= row_position.x - 1.0
                && position.x + size.width <= row_position.x + row_size.width + 1.0,
            "{name} overflows the row horizontally: {}..{} in {}..{}",
            position.x,
            position.x + size.width,
            row_position.x,
            row_position.x + row_size.width
        );
    }
    assert!(
        row_position.x >= 0.0 && row_position.x + row_size.width <= 920.0,
        "the row overflows the minimum window: {}..{}",
        row_position.x,
        row_position.x + row_size.width
    );
    let panel = ElementHandle::find_by_element_id(&app.ui, "AppWindow::rule-editor-panel")
        .next()
        .expect("rule editor panel");
    let panel_position = panel.absolute_position();
    let panel_size = panel.size();
    assert!(
        row_position.x >= panel_position.x - 1.0
            && row_position.x + row_size.width <= panel_position.x + panel_size.width + 1.0,
        "the row overflows the rule editor card"
    );
    let viewport = rule_editor_scroll(&app);
    let viewport_position = viewport.absolute_position();
    let viewport_size = viewport.size();
    assert!(
        row_position.y >= viewport_position.y - 1.0
            && row_position.y + row_size.height <= viewport_position.y + viewport_size.height + 1.0,
        "the row falls outside the rule editor viewport"
    );
}

#[test]
fn informational_prerequisite_notices_have_no_badge() {
    let title_schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.title_bar.mode", "type": "enum", "values": ["off", "forced"], "default": "off"},
            {"path": "appearance.title_bar.height", "type": "int", "min": 0, "max": 100, "default": 30},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].title_bar", "type": "enum", "values": ["off", "forced"], "default": "off"}
        ]
    }"#;
    let title_note = "Only used when a title bar is enabled globally or by a window rule.";
    let title = TestApp::new(
        "prereq-info-title-bar",
        "[appearance.title_bar]\nmode = \"off\"\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\ntitle_bar = \"forced\"\n",
        title_schema,
    );
    title.click_sidebar("Appearance");
    assert_row_notice_without_badge(&title, "appearance.title_bar.height", title_note);
    assert_accessible_notice(&title, title_note);
    drop(title);

    let shadow_schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.shadow.enabled", "type": "bool", "default": true},
            {"path": "appearance.shadow.softness", "type": "int", "min": 0, "max": 100, "default": 10},
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].shadow", "type": "bool", "default": false}
        ]
    }"#;
    let shadow_note = "Only used while shadows are enabled globally or by a window rule.";
    let shadow = TestApp::new(
        "prereq-info-shadow",
        "[appearance.shadow]\nenabled = false\n\n[[window_rule]]\nmatch.app_id = \"kitty\"\nshadow = true\n",
        shadow_schema,
    );
    shadow.click_sidebar("Appearance");
    assert_row_notice_without_badge(&shadow, "appearance.shadow.softness", shadow_note);
    assert_accessible_notice(&shadow, shadow_note);
    drop(shadow);

    let workspace_schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "output.<name>.layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "workspace[].name", "type": "string", "default": ""},
            {"path": "workspace[].output", "type": "string", "default": ""},
            {"path": "workspace[].layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]},
            {"path": "workspace[].layout.master.position", "type": "enum", "values": ["left", "center", "right"], "default": "left"}
        ]
    }"#;
    let master_note = "Only used in the master layout.";
    let workspace = TestApp::new(
        "prereq-info-workspace",
        "[layout]\nmode = \"scrolling\"\n\n[output.DP-1.layout]\nmode = \"master\"\n\n[[workspace]]\nname = \"inherited\"\noutput = \"DP-1\"\n",
        workspace_schema,
    );
    workspace.click_sidebar("Workspace Rules");
    ensure_group_expanded(&workspace, "Master");
    assert_row_notice_without_badge(
        &workspace,
        "workspace[0].layout.master.position",
        master_note,
    );
    assert_accessible_notice(&workspace, master_note);
    drop(workspace);

    let output_schema = r#"{
        "version": "test",
        "options": [
            {"path": "layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"], "default": "scrolling"},
            {"path": "output.<name>.hdr", "type": "enum", "values": ["off", "on"], "default": "off"},
            {"path": "output.<name>.layout.mode", "type": "enum", "values": ["scrolling", "dwindle", "master", "stacking"]},
            {"path": "output.<name>.layout.scrolling.default_extent_fraction", "type": "float", "min": 0.1, "max": 4.0, "default": 0.5}
        ]
    }"#;
    let scrolling_note = "Only used in the scrolling layout.";
    let output = TestApp::new(
        "prereq-info-output",
        "[layout]\nmode = \"dwindle\"\n\n[output.DP-1]\nhdr = \"on\"\n",
        output_schema,
    );
    output.click_sidebar("Outputs");
    assert_row_notice_without_badge(
        &output,
        "output.DP-1.layout.scrolling.default_extent_fraction",
        scrolling_note,
    );
    assert_accessible_notice(&output, scrolling_note);
}

#[test]
fn dashboard_detail_rows_do_not_overlap_their_dividers() {
    // The system UI font is adopted unconditionally now, so pin the reported
    // monospaced family instead of inheriting whatever the test host uses.
    const FAMILY: &str = "Monospace";
    for (width, height) in [(1180u32, 780u32), (920, 600)] {
        let app = TestApp::new(
            "dashboard-detail-dividers",
            "[appearance]\ncorner_radius = 8\n",
            SCHEMA,
        );
        app.ui
            .global::<vespera::Theme>()
            .set_font_family(FAMILY.into());
        set_window_size(&app, width, height);
        app.click_sidebar("Dashboard");
        settle(300);

        // At 600 px the Updates card starts below the viewport, so gather the
        // upper cards first and the lower ones after scrolling.
        let mut bands = dashboard_detail_row_bands(&app);
        scroll_dashboard_to_inventory(&app);
        for band in dashboard_detail_row_bands(&app) {
            if !bands.iter().any(|known| known.label == band.label) {
                bands.push(band);
            }
        }

        for expected in [
            "Source", "Includes", "Pending", "Metadata", "Schema", "Live", "Latest",
        ] {
            assert!(
                bands.iter().any(|band| band.label == expected),
                "at {}x{}, {expected:?} must render a divider; measured {:?}",
                width,
                height,
                bands
                    .iter()
                    .map(|band| band.label.as_str())
                    .collect::<Vec<_>>()
            );
        }

        for band in &bands {
            for (kind, text) in [("label", band.label_text), ("value", band.value_text)] {
                let clear = band.divider.1 <= text.0 + 0.5 || band.divider.0 >= text.1 - 0.5;
                assert!(
                    clear,
                    "{} {kind} text in {:?} overlaps its divider at {}x{}: \
                     divider band {:.1}..{:.1}, text band {:.1}..{:.1}, row top {:.1}, \
                     divider offset {:.1}",
                    FAMILY,
                    band.label,
                    width,
                    height,
                    band.divider.0,
                    band.divider.1,
                    text.0,
                    text.1,
                    band.row_top,
                    band.divider.0 - band.row_top
                );
            }
        }
        drop(app);
    }
}

#[test]
fn config_inventory_marks_invalid_files() {
    let app = TestApp::with_files(
        "inventory-invalid",
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
        &[("broken.toml", "[[workspace]]\ninvalid = [\n")],
    );
    app.click_sidebar("Dashboard");

    let broken = app
        .ui
        .get_config_files()
        .iter()
        .find(|file| file.path.as_str() == "broken.toml")
        .expect("broken.toml in the inventory");
    assert_eq!(broken.status.as_str(), "Invalid");
    assert!(!broken.loadable);
    assert!(broken.summary.starts_with("Cannot load"));
}

// ---------------------------------------------------------------------------
// Number slider inline value editor
// ---------------------------------------------------------------------------

const SLIDER_VALUE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8},
        {"path": "appearance.font", "type": "string", "default": "Inter 10"}
    ]
}"#;

const SLIDER_RANGE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8},
        {"path": "appearance.test_float", "type": "float", "min": 0.1, "max": 4.0, "default": 1.0},
        {"path": "appearance.test_wide", "type": "int", "min": 0, "max": 10000, "default": 10}
    ]
}"#;

fn dispatch_enter(app: &TestApp) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\n".into() });
}

fn dispatch_tab(app: &TestApp) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "\t".into() });
}

fn dispatch_escape(app: &TestApp) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: "\u{1b}".into(),
        });
}

/// Double-clicks a slider's value box (two left clicks inside the backend's
/// click interval) and returns the editor it should have opened.
fn open_slider_value_editor(app: &TestApp, label: &str) -> ElementHandle {
    let value_box = app.find_button(&format!("Edit {label}"));
    value_box.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(50);
    value_box.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(250);
    app.find_text_input(&format!("Edit {label}"))
}

#[test]
fn slider_value_box_opens_editor_on_double_click() {
    let original = "# keep this comment\n[appearance]\nfont = \"Inter 10\"\ncorner_radius = 8\n";
    let app = TestApp::new("slider-value-double-click", original, SLIDER_VALUE_SCHEMA);
    app.click_sidebar("Appearance");
    settle(250);

    let value_box = app.find_button("Edit Corner Radius");
    let box_size = value_box.size();
    assert!(
        (box_size.width - 64.0).abs() <= 1.0,
        "value box width {} != 64",
        box_size.width
    );

    // A single click must not open the editor. Wait out the double-click
    // interval so the later pair is counted on its own.
    value_box.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(600);
    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "a single click must not open the value editor"
    );

    let editor = open_slider_value_editor(&app, "Corner Radius");
    assert_eq!(editor.accessible_value().as_deref(), Some("8"));
    assert_eq!(
        editor.accessible_description().as_deref(),
        Some("Allowed range 0–24")
    );

    editor.set_accessible_value("10");
    dispatch_enter(&app);
    settle(250);

    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "Enter should close the value editor"
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("10")
    );
    let value_box = app.find_button("Edit Corner Radius");
    assert!(
        value_box
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("10")
            .find_first()
            .is_some(),
        "the value box should display the committed value"
    );
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    let written = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        written.contains("# keep this comment"),
        "saving must preserve the unrelated comment: {written}"
    );
    let saved: toml::Value = toml::from_str(&written).unwrap();
    assert_eq!(
        saved["appearance"]["corner_radius"].as_integer(),
        Some(10),
        "the committed value must be written: {written}"
    );
    assert!(!app.ui.get_dirty());
}

#[test]
fn slider_value_editor_accessible_action_opens_and_commits() {
    let app = TestApp::new(
        "slider-value-accessible",
        "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        SLIDER_VALUE_SCHEMA,
    );
    app.click_sidebar("Appearance");
    settle(250);

    app.find_button("Edit Corner Radius")
        .invoke_accessible_default_action();
    settle(250);

    let editor = app.find_text_input("Edit Corner Radius");
    assert_eq!(editor.accessible_value().as_deref(), Some("8"));
    editor.set_accessible_value("12");
    dispatch_enter(&app);
    settle(250);

    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("12")
    );
    assert!(app.ui.get_dirty());
    assert!(app.find_text_input_opt("Edit Corner Radius").is_none());
}

#[test]
fn slider_value_editor_cancels_on_escape() {
    let original = "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n";
    let app = TestApp::new("slider-value-escape", original, SLIDER_VALUE_SCHEMA);
    app.click_sidebar("Appearance");
    settle(250);

    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("99");
    dispatch_escape(&app);
    settle(250);

    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "Escape must close the editor and leave no focused text input"
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("8"),
        "Escape must not commit the typed value"
    );
    assert!(!app.ui.get_dirty(), "Escape must not dirty the app");
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        original,
        "Escape must not write the config"
    );
}

#[test]
fn slider_value_editor_commits_on_focus_loss() {
    let app = TestApp::new(
        "slider-value-focus-loss",
        "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        SLIDER_VALUE_SCHEMA,
    );
    app.click_sidebar("Appearance");
    settle(250);

    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("10");

    // Clicking another text input takes focus, which commits the editor once.
    app.find_text_input("Font")
        .mock_single_click(slint::platform::PointerEventButton::Left);
    settle(250);

    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "focus loss should close the value editor"
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("10"),
        "focus loss should commit the typed value exactly once"
    );
    assert!(app.ui.get_dirty());
    let commits = app
        .preview_calls()
        .lines()
        .filter(|line| line.contains("appearance.corner_radius"))
        .count();
    assert_eq!(
        commits,
        1,
        "focus loss must commit once, not twice: {}",
        app.preview_calls()
    );
}

#[test]
fn slider_value_editor_clamps_out_of_range_and_reports_invalid_text() {
    let app = TestApp::new(
        "slider-value-clamp-invalid",
        "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        SLIDER_VALUE_SCHEMA,
    );
    app.click_sidebar("Appearance");
    settle(250);

    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("9999");
    dispatch_enter(&app);
    settle(250);
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("24"),
        "an out-of-range value must clamp to the maximum"
    );
    assert!(app.ui.get_dirty());
    assert!(
        app.ui.get_error_message().is_empty(),
        "clamping is not an error: {}",
        app.ui.get_error_message()
    );

    let editor = open_slider_value_editor(&app, "Corner Radius");
    assert_eq!(
        editor.accessible_value().as_deref(),
        Some("24"),
        "reopening the editor must show the clamped pending value"
    );
    editor.set_accessible_value("abc");
    dispatch_enter(&app);
    settle(250);

    assert!(
        app.ui.get_error_message().contains("is not a number"),
        "invalid text should report a parse error: {:?}",
        app.ui.get_error_message()
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("24"),
        "invalid text must not replace the pending value"
    );
    let parse_error = app.ui.get_error_message();
    assert!(app.find_text_input_opt("Edit Corner Radius").is_none());

    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("");
    dispatch_enter(&app);
    settle(250);
    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "an empty value should close the editor"
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("24"),
        "an empty value must not change the pending value"
    );
    assert_eq!(
        app.ui.get_error_message(),
        parse_error,
        "an empty value must not attempt another commit"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved["appearance"]["corner_radius"].as_integer(),
        Some(24),
        "only the clamped value may be written"
    );
}

#[test]
fn slider_range_badge_shows_formatted_bounds() {
    let app = TestApp::new(
        "slider-range-badges",
        "[appearance]\ncorner_radius = 8\ntest_float = 1.0\ntest_wide = 10\n",
        SLIDER_RANGE_SCHEMA,
    );
    app.click_sidebar("Appearance");
    settle(250);

    let int_row = setting_row_containing(&app, &app.find_slider("Corner Radius"));
    assert!(
        int_row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("0–24")
            .find_first()
            .is_some(),
        "the int slider row should show its 0–24 range badge"
    );

    let float_row = setting_row_containing(&app, &app.find_slider("Test Float"));
    assert!(
        float_row
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("0.1–4")
            .find_first()
            .is_some(),
        "the float slider row should show its 0.1–4 range badge"
    );
    assert!(app.find_button_opt("Edit Test Float").is_some());

    let wide_input = app.find_text_input("Test Wide");
    let wide_row = setting_row_containing(&app, &wide_input);
    let wide_texts: Vec<String> = wide_row
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .find_all()
        .iter()
        .filter_map(|element| element.accessible_label().map(|label| label.to_string()))
        .collect();
    assert!(
        !wide_texts.iter().any(|label| label.contains('–')),
        "a 0–10000 row has no slider and must not show a range badge: {wide_texts:?}"
    );
    assert!(
        find_slider_opt(&app, "Test Wide").is_none(),
        "a span wider than 500 must not use a slider"
    );
    assert!(app.find_button_opt("Edit Test Wide").is_none());
}

#[test]
fn workspace_model_count_has_no_value_box_or_range_badge() {
    let app = TestApp::new(
        "slider-workspace-model",
        "[output.DP-1]\nhdr = \"on\"\n",
        OUTPUT_WORKSPACES_SCHEMA,
    );
    open_outputs_page(&app);
    step_workspace_model(&app, 1);
    settle(250);
    assert_eq!(workspace_model_label(&app), "Fixed count");

    let row = setting_row_containing(&app, &app.find_combobox("Workspace model"));
    assert!(
        row.query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("1–64")
            .find_first()
            .is_none(),
        "the workspace-model row must not show its slider bounds as a range badge"
    );
    assert!(
        app.find_button_opt("Edit Workspace count").is_none(),
        "the workspace-model count slider must not show a value box"
    );
    assert!(
        app.find_text_input_opt("Edit Workspace count").is_none(),
        "the workspace-model count must not open an inline value editor"
    );

    let slider = app.find_slider("Workspace count");
    assert_eq!(slider.accessible_value().as_deref(), Some("1"));
    slider.invoke_accessible_increment_action();
    settle(250);
    assert_eq!(
        app.find_slider("Workspace count")
            .accessible_value()
            .as_deref(),
        Some("2"),
        "the count slider must keep working without a value box"
    );
}

#[test]
fn slider_value_box_stays_inside_the_row_at_the_minimum_window() {
    let app = TestApp::new(
        "slider-value-geometry",
        "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        SLIDER_VALUE_SCHEMA,
    );
    set_window_size(&app, 920, 600);
    app.click_sidebar("Appearance");
    settle(250);

    let value_box = app.find_button("Edit Corner Radius");
    let position = value_box.absolute_position();
    assert!(
        (value_box.size().width - 64.0).abs() <= 1.0,
        "value box width {} != 64 at 920x600",
        value_box.size().width
    );
    assert!(
        position.x + value_box.size().width <= 920.0,
        "value box right edge {} exceeds the window",
        position.x + value_box.size().width
    );

    let row = setting_row_containing(&app, &app.find_slider("Corner Radius"));
    let clean_height = row.size().height;
    open_slider_value_editor(&app, "Corner Radius");
    let open_row = setting_row_containing(&app, &app.find_slider("Corner Radius"));
    assert!(
        (open_row.size().height - clean_height).abs() <= 1.0,
        "opening the editor changed the row height from {clean_height} to {}",
        open_row.size().height
    );
    dispatch_escape(&app);
    settle(250);

    // The dirty row adds a Preview badge and a Reset control next to the box.
    app.find_slider("Corner Radius")
        .invoke_accessible_increment_action();
    settle(250);
    assert!(app.find_button_opt("Reset Corner Radius").is_some());

    let dirty_box = app.find_button("Edit Corner Radius");
    let dirty_position = dirty_box.absolute_position();
    assert!(
        (dirty_box.size().width - 64.0).abs() <= 1.0,
        "dirty value box width {} != 64",
        dirty_box.size().width
    );
    assert!(
        dirty_position.x + dirty_box.size().width <= 920.0,
        "dirty value box right edge {} exceeds the window",
        dirty_position.x + dirty_box.size().width
    );
    let dirty_row = setting_row_containing(&app, &app.find_slider("Corner Radius"));
    let dirty_height = dirty_row.size().height;
    open_slider_value_editor(&app, "Corner Radius");
    let dirty_open_row = setting_row_containing(&app, &app.find_slider("Corner Radius"));
    assert!(
        (dirty_open_row.size().height - dirty_height).abs() <= 1.0,
        "opening the editor changed the dirty row height from {dirty_height} to {}",
        dirty_open_row.size().height
    );
}

#[test]
fn slider_value_editor_closes_when_the_value_changes_externally() {
    let app = TestApp::new(
        "slider-value-external",
        "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n",
        SLIDER_VALUE_SCHEMA,
    );
    app.click_sidebar("Appearance");
    settle(250);

    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("42");

    // Stepping the slider from outside the editor changes the same key.
    app.find_slider("Corner Radius")
        .invoke_accessible_increment_action();
    settle(250);

    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "an external value change must close the stale editor"
    );
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("9"),
        "the external value must win over the stale draft"
    );
    let value_box = app.find_button("Edit Corner Radius");
    assert!(
        value_box
            .query_descendants()
            .match_accessible_role(AccessibleRole::Text)
            .match_accessible_label("9")
            .find_first()
            .is_some(),
        "the value box should show the external value, not the stale draft"
    );
    assert!(app.ui.get_dirty());

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved["appearance"]["corner_radius"].as_integer(),
        Some(9),
        "the discarded draft must not be written"
    );
}

const FLOAT_OR_TABLE_SCHEMA: &str = r#"{
    "version": "test",
    "options": [
        {"path": "input.touchpad.scroll_factor", "type": "float_or_table", "min": 0.1, "max": 10.0}
    ]
}"#;

fn setting_row_for_key(app: &TestApp, key: &str) -> vespera::RowItem {
    for group in app.ui.get_groups().iter() {
        for row in group.rows.iter() {
            if row.key.as_str() == key {
                return row;
            }
        }
    }
    panic!("{key} row not found");
}

fn accessible_texts(element: &ElementHandle) -> Vec<String> {
    element
        .query_descendants()
        .match_accessible_role(AccessibleRole::Text)
        .find_all()
        .iter()
        .filter_map(|child| child.accessible_label().map(|label| label.to_string()))
        .collect()
}

#[test]
fn float_or_table_scalar_shows_range_badge_and_commits() {
    let app = TestApp::new(
        "slider-float-or-table-scalar",
        "[input.touchpad]\nscroll_factor = 1.5\n",
        FLOAT_OR_TABLE_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Input");
    settle(500);

    let row = setting_row_for_key(&app, "input.touchpad.scroll_factor");
    assert_eq!(row.kind.as_str(), "number");
    assert!(row.use_slider);
    assert!(row.editable);

    let label = find_accessible_text(&app, "Scroll factor").expect("Scroll factor label");
    let setting = setting_row_containing(&app, &label);
    assert!(
        accessible_texts(&setting)
            .iter()
            .any(|text| text == "0.1–10"),
        "the scalar float_or_table row should show its 0.1–10 range badge: {:?}",
        accessible_texts(&setting)
    );
    let value_box = app.find_button("Edit Scroll factor");
    assert!(
        (value_box.size().width - 64.0).abs() <= 1.0,
        "the scalar float_or_table row should have a 64 px value box"
    );

    let editor = open_slider_value_editor(&app, "Scroll factor");
    assert_eq!(editor.accessible_value().as_deref(), Some("1.5"));
    assert_eq!(
        editor.accessible_description().as_deref(),
        Some("Allowed range 0.1–10")
    );
    editor.set_accessible_value("2.5");
    dispatch_enter(&app);
    settle(250);

    assert!(app.ui.get_dirty());
    assert_eq!(
        app.find_slider("Scroll factor")
            .accessible_value()
            .as_deref(),
        Some("2.5")
    );
    let pending = setting_row_for_key(&app, "input.touchpad.scroll_factor");
    assert_eq!(pending.kind.as_str(), "number");
    assert_eq!(pending.text_value.as_str(), "2.5");

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let written = &saved["input"]["touchpad"]["scroll_factor"];
    assert_eq!(written.as_float(), Some(2.5));
    assert!(
        !written.is_table(),
        "the scalar must stay a number: {written}"
    );
}

#[test]
fn float_or_table_table_value_has_no_range_badge_or_value_box() {
    let app = TestApp::new(
        "slider-float-or-table-table",
        "[input.touchpad.scroll_factor]\nhorizontal = 1.5\nvertical = 2.0\n",
        FLOAT_OR_TABLE_SCHEMA,
    );
    app.ui
        .window()
        .set_size(slint::PhysicalSize::new(1400, 900));
    app.click_sidebar("Input");
    settle(500);

    let row = setting_row_for_key(&app, "input.touchpad.scroll_factor");
    assert_eq!(row.kind.as_str(), "text");
    assert!(!row.editable);

    let label = find_accessible_text(&app, "Scroll factor").expect("Scroll factor label");
    let setting = setting_row_containing(&app, &label);
    assert!(
        !accessible_texts(&setting)
            .iter()
            .any(|text| text.contains('–')),
        "a table-valued float_or_table row must not show a range badge: {:?}",
        accessible_texts(&setting)
    );
    assert!(
        app.find_button_opt("Edit Scroll factor").is_none(),
        "a table-valued float_or_table row must not show a value box"
    );
    assert!(
        app.find_text_input_opt("Edit Scroll factor").is_none(),
        "a table-valued float_or_table row must not open a value editor"
    );
    assert!(
        find_slider_opt(&app, "Scroll factor").is_none(),
        "a table-valued float_or_table row must not use a slider"
    );
}

#[test]
fn slider_value_editor_unchanged_commit_is_a_noop() {
    let original = "[appearance]\ncorner_radius = 8\nfont = \"Inter 10\"\n";
    let app = TestApp::new("slider-value-noop-commit", original, SLIDER_VALUE_SCHEMA);
    app.click_sidebar("Appearance");
    settle(250);

    open_slider_value_editor(&app, "Corner Radius");
    dispatch_enter(&app);
    settle(250);

    assert!(app.find_text_input_opt("Edit Corner Radius").is_none());
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("8")
    );
    assert!(!app.ui.get_dirty());
    assert!(app.ui.get_error_message().is_empty());
    assert!(app.preview_calls().is_empty());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);

    // Clearing the field and committing is also a no-op.
    let editor = open_slider_value_editor(&app, "Corner Radius");
    editor.set_accessible_value("");
    dispatch_enter(&app);
    settle(250);

    assert!(app.find_text_input_opt("Edit Corner Radius").is_none());
    assert_eq!(
        app.find_slider("Corner Radius")
            .accessible_value()
            .as_deref(),
        Some("8")
    );
    assert!(!app.ui.get_dirty());
    assert!(app.ui.get_error_message().is_empty());
    assert!(app.preview_calls().is_empty());
    assert_eq!(std::fs::read_to_string(&app.config).unwrap(), original);
}

#[test]
fn read_only_number_row_hides_range_badge_and_value_box() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.corner_radius", "type": "int", "min": 0, "max": 24, "default": 8}
        ]
    }"#;
    let app = TestApp::new_outside_home(
        "slider-read-only",
        "[appearance]\ncorner_radius = 8\n",
        schema,
    );
    assert!(!app.ui.get_editing_enabled());
    app.click_sidebar("Appearance");
    settle(500);

    let row = setting_row_for_key(&app, "appearance.corner_radius");
    assert!(!row.editable);
    assert_eq!(row.number_range.as_str(), "0–24");

    let label = find_accessible_text(&app, "Corner Radius").expect("Corner Radius label");
    let setting = setting_row_containing(&app, &label);
    let texts = accessible_texts(&setting);
    assert!(
        !texts.iter().any(|text| text == "0–24"),
        "a read-only row must hide the range badge: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "8"),
        "a read-only row must still show its value: {texts:?}"
    );
    assert!(
        app.find_button_opt("Edit Corner Radius").is_none(),
        "a read-only row must not show the value box"
    );
    assert!(
        app.find_text_input_opt("Edit Corner Radius").is_none(),
        "a read-only row must not open a value editor"
    );
    assert!(
        find_slider_opt(&app, "Corner Radius").is_none(),
        "a read-only row renders a value chip, not a slider"
    );
}

#[test]
fn rule_number_slider_value_box_stays_inside_the_editor_at_minimum_window() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "window_rule[].match.app_id", "type": "string", "default": ""},
            {"path": "window_rule[].opacity", "type": "float", "min": 0.0, "max": 1.0, "default": 1.0}
        ]
    }"#;
    let app = TestApp::new(
        "rule-slider-minimum",
        "[[window_rule]]\nmatch.app_id = \"^kitty$\"\nopacity = 0.5\n",
        schema,
    );
    set_window_size(&app, 920, 600);
    assert_eq!(logical_window_size(&app), (920.0, 600.0));
    app.click_sidebar("Window Rules");
    settle(500);

    app.find_rule("^kitty$").invoke_accessible_default_action();
    settle(300);
    app.find_group_header("Behavior")
        .invoke_accessible_default_action();
    settle(400);

    let scroll = ElementHandle::find_by_element_id(&app.ui, "AppWindow::rule_scroll")
        .next()
        .expect("rule editor scroll view");
    let scroll_position = scroll.absolute_position();
    let scroll_size = scroll.size();
    let scroll_right = scroll_position.x + scroll_size.width;
    let scroll_bottom = scroll_position.y + scroll_size.height;

    let slider = app.find_slider("Opacity");
    let value_box = app.find_button("Edit Opacity");
    let slider_position = slider.absolute_position();
    let slider_size = slider.size();
    let box_position = value_box.absolute_position();
    let box_size = value_box.size();

    assert!(
        (box_size.width - 64.0).abs() <= 1.0,
        "rule value box width {} != 64",
        box_size.width
    );
    assert!(
        slider_position.x >= scroll_position.x - 0.5,
        "the opacity slider starts at {} before the viewport {}",
        slider_position.x,
        scroll_position.x
    );
    assert!(
        slider_position.x + slider_size.width <= scroll_right + 0.5,
        "the opacity slider cluster overflows the viewport: right {} > {}",
        slider_position.x + slider_size.width,
        scroll_right
    );
    assert!(
        box_position.x >= scroll_position.x - 0.5,
        "the opacity value box starts at {} before the viewport {}",
        box_position.x,
        scroll_position.x
    );
    assert!(
        box_position.x + box_size.width <= scroll_right + 0.5,
        "the opacity value box overflows the viewport: right {} > {}",
        box_position.x + box_size.width,
        scroll_right
    );
    assert!(
        box_position.x + box_size.width <= 920.0,
        "the opacity value box overflows the window: right {}",
        box_position.x + box_size.width
    );
    assert!(
        slider_position.y >= scroll_position.y - 0.5
            && slider_position.y + slider_size.height <= scroll_bottom + 0.5,
        "the opacity slider is vertically clipped by the viewport: {}..{} outside {}..{}",
        slider_position.y,
        slider_position.y + slider_size.height,
        scroll_position.y,
        scroll_bottom
    );
}

#[test]
fn range_badge_uses_corrected_bounds_for_inverted_schema() {
    let schema = r#"{
        "version": "test",
        "options": [
            {"path": "appearance.test_minmax", "type": "int", "min": 10, "max": 5, "default": 10}
        ]
    }"#;
    let app = TestApp::new(
        "slider-inverted-bounds",
        "[appearance]\ntest_minmax = 10\n",
        schema,
    );
    app.click_sidebar("Appearance");
    settle(250);

    let slider = app.find_slider("Test Minmax");
    assert_eq!(
        slider.accessible_value_minimum(),
        Some(10.0),
        "the corrected slider must start at the schema minimum"
    );
    assert_eq!(
        slider.accessible_value_maximum(),
        Some(11.0),
        "an inverted schema maximum must render as minimum + 1"
    );

    let label = find_accessible_text(&app, "Test Minmax").expect("Test Minmax label");
    let setting = setting_row_containing(&app, &label);
    let texts = accessible_texts(&setting);
    assert!(
        texts.iter().any(|text| text == "10–11"),
        "the badge must format the corrected bounds, not 10–5: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "10–5"),
        "the raw inverted bounds must not leak into the badge: {texts:?}"
    );

    app.find_button("Edit Test Minmax")
        .invoke_accessible_default_action();
    settle(250);
    let editor = app.find_text_input("Edit Test Minmax");
    assert_eq!(editor.accessible_value().as_deref(), Some("10"));
    editor.set_accessible_value("20");
    dispatch_enter(&app);
    settle(250);

    assert!(
        app.find_text_input_opt("Edit Test Minmax").is_none(),
        "Enter should close the value editor"
    );
    let pending = setting_row_for_key(&app, "appearance.test_minmax");
    assert_eq!(
        pending.text_value.as_str(),
        "11",
        "a value above the corrected maximum must clamp to 11, not the raw max of 5"
    );
    assert_eq!(pending.value.as_str(), "11");
    assert_eq!(
        app.find_slider("Test Minmax").accessible_value().as_deref(),
        Some("11"),
        "the slider must agree with the clamped pending value"
    );
    let label = find_accessible_text(&app, "Test Minmax").expect("Test Minmax label");
    let setting = setting_row_containing(&app, &label);
    assert!(
        accessible_texts(&setting)
            .iter()
            .any(|text| text == "10–11"),
        "the badge must keep the corrected bounds after the edit"
    );
    assert!(app.ui.get_dirty());
    assert!(
        app.ui.get_error_message().is_empty(),
        "clamping is not an error: {}",
        app.ui.get_error_message()
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved["appearance"]["test_minmax"].as_integer(),
        Some(11),
        "Save must write the corrected maximum, never the raw 5"
    );
}

/// The `$XDG_STATE_HOME/vespera` directory the app creates for journals and backups.
fn vespera_state_dir(app: &TestApp) -> std::path::PathBuf {
    app.state_root().join("vespera")
}

fn preview_journal_path(app: &TestApp) -> std::path::PathBuf {
    vespera_state_dir(app).join("preview-journal.json")
}

fn file_mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// Every regular file below `$XDG_STATE_HOME/vespera/backups`.
fn backup_files(app: &TestApp) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let Ok(directories) = std::fs::read_dir(vespera_state_dir(app).join("backups")) else {
        return files;
    };
    for directory in directories.filter_map(Result::ok) {
        let Ok(entries) = std::fs::read_dir(directory.path()) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if entry.path().is_file() {
                files.push(entry.path());
            }
        }
    }
    files
}

#[test]
fn failed_preview_restore_keeps_the_journal_on_discard() {
    let app = TestApp::new(
        "discard-restore-failure",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    // A prior override makes the restore use `config set`, so a failing fake
    // cannot be mistaken for the benign "no override to unset" case.
    app.install_override_fake("false", false);
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_dirty());

    let journal = preview_journal_path(&app);
    assert!(journal.exists(), "the preview must write the journal");
    assert!(
        std::fs::read_to_string(&journal)
            .unwrap()
            .contains("appearance.rounded_corners"),
        "the journal must record the previewed key"
    );

    app.install_override_fake("false", true);
    app.find_button("Discard")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        !app.ui.get_dirty(),
        "discard clears the pending edit even when the restore fails"
    );
    let error = app.ui.get_error_message();
    assert!(
        error.contains("recovery journal"),
        "the error must name the recovery journal: {error:?}"
    );
    assert!(
        journal.exists(),
        "a failed restore must keep the journal for the next start"
    );
    let journal_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&journal).unwrap()).unwrap();
    assert!(
        journal_json.get("appearance.rounded_corners").is_some(),
        "the preview override must not be silently dropped: {journal_json}"
    );
    assert_eq!(file_mode(&journal), 0o600, "the journal must stay private");
}

#[test]
fn failed_preview_restore_does_not_trap_the_user_on_close() {
    let app = TestApp::new(
        "close-restore-failure",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    app.install_override_fake("false", false);
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);

    let journal = preview_journal_path(&app);
    assert!(journal.exists(), "the preview must write the journal");

    app.install_override_fake("false", true);
    app.find_button("Discard")
        .invoke_accessible_default_action();
    settle(250);
    assert!(
        !app.ui.get_dirty(),
        "a failed discard still clears the pending edit"
    );
    assert!(journal.exists(), "the failed restore must keep the journal");

    app.ui.show().unwrap();
    assert!(
        app.ui.window().is_visible(),
        "the window must be visible before the close request"
    );
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    settle(100);

    assert!(
        !app.ui.window().is_visible(),
        "a failed restore must not trap the user in the window"
    );
    assert!(
        journal.exists(),
        "the close must leave the recovery journal for the next start"
    );
}

#[test]
fn journal_recovery_restores_a_failed_preview_on_the_next_start() {
    // `with_persisted_ignores` keeps the state root between two apps of the
    // same name, so the second construction exercises the real startup
    // recovery path against the journal the first app left behind.
    let first = TestApp::with_persisted_ignores(
        "journal-recovery",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
        &[],
    );
    first.install_override_fake("false", false);
    first.click_sidebar("Appearance");
    first
        .find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);
    let journal = preview_journal_path(&first);
    assert!(journal.exists(), "the preview must leave a journal");
    assert!(
        std::fs::read_to_string(&journal)
            .unwrap()
            .contains("appearance.rounded_corners")
    );
    drop(first);

    let second = TestApp::with_persisted_ignores(
        "journal-recovery",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
        &[],
    );
    assert!(
        second
            .preview_calls()
            .contains("set appearance.rounded_corners false"),
        "startup recovery must restore the captured override: {}",
        second.preview_calls()
    );
    assert!(
        second
            .ui
            .get_status_left()
            .starts_with("Recovered 1 preview override"),
        "startup must report the recovery: {:?}",
        second.ui.get_status_left()
    );
    assert!(
        !preview_journal_path(&second).exists(),
        "a successful recovery must clear the journal"
    );
}

#[test]
fn restart_required_key_stays_pending_without_a_preview() {
    let app = TestApp::new(
        "restart-pending",
        "[general]\nautostart = [\"kitty\"]\n",
        SCHEMA,
    );
    app.click_sidebar("General");

    app.type_into("New list item", "steam");
    app.find_button("Add").invoke_accessible_default_action();
    settle(250);

    assert!(app.ui.get_dirty(), "the change must stay pending");
    assert!(
        app.ui.get_restart_needed(),
        "general.autostart must raise the restart badge"
    );
    assert!(
        !app.preview_calls().contains("general.autostart"),
        "a restart-required key must never reach config set/unset: {}",
        app.preview_calls()
    );
    assert_eq!(
        app.find_text_input("List item 2")
            .accessible_value()
            .as_deref(),
        Some("steam"),
        "the pending value must stay in the list"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(!app.ui.get_dirty());
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    let items = saved
        .get("general")
        .and_then(|table| table.get("autostart"))
        .and_then(toml::Value::as_array)
        .unwrap();
    assert_eq!(
        items,
        &[
            toml::Value::String("kitty".into()),
            toml::Value::String("steam".into())
        ],
        "Save must write the pending restart-required value"
    );
}

#[test]
fn save_aborts_when_the_backup_directory_cannot_be_created() {
    let app = TestApp::new(
        "save-backup-failure",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    let original = std::fs::read_to_string(&app.config).unwrap();
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_dirty());

    let state = vespera_state_dir(&app);
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("backups"), b"not a directory").unwrap();

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    let error = app.ui.get_error_message();
    assert!(
        error.contains("Could not create a backup directory"),
        "the backup failure must be surfaced: {error:?}"
    );
    assert!(
        error.contains("no files were written"),
        "the error must say the config was untouched: {error:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        original,
        "a backup failure must leave the config byte-identical"
    );
    assert!(
        app.ui.get_dirty(),
        "a failed save must keep the pending edit"
    );
    assert!(
        !state.join("save-transaction.json").exists(),
        "the save must abort before recording the transaction marker"
    );
}

#[test]
fn include_only_save_rolls_back_on_validation_failure() {
    let app = TestApp::with_files(
        "include-validation",
        "[include]\nfiles = [\"appearance.toml\"]\n",
        SCHEMA,
        &[("appearance.toml", "[appearance]\nrounded_corners = false\n")],
    );
    let main_before = std::fs::read_to_string(&app.config).unwrap();
    let include = app.fixture_dir().join("appearance.toml");
    let include_before = std::fs::read_to_string(&include).unwrap();

    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);
    assert!(app.ui.get_dirty());

    std::fs::write(
        app.fixture_dir().join("validate.json"),
        r#"{"valid":false,"diagnostics":[{"severity":"error","message":"included key rejected","file":null,"line":null,"column":null}]}"#,
    )
    .unwrap();

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        app.ui.get_error_message().contains("included key rejected"),
        "the validator message must be surfaced: {:?}",
        app.ui.get_error_message()
    );
    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        main_before,
        "the main config must be untouched by an include-only save"
    );
    assert_eq!(
        std::fs::read_to_string(&include).unwrap(),
        include_before,
        "the include must be rolled back byte-for-byte"
    );
    assert!(
        !vespera_state_dir(&app)
            .join("save-transaction.json")
            .exists(),
        "a successful rollback must clear the transaction marker"
    );
    assert!(
        app.ui.get_dirty(),
        "a failed save must keep the pending edit"
    );
}

#[test]
fn keybind_edits_preserve_scalar_and_inline_table_comments() {
    let app = TestApp::new(
        "keybind-inline-comments",
        "[general]\nmod_key = \"Super\"\n\n[keybinds]\n\"Super+K\" = \"spawn kitty\" # scalar comment\n\"Super+T\" = { action = \"spawn foot\", repeat = false } # inline comment\n",
        KEYBIND_DETAIL_SCHEMA,
    );
    set_window_size(&app, 1400, 900);
    app.click_sidebar("Keybinds");

    open_keybind(&app, "Super+K");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("spawn <cmd...>");
    app.type_into("Cmd (required)", "vim");
    app.find_button("Update binding")
        .invoke_accessible_default_action();
    settle(250);

    back_to_keybinds(&app);
    open_keybind(&app, "Super+T");
    app.find_button("Change action")
        .invoke_accessible_default_action();
    app.click_action("spawn <cmd...>");
    app.type_into("Cmd (required)", "emacs");
    app.find_button("Update binding")
        .invoke_accessible_default_action();
    settle(250);

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    let text = std::fs::read_to_string(&app.config).unwrap();
    assert!(
        text.contains("# scalar comment"),
        "the scalar binding comment was lost: {text}"
    );
    assert!(
        text.contains("# inline comment"),
        "the inline table comment was lost: {text}"
    );
    let inline_line = text
        .lines()
        .find(|line| line.contains("Super+T") && line.contains('='))
        .expect("inline binding line");
    assert!(
        inline_line.contains('{') && inline_line.contains('}'),
        "the inline table must stay inline: {inline_line}"
    );
    assert!(
        !text.contains("[keybinds.\"Super+T\"]"),
        "the inline table must not become a table header: {text}"
    );

    let saved: toml::Value = toml::from_str(&text).unwrap();
    let bindings = saved.get("keybinds").unwrap().as_table().unwrap();
    assert_eq!(
        bindings.get("Super+K").and_then(toml::Value::as_str),
        Some("spawn vim")
    );
    let inline = bindings.get("Super+T").unwrap().as_table().unwrap();
    assert_eq!(
        inline.get("action").and_then(toml::Value::as_str),
        Some("spawn emacs")
    );
    assert_eq!(
        inline.get("repeat").and_then(toml::Value::as_bool),
        Some(false),
        "editing the action must keep the inline table's other fields"
    );
}

#[test]
fn state_directory_and_files_are_private() {
    let app = TestApp::new(
        "state-privacy",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
    );
    let original = std::fs::read_to_string(&app.config).unwrap();
    app.click_sidebar("Appearance");
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(250);

    let state = vespera_state_dir(&app);
    assert_eq!(
        file_mode(&state),
        0o700,
        "the Vespera state directory must be private"
    );
    let journal = preview_journal_path(&app);
    assert!(journal.exists(), "the preview must write the journal");
    assert_eq!(
        file_mode(&journal),
        0o600,
        "the preview journal must be private"
    );

    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert_eq!(
        file_mode(&state),
        0o700,
        "the state directory must stay private after a save"
    );
    assert!(
        !journal.exists(),
        "a successful save must clear the preview journal"
    );
    let backups = backup_files(&app);
    assert_eq!(
        backups.len(),
        1,
        "the save must write one backup: {backups:?}"
    );
    for backup in &backups {
        assert_eq!(
            file_mode(backup),
            0o600,
            "backup {} must be private",
            backup.display()
        );
        assert_eq!(
            std::fs::read_to_string(backup).unwrap(),
            original,
            "the backup must hold the pre-save bytes"
        );
    }
    let backup_dir = backups[0].parent().unwrap();
    assert_eq!(
        file_mode(backup_dir),
        0o700,
        "the backup directory must be private"
    );
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("appearance")
            .and_then(|table| table.get("rounded_corners"))
            .and_then(toml::Value::as_bool),
        Some(true),
        "the save must still write the edited value"
    );
}

/// A validation result that makes an interrupted save look unfinished.
const RECOVERY_INVALID: &str = r#"{"valid":false,"diagnostics":[{"severity":"error","message":"crash recovery","file":null,"line":null,"column":null}]}"#;
/// A validation result that makes the merged configuration look complete.
const RECOVERY_VALID: &str = r#"{"valid":true,"diagnostics":[]}"#;

/// Write a `save-transaction.json` marker for `root` with one entry per
/// `(target, original, published)` tuple, creating `<state>/vespera/` first.
fn write_save_marker(
    state_root: &std::path::Path,
    root: &std::path::Path,
    entries: Vec<(&std::path::Path, Vec<u8>, Vec<u8>)>,
) {
    let directory = state_root.join("vespera");
    std::fs::create_dir_all(&directory).unwrap();
    let entries: Vec<serde_json::Value> = entries
        .into_iter()
        .map(|(target, original, published)| {
            serde_json::json!({
                "target": target,
                "existed": true,
                "mode": 0o644,
                "original": original,
                "published": published,
            })
        })
        .collect();
    let marker = serde_json::json!({"version": 1, "root": root, "entries": entries});
    std::fs::write(
        directory.join("save-transaction.json"),
        serde_json::to_vec_pretty(&marker).unwrap(),
    )
    .unwrap();
}

#[test]
fn interrupted_save_preserves_a_post_crash_hand_edit() {
    let state = TestApp::reserve_state("interrupted-hand-edit");
    let state_path = state.path().to_path_buf();
    let original = b"[appearance]\ncorner_radius = 8\n".to_vec();
    let published = b"[appearance]\ncorner_radius = 12\n".to_vec();
    let hand_edit = "[appearance]\ncorner_radius = 42\n";

    let app = TestApp::with_seeded_state(
        state,
        hand_edit,
        SCHEMA,
        RECOVERY_INVALID,
        &[],
        |state_root, config_path| {
            write_save_marker(
                state_root,
                config_path,
                vec![(config_path, original.clone(), published.clone())],
            );
        },
    );

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        hand_edit,
        "a post-crash hand edit must not be overwritten by recovery"
    );
    let marker = state_path.join("vespera/save-transaction.json");
    assert!(
        marker.exists(),
        "the conflicting marker must be kept for review"
    );

    let error = app.ui.get_error_message();
    let target = vespera::app::shorten_path(&app.config);
    assert!(
        error.contains(&target),
        "the conflict must name the target {target:?}: {error:?}"
    );
    assert!(
        error.contains("left 1 file untouched"),
        "the conflict must say how many files were left alone: {error:?}"
    );
    assert!(
        error.contains("save marker is kept"),
        "the conflict must say the marker is kept: {error:?}"
    );
    assert!(
        find_accessible_text_containing(&app, "left 1 file untouched").is_some(),
        "the conflict message must reach the accessibility tree"
    );

    app.click_sidebar("Appearance");
    assert_eq!(
        setting_row_for_key(&app, "appearance.corner_radius")
            .value
            .as_str(),
        "42",
        "the app must load the hand-edited value, not the published one"
    );
}

#[test]
fn interrupted_save_restores_only_published_bytes() {
    let state = TestApp::reserve_state("interrupted-two-targets");
    let state_path = state.path().to_path_buf();
    let appearance_original = b"[appearance]\nrounded_corners = false\n".to_vec();
    let appearance_published = b"[appearance]\nrounded_corners = true\n".to_vec();
    let window_original = b"[appearance]\ncorner_radius = 8\n".to_vec();
    let window_published = b"[appearance]\ncorner_radius = 12\n".to_vec();
    let window_hand_edit = "[appearance]\ncorner_radius = 42\n";

    let app = TestApp::with_seeded_state(
        state,
        "[include]\nfiles = [\"appearance.toml\", \"window.toml\"]\n",
        SCHEMA,
        RECOVERY_INVALID,
        &[
            ("appearance.toml", "[appearance]\nrounded_corners = true\n"),
            ("window.toml", window_hand_edit),
        ],
        |state_root, config_path| {
            let directory = config_path.parent().unwrap();
            let appearance = directory.join("appearance.toml");
            let window = directory.join("window.toml");
            write_save_marker(
                state_root,
                config_path,
                vec![
                    (
                        &appearance,
                        appearance_original.clone(),
                        appearance_published.clone(),
                    ),
                    (&window, window_original.clone(), window_published.clone()),
                ],
            );
        },
    );

    let appearance = app.fixture_dir().join("appearance.toml");
    let window = app.fixture_dir().join("window.toml");
    assert_eq!(
        std::fs::read_to_string(&appearance).unwrap(),
        String::from_utf8(appearance_original).unwrap(),
        "a target still holding the published bytes must be restored"
    );
    assert_eq!(
        std::fs::read_to_string(&window).unwrap(),
        window_hand_edit,
        "a hand-edited target must be left untouched"
    );
    assert!(
        state_path.join("vespera/save-transaction.json").exists(),
        "the conflict must keep the marker"
    );

    let error = app.ui.get_error_message();
    let conflict = vespera::app::shorten_path(&window);
    let restored = vespera::app::shorten_path(&appearance);
    assert!(
        error.contains(&conflict),
        "the conflict must name the hand-edited file {conflict:?}: {error:?}"
    );
    assert!(
        !error.contains(&restored),
        "the error must not name the restored file {restored:?}: {error:?}"
    );
    assert!(
        error.contains("left 1 file untouched"),
        "only the edited file counts as untouched: {error:?}"
    );
    assert!(
        app.ui
            .get_status_left()
            .starts_with("Recovered an interrupted save (1 file)"),
        "the partial recovery must report its restored count: {:?}",
        app.ui.get_status_left()
    );

    app.click_sidebar("Appearance");
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(false),
        "the restored file must be loaded"
    );
    assert_eq!(
        setting_row_for_key(&app, "appearance.corner_radius")
            .value
            .as_str(),
        "42",
        "the untouched hand edit must be loaded"
    );
}

#[test]
fn interrupted_save_leaves_untouched_targets_alone() {
    let state = TestApp::reserve_state("interrupted-untouched");
    let state_path = state.path().to_path_buf();
    let original = b"[appearance]\ncorner_radius = 8\n".to_vec();
    let published = b"[appearance]\ncorner_radius = 12\n".to_vec();

    let app = TestApp::with_seeded_state(
        state,
        "[appearance]\ncorner_radius = 8\n",
        SCHEMA,
        RECOVERY_INVALID,
        &[],
        |state_root, config_path| {
            write_save_marker(
                state_root,
                config_path,
                vec![(config_path, original.clone(), published.clone())],
            );
        },
    );

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        String::from_utf8(original).unwrap(),
        "a target still holding its original bytes must not be rewritten"
    );
    assert!(
        !state_path.join("vespera/save-transaction.json").exists(),
        "a conflict-free recovery must drop the marker"
    );
    let error = app.ui.get_error_message();
    assert!(
        !error.contains("untouched") && !error.contains("save marker is kept"),
        "a clean recovery must report no conflict: {error:?}"
    );

    app.click_sidebar("Appearance");
    assert_eq!(
        setting_row_for_key(&app, "appearance.corner_radius")
            .value
            .as_str(),
        "8"
    );
}

#[test]
fn interrupted_save_is_kept_when_validation_cannot_run() {
    let state = TestApp::reserve_state("interrupted-no-validator");
    let state_path = state.path().to_path_buf();
    let original = b"[appearance]\ncorner_radius = 8\n".to_vec();
    let published = b"[appearance]\ncorner_radius = 12\n".to_vec();

    let app = TestApp::with_seeded_state(
        state,
        "[appearance]\ncorner_radius = 12\n",
        SCHEMA,
        RECOVERY_INVALID,
        &[],
        |state_root, config_path| {
            std::fs::remove_file(config_path.parent().unwrap().join("umbriel")).unwrap();
            write_save_marker(
                state_root,
                config_path,
                vec![(config_path, original.clone(), published.clone())],
            );
        },
    );

    assert_eq!(
        std::fs::read_to_string(&app.config).unwrap(),
        String::from_utf8(published).unwrap(),
        "recovery must not modify a file when validation cannot run"
    );
    assert!(
        state_path.join("vespera/save-transaction.json").exists(),
        "an unvalidated marker must be kept for the next start"
    );
    let error = app.ui.get_error_message();
    assert!(
        error.contains("save marker is kept"),
        "the failure must say the marker is kept: {error:?}"
    );
    assert!(
        error.contains("retry on the next start"),
        "the failure must say recovery retries: {error:?}"
    );
    assert!(
        find_accessible_text_containing(&app, "save marker is kept").is_some(),
        "the recovery failure must reach the accessibility tree"
    );
}

#[test]
fn unreadable_save_marker_is_moved_aside() {
    let state = TestApp::reserve_state("corrupt-save-marker");
    let state_path = state.path().to_path_buf();

    let app = TestApp::with_seeded_state(
        state,
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
        RECOVERY_VALID,
        &[],
        |state_root, _config_path| {
            let directory = state_root.join("vespera");
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join("save-transaction.json"), b"not json").unwrap();
        },
    );

    let marker = state_path.join("vespera/save-transaction.json");
    let corrupt = state_path.join("vespera/save-transaction.corrupt.json");
    assert!(
        corrupt.exists(),
        "the unreadable marker must be moved aside"
    );
    assert!(!marker.exists(), "the original marker path must be clear");
    assert_eq!(app.ui.get_page_title().as_str(), "Dashboard");

    app.click_sidebar("Appearance");
    assert_eq!(
        app.find_switch("Rounded Corners").accessible_checked(),
        Some(false)
    );
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    app.find_button("Save config")
        .invoke_accessible_default_action();
    settle(250);

    assert!(
        !marker.exists(),
        "a normal save must leave no transaction marker behind"
    );
    let saved: toml::Value =
        toml::from_str(&std::fs::read_to_string(&app.config).unwrap()).unwrap();
    assert_eq!(
        saved
            .get("appearance")
            .and_then(|table| table.get("rounded_corners"))
            .and_then(toml::Value::as_bool),
        Some(true),
        "a normal save must still work after the corrupt marker is moved"
    );
}

/// The curated Default Apps categories, in display order.
const DEFAULT_APPS_CATEGORIES: [&str; 10] = [
    "Web browser",
    "Mail",
    "File manager",
    "Terminal",
    "Text editor",
    "Image viewer",
    "Video player",
    "Music player",
    "Calendar",
    "PDF viewer",
];

/// A hand-written list whose comments, group order, and formatting a save must
/// preserve. Zen is the stored Web default; Evince is the PDF default.
const DEFAULT_APPS_LIST: &str = "\
# hand-written defaults
# keep this comment

[Default Applications]
# web
text/html=zen.desktop;
# documents
application/pdf=evince.desktop
";

/// `$XDG_CONFIG_HOME/mimeapps.list`. Every Default Apps journey installs a
/// temporary `XDG_CONFIG_HOME`, so this never names the real list.
fn default_apps_list_path(_app: &TestApp) -> std::path::PathBuf {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .expect("Default Apps journeys install a temporary XDG_CONFIG_HOME");
    std::path::PathBuf::from(config_home).join("mimeapps.list")
}

fn seed_default_apps_list(app: &TestApp, contents: &str) {
    std::fs::write(default_apps_list_path(app), contents).unwrap();
}

/// Synthetic XDG data roots for the Default Apps journeys. Discovery reads
/// `$XDG_DATA_HOME` and `$XDG_DATA_DIRS` in precedence order; both point inside
/// the app's temporary state root, so no installed application is listed. The
/// guard restores the variables while the live `TestApp` still holds `SERIAL`.
struct SyntheticApps {
    data_home: std::path::PathBuf,
    previous: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl SyntheticApps {
    fn install(app: &TestApp) -> Self {
        assert!(
            std::env::var_os("XDG_CONFIG_HOME").is_some(),
            "Default Apps journeys need a discovered app's temporary XDG_CONFIG_HOME"
        );
        let base = app.state_root().join("default-apps-env");
        let data_home = base.join("data-home");
        let data_dirs = base.join("data-dirs");
        std::fs::create_dir_all(data_home.join("applications")).unwrap();
        std::fs::create_dir_all(&data_dirs).unwrap();
        let mut previous = Vec::new();
        for (key, value) in [
            ("XDG_DATA_HOME", Some(data_home.as_os_str().to_os_string())),
            ("XDG_DATA_DIRS", Some(data_dirs.as_os_str().to_os_string())),
            // `user_list_path` prefers `<desktop>-mimeapps.list` when this is
            // set; the journeys seed the plain `$XDG_CONFIG_HOME/mimeapps.list`.
            ("XDG_CURRENT_DESKTOP", None),
        ] {
            previous.push((key, std::env::var_os(key)));
            // SAFETY: the caller keeps a live `TestApp` for this guard's whole
            // lifetime. That app holds `SERIAL`, so no other journey constructs
            // an app or samples these XDG roots while they are overridden, and
            // this guard drops before the app releases `SERIAL`.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
        Self {
            data_home,
            previous,
        }
    }

    fn add(&self, file: &str, name: &str, mime_types: &[&str], categories: &[&str]) {
        write_synthetic_desktop(
            &self.data_home.join("applications"),
            file,
            name,
            mime_types,
            categories,
        );
    }
}

impl Drop for SyntheticApps {
    fn drop(&mut self) {
        for (key, value) in self.previous.drain(..).rev() {
            // SAFETY: as in `install`; the app still holds `SERIAL` here because
            // this field drops before its guard.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

/// A temporary `XDG_CONFIG_HOME` installed after a `TestApp` exists, for the
/// seeded-state conflict journey whose startup env is not discovery-shaped.
struct DefaultAppsConfigHome {
    _path: std::path::PathBuf,
    previous: Option<std::ffi::OsString>,
}

impl DefaultAppsConfigHome {
    fn install(app: &TestApp) -> Self {
        let path = app.state_root().join("default-apps-config");
        std::fs::create_dir_all(&path).unwrap();
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        // SAFETY: `app` holds `SERIAL` for this guard's whole lifetime, and the
        // guard drops before the app releases it.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", &path);
        }
        Self {
            _path: path,
            previous,
        }
    }
}

impl Drop for DefaultAppsConfigHome {
    fn drop(&mut self) {
        // SAFETY: as in `install`; the app still holds `SERIAL` here.
        unsafe {
            match self.previous.take() {
                Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
                None => std::env::remove_var("XDG_CONFIG_HOME"),
            }
        }
    }
}

/// Writes one synthetic desktop entry below an `applications/` directory.
fn write_synthetic_desktop(
    applications: &std::path::Path,
    file: &str,
    name: &str,
    mime_types: &[&str],
    categories: &[&str],
) {
    let mut body = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=true\n");
    if !mime_types.is_empty() {
        body.push_str(&format!("MimeType={};\n", mime_types.join(";")));
    }
    if !categories.is_empty() {
        body.push_str(&format!("Categories={};\n", categories.join(";")));
    }
    let path = applications.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
}

/// A discovered app on the default schema, so the Default Apps page never
/// depends on a real user config. The caller installs `SyntheticApps` and seeds
/// the list next to this temporary config home.
fn default_apps_app(name: &str) -> TestApp {
    TestApp::new_discovered(
        name,
        Some("[appearance]\nrounded_corners = false\n"),
        None,
        SCHEMA,
        false,
    )
}

/// Opens Default Apps through the sidebar at a height that keeps the row (and
/// later the ten category rows) mounted. A missing sidebar item is the expected
/// red failure before the page exists.
fn open_default_apps(app: &TestApp) {
    set_window_size(app, 1180, 1600);
    app.click_sidebar("Default Apps");
    settle(300);
}

fn open_web_chooser(app: &TestApp) {
    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);
}

fn assert_no_global_config_controls(app: &TestApp, context: &str) {
    for label in ["Save config", "Save", "Discard", "Undo", "Redo"] {
        assert!(
            app.find_button_opt(label).is_none(),
            "{context}: the Default Apps page must not expose the global {label:?} control"
        );
    }
    for badge in ["preview", "preview · unsaved", "Restart required"] {
        assert!(
            find_accessible_text(app, badge).is_none(),
            "{context}: the Default Apps page must not show the {badge:?} badge"
        );
    }
}

/// An application row in the open choice list. The accessible label is the
/// display name, optionally followed by a current-default suffix.
fn default_apps_app_choice(app: &TestApp, name: &str) -> Option<ElementHandle> {
    let exact = name.to_string();
    let current = format!("{name}, current default");
    ElementQuery::from_root(&app.ui)
        .match_predicate(move |element| {
            element
                .accessible_label()
                .is_some_and(|label| label == exact || label == current)
        })
        .find_first()
}

fn default_apps_has_app_choice(app: &TestApp, name: &str) -> bool {
    default_apps_app_choice(app, name).is_some()
}

/// Whether the row labelled `category` shows `value` (the current application,
/// or "Not set") in the same vertical band. The status line and dialog rows are
/// elsewhere, so this checks the row itself without pinning its label format.
fn default_apps_row_shows(app: &TestApp, category: &str, value: &str) -> bool {
    let Some(row) = find_accessible_text(app, category) else {
        return false;
    };
    let (row_top, row_bottom) = vertical_band(&row);
    let needle = value.to_string();
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_predicate(move |element| {
            element
                .accessible_label()
                .is_some_and(|label| label.contains(needle.as_str()))
        })
        .find_all()
        .into_iter()
        .any(|element| {
            let (top, bottom) = vertical_band(&element);
            top < row_bottom && bottom > row_top
        })
}

/// Clicks the app row whose accessible label is the display name.
fn choose_default_app(app: &TestApp, name: &str) {
    let row = default_apps_app_choice(app, name)
        .unwrap_or_else(|| panic!("application {name:?} is not in the choice list"));
    row.mock_single_click(slint::platform::PointerEventButton::Left);
    settle(300);
}

/// The dialog's close action, whose visible label may carry a longer
/// accessible description.
fn default_apps_cancel_button(app: &TestApp) -> ElementHandle {
    for label in ["Cancel", "Cancel choosing a default application", "Close"] {
        if let Some(button) = app.find_button_opt(label) {
            return button;
        }
    }
    panic!("the Default Apps chooser has no Cancel/Close control")
}

/// The page-local undo action, whose accessible description may add context
/// beyond the visible "Undo last change" label.
fn default_apps_undo_button(app: &TestApp) -> ElementHandle {
    for label in [
        "Undo last change",
        "Undo the last default application change",
    ] {
        if let Some(button) = app.find_button_opt(label) {
            return button;
        }
    }
    panic!("the Default Apps page has no Undo last change control")
}

/// Joins every place the page can report a result: `status_left`, the error
/// banner, the subtitle, and the accessibility text tree.
fn default_apps_reports(app: &TestApp, needle: &str) -> bool {
    let needle = needle.to_lowercase();
    for property in [
        app.ui.get_status_left(),
        app.ui.get_error_message(),
        app.ui.get_page_subtitle(),
    ] {
        if property.to_lowercase().contains(&needle) {
            return true;
        }
    }
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .find_all()
        .into_iter()
        .filter_map(|element| element.accessible_label())
        .any(|label| label.to_lowercase().contains(&needle))
}

/// Every `Choose default <label>` button currently mounted and unclipped.
fn default_apps_choose_buttons(app: &TestApp) -> Vec<ElementHandle> {
    ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Button)
        .match_predicate(|element| {
            element
                .accessible_label()
                .is_some_and(|label| label.starts_with("Choose default "))
        })
        .find_all()
}

/// Scrolls the page through its last visible choose button until `label` is
/// mounted, then returns it. Bounded so a page that cannot scroll fails with a
/// clear missing-button panic instead of looping.
fn scroll_to_default_apps_choice(app: &TestApp, label: &str) -> ElementHandle {
    for _ in 0..30 {
        if let Some(button) = app.find_button_opt(label) {
            return button;
        }
        let mut visible = default_apps_choose_buttons(app);
        visible.sort_by(|left, right| {
            left.absolute_position()
                .y
                .total_cmp(&right.absolute_position().y)
        });
        let Some(last) = visible.last() else {
            break;
        };
        last.scroll(0.0, -300.0);
        settle(100);
    }
    app.find_button(label)
}

#[test]
fn default_apps_page_lists_curated_categories_and_current_defaults() {
    let app = default_apps_app("default-apps-categories");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &[
            "text/html",
            "x-scheme-handler/http",
            "x-scheme-handler/https",
        ],
        &["Network", "WebBrowser"],
    );
    apps.add(
        "firefox.desktop",
        "Firefox",
        &[
            "text/html",
            "x-scheme-handler/http",
            "x-scheme-handler/https",
        ],
        &["Network", "WebBrowser"],
    );
    apps.add(
        "evince.desktop",
        "Evince",
        &["application/pdf"],
        &["Office", "Viewer"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    assert_eq!(app.ui.get_page_title().as_str(), "Default Apps");
    assert!(
        sidebar_has_section(&app, "Default Apps"),
        "the sidebar must expose the Default Apps section"
    );

    let mut previous_y = f32::NEG_INFINITY;
    for label in DEFAULT_APPS_CATEGORIES {
        let row = find_accessible_text(&app, label)
            .unwrap_or_else(|| panic!("category row {label:?} is missing"));
        let y = row.absolute_position().y;
        assert!(
            y > previous_y,
            "categories must stay in the curated order: {label:?} at {y} after {previous_y}"
        );
        previous_y = y;
        assert!(
            app.find_button_opt(&format!("Choose default {label}"))
                .is_some(),
            "category row {label:?} needs its choose button"
        );
    }

    assert!(
        default_apps_row_shows(&app, "Web browser", "Zen Browser"),
        "the current Web default must name Zen Browser in its row"
    );
    assert!(
        default_apps_row_shows(&app, "PDF viewer", "Evince"),
        "the current PDF default must name Evince in its row"
    );
    let unset = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_predicate(|element| {
            element
                .accessible_label()
                .is_some_and(|label| label == "Not set" || label.ends_with(": Not set"))
        })
        .find_all();
    assert_eq!(
        unset.len(),
        8,
        "the eight unconfigured categories must read Not set, found {}",
        unset.len()
    );
}

#[test]
fn default_apps_choosing_an_app_saves_immediately_and_preserves_comments() {
    let app = default_apps_app("default-apps-choose");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    apps.add(
        "firefox.desktop",
        "Firefox",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    apps.add(
        "evince.desktop",
        "Evince",
        &["application/pdf"],
        &["Viewer"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let original = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);

    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        default_apps_has_app_choice(&app, "Firefox"),
        "the Web choice list must offer Firefox"
    );
    assert!(
        default_apps_has_app_choice(&app, "Zen Browser"),
        "the Web choice list must offer Zen Browser"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Evince"),
        "a PDF viewer must not be offered for the Web browser category"
    );
    choose_default_app(&app, "Firefox");

    let saved = std::fs::read_to_string(default_apps_list_path(&app)).unwrap();
    assert!(
        saved.contains("# hand-written defaults") && saved.contains("# keep this comment"),
        "the save must preserve hand-written comments: {saved}"
    );
    assert!(
        saved.contains("text/html=firefox.desktop;zen.desktop;"),
        "the chosen app must lead while Zen stays a fallback: {saved}"
    );
    assert!(
        default_apps_reports(&app, "Web browser set to Firefox"),
        "the page must report the selection: status {:?}, error {:?}",
        app.ui.get_status_left(),
        app.ui.get_error_message()
    );
    assert!(
        !app.ui.get_dirty(),
        "a Default Apps selection saves immediately; it must not become a pending config edit"
    );
    for label in ["Save config", "Save", "Discard", "Undo", "Redo"] {
        assert!(
            app.find_button_opt(label).is_none(),
            "the Default Apps page must not expose the global {label:?} control"
        );
    }
    assert!(
        default_apps_row_shows(&app, "Web browser", "Firefox"),
        "the Web row must show the newly selected app"
    );

    let backups = backup_files(&app);
    assert_eq!(
        backups.len(),
        1,
        "one successful selection must write one private backup: {backups:?}"
    );
    assert_eq!(
        std::fs::read(&backups[0]).unwrap(),
        original,
        "the backup must hold the pre-save list bytes"
    );
    assert_eq!(file_mode(&backups[0]), 0o600, "the backup must be private");
    assert_eq!(
        file_mode(backups[0].parent().unwrap()),
        0o700,
        "the backup directory must be private"
    );
}

#[test]
fn default_apps_rechoosing_the_current_default_reports_no_change_and_keeps_undo_disabled() {
    let app = default_apps_app("default-apps-unchanged");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "evince.desktop",
        "Evince",
        &["application/pdf"],
        &["Office", "Viewer"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let original = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);
    assert!(
        !app.ui.get_default_apps_undo_enabled(),
        "a freshly opened page has nothing to undo"
    );

    app.find_button("Choose default PDF viewer")
        .invoke_accessible_default_action();
    settle(300);
    choose_default_app(&app, "Evince");

    assert!(
        default_apps_reports(&app, "PDF viewer is already set to Evince"),
        "re-choosing the current default must say nothing changed: status {:?}, error {:?}",
        app.ui.get_status_left(),
        app.ui.get_error_message()
    );
    assert!(
        !default_apps_reports(&app, "PDF viewer set to Evince"),
        "the page must not claim the unchanged choice was a change: status {:?}",
        app.ui.get_status_left()
    );
    assert!(
        !app.ui.get_default_apps_undo_enabled(),
        "an unchanged choice must not enable Undo last change"
    );
    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        original,
        "an unchanged choice must not rewrite the list"
    );
    assert!(
        backup_files(&app).is_empty(),
        "an unchanged choice must not write a backup: {:?}",
        backup_files(&app)
    );
}

#[test]
fn default_apps_undo_last_change_restores_the_previous_file() {
    let app = default_apps_app("default-apps-undo");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    apps.add(
        "firefox.desktop",
        "Firefox",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let original = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);

    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);
    choose_default_app(&app, "Firefox");
    let changed = std::fs::read(default_apps_list_path(&app)).unwrap();
    assert_ne!(
        changed, original,
        "the selection must change the on-disk list"
    );

    default_apps_undo_button(&app).invoke_accessible_default_action();
    settle(300);

    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        original,
        "Undo last change must restore the previous mimeapps.list bytes"
    );
    assert!(
        default_apps_reports(&app, "revert"),
        "the page must report the revert: status {:?}, error {:?}",
        app.ui.get_status_left(),
        app.ui.get_error_message()
    );
    assert!(
        default_apps_row_shows(&app, "Web browser", "Zen Browser"),
        "the Web row must show the restored default"
    );
}

#[test]
fn default_apps_external_change_is_not_overwritten() {
    let app = default_apps_app("default-apps-external");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    apps.add(
        "firefox.desktop",
        "Firefox",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    let external = "\
# edited outside Vespera
[Default Applications]
text/html=firefox.desktop;
";
    std::fs::write(default_apps_list_path(&app), external).unwrap();

    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);
    choose_default_app(&app, "Zen Browser");

    assert_eq!(
        std::fs::read_to_string(default_apps_list_path(&app)).unwrap(),
        external,
        "a stale page must never overwrite the external bytes"
    );
    assert!(
        default_apps_reports(&app, "changed")
            || default_apps_row_shows(&app, "Web browser", "Firefox"),
        "a stale save must report that the file changed or reload it: status {:?}, error {:?}",
        app.ui.get_status_left(),
        app.ui.get_error_message()
    );
}

#[test]
fn default_apps_choice_lists_only_installed_apps_for_the_category() {
    let app = default_apps_app("default-apps-filter");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    apps.add(
        "mail.desktop",
        "Mail Client",
        &["x-scheme-handler/mailto"],
        &["Network"],
    );
    apps.add(
        "evince.desktop",
        "Evince",
        &["application/pdf"],
        &["Viewer"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let before = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);

    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);

    assert!(
        default_apps_has_app_choice(&app, "Zen Browser"),
        "the Web list must include an app advertising text/html"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Mail Client"),
        "the Web list must exclude a mail-only app"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Evince"),
        "the Web list must exclude a PDF-only app"
    );
    default_apps_cancel_button(&app).invoke_accessible_default_action();
    settle(300);
    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        before,
        "Cancel must leave the list unchanged"
    );
}

#[test]
fn default_apps_missing_category_apps_shows_no_apps_state() {
    let app = default_apps_app("default-apps-no-apps");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "firefox.desktop",
        "Firefox",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    assert!(
        find_accessible_text(&app, "No installed applications support this type.").is_some(),
        "a category without applications must say so"
    );
    match app.find_button_opt("Choose default Terminal") {
        None => {}
        Some(button) => assert_eq!(
            button.accessible_enabled(),
            Some(false),
            "a category without applications must disable its choose control"
        ),
    }
    assert_eq!(
        app.find_button("Choose default Web browser")
            .accessible_enabled(),
        Some(true),
        "a category with applications keeps its choose control enabled"
    );
}

#[test]
fn default_apps_missing_list_creates_the_file_on_first_selection() {
    let app = default_apps_app("default-apps-missing-list");
    let apps = SyntheticApps::install(&app);
    apps.add(
        "firefox.desktop",
        "Firefox",
        &["text/html", "x-scheme-handler/https"],
        &["WebBrowser"],
    );
    let list = default_apps_list_path(&app);
    assert!(!list.exists(), "the journey must start without a list");
    open_default_apps(&app);

    assert!(
        default_apps_row_shows(&app, "Web browser", "Not set"),
        "a missing list must still show rows, as Not set"
    );
    app.find_button("Choose default Web browser")
        .invoke_accessible_default_action();
    settle(300);
    choose_default_app(&app, "Firefox");

    assert!(
        list.exists(),
        "the first selection must create mimeapps.list"
    );
    let saved = std::fs::read_to_string(&list).unwrap();
    assert!(
        saved.contains("[Default Applications]"),
        "a created list needs the default group: {saved}"
    );
    assert!(
        saved.contains("text/html=firefox.desktop"),
        "the created list must hold the chosen default: {saved}"
    );
    assert!(
        default_apps_reports(&app, "Web browser set to Firefox"),
        "the creation must report the selection: status {:?}",
        app.ui.get_status_left()
    );
}

#[test]
fn default_apps_page_has_no_global_save_discard_or_preview_controls() {
    let app = default_apps_app("default-apps-no-global");
    let _apps = SyntheticApps::install(&app);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    assert_eq!(app.ui.get_page_title().as_str(), "Default Apps");
    assert_ne!(
        app.ui.get_page_kind().as_str(),
        "settings",
        "Default Apps is not an Umbriel settings page"
    );
    for label in ["Save config", "Save", "Discard", "Undo", "Redo"] {
        assert!(
            app.find_button_opt(label).is_none(),
            "the page header must not expose the global {label:?} control"
        );
    }
    for badge in ["preview", "preview · unsaved"] {
        assert!(
            find_accessible_text(&app, badge).is_none(),
            "the page header must not show the {badge:?} config preview badge"
        );
    }
}

#[test]
fn default_apps_page_fits_minimum_window_without_clipping() {
    let app = default_apps_app("default-apps-minimum");
    let apps = SyntheticApps::install(&app);
    for (file, name, mime) in [
        ("web.desktop", "Firefox", "text/html"),
        ("mail.desktop", "Mail Client", "x-scheme-handler/mailto"),
        ("files.desktop", "Files", "inode/directory"),
        ("terminal.desktop", "Terminal", "x-scheme-handler/terminal"),
        ("editor.desktop", "Text Editor", "text/plain"),
        ("images.desktop", "Image Viewer", "image/png"),
        ("video.desktop", "Video Player", "video/mp4"),
        ("music.desktop", "Music Player", "audio/mpeg"),
        ("calendar.desktop", "Calendar", "text/calendar"),
        ("pdf.desktop", "Evince", "application/pdf"),
    ] {
        apps.add(file, name, &[mime], &[]);
    }
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);
    set_window_size(&app, 920, 600);
    settle(300);

    let title = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Text)
        .match_accessible_label("Default Apps")
        .find_all()
        .into_iter()
        .find(|element| element.absolute_position().x >= KEYBIND_SHELL_INSET)
        .expect("the Default Apps page title");
    assert!(
        title.absolute_position().x + title.size().width <= 920.5
            && title.absolute_position().y + title.size().height <= 600.5,
        "the page title must stay inside the 920x600 minimum: {:?}",
        title.absolute_position()
    );

    let mut buttons = default_apps_choose_buttons(&app);
    assert!(
        !buttons.is_empty(),
        "the first category row must be reachable at the minimum window"
    );
    buttons.sort_by(|left, right| {
        left.absolute_position()
            .y
            .total_cmp(&right.absolute_position().y)
    });
    for button in &buttons {
        let position = button.absolute_position();
        let size = button.size();
        assert!(
            position.x >= KEYBIND_SHELL_INSET - 1.0,
            "a choose button escapes the content column: {position:?}"
        );
        assert!(
            position.x + size.width <= 920.5,
            "a choose button clips on the right: {} > 920",
            position.x + size.width
        );
        assert!(
            position.y + size.height <= 600.5,
            "a choose button clips at the bottom: {} > 600",
            position.y + size.height
        );
    }
    for pair in buttons.windows(2) {
        let above_bottom = pair[0].absolute_position().y + pair[0].size().height;
        assert!(
            above_bottom <= pair[1].absolute_position().y + 0.5,
            "category rows overlap: {above_bottom} > {}",
            pair[1].absolute_position().y
        );
    }

    let pdf = scroll_to_default_apps_choice(&app, "Choose default PDF viewer");
    let position = pdf.absolute_position();
    let size = pdf.size();
    assert_eq!(
        pdf.accessible_label().as_deref(),
        Some("Choose default PDF viewer")
    );
    assert!(
        position.x >= KEYBIND_SHELL_INSET - 1.0
            && position.x + size.width <= 920.5
            && position.y + size.height <= 600.5,
        "the last category must fit the minimum window: {position:?} {size:?}"
    );
}

fn add_default_apps_web_apps(apps: &SyntheticApps) {
    apps.add(
        "zen.desktop",
        "Zen Browser",
        &[
            "text/html",
            "application/xhtml+xml",
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "x-scheme-handler/chrome",
        ],
        &["WebBrowser"],
    );
    apps.add(
        "firefox.desktop",
        "Firefox",
        &[
            "text/html",
            "application/xhtml+xml",
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "x-scheme-handler/chrome",
        ],
        &["WebBrowser"],
    );
}

#[test]
fn default_apps_hides_global_controls_with_pending_config_edits() {
    let app = default_apps_app("default-apps-pending-header");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    set_window_size(&app, 1180, 1000);
    app.click_sidebar("Appearance");
    settle(300);
    app.find_switch("Rounded Corners")
        .invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_dirty(), "the journey must stage a pending edit");

    open_default_apps(&app);
    assert_eq!(app.ui.get_page_title().as_str(), "Default Apps");
    assert_no_global_config_controls(&app, "pending config edit");

    // A redo entry without pending edits is the other state that normally shows
    // the global Undo/Redo pair.
    app.click_sidebar("Appearance");
    settle(300);
    app.find_button("Undo").invoke_accessible_default_action();
    settle(300);
    assert!(app.ui.get_can_redo(), "the journey must stage a redo entry");
    assert!(!app.ui.get_dirty(), "undo must clear the pending edit");

    open_default_apps(&app);
    assert_no_global_config_controls(&app, "redo-only config state");
}

#[test]
fn default_apps_chooser_search_no_match_clear_and_escape() {
    let app = default_apps_app("default-apps-chooser-search");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let before = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);
    open_web_chooser(&app);

    app.type_into("Search applications", "firefox");
    settle(300);
    assert!(
        default_apps_has_app_choice(&app, "Firefox"),
        "the Firefox row must match the search"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Zen Browser"),
        "a non-matching application must be filtered out"
    );

    app.type_into("Search applications", "zzzz");
    settle(300);
    assert!(
        find_accessible_text(&app, "No applications match this search.").is_some(),
        "the chooser must state when nothing matches"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Firefox")
            && !default_apps_has_app_choice(&app, "Zen Browser"),
        "no application row may survive a no-match search"
    );

    app.find_button("Clear the application search")
        .invoke_accessible_default_action();
    settle(300);
    assert!(
        default_apps_has_app_choice(&app, "Firefox")
            && default_apps_has_app_choice(&app, "Zen Browser"),
        "Clear search must restore every choice"
    );

    dispatch_escape(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_none(),
        "Escape must close the chooser"
    );
    assert!(
        find_accessible_text(&app, "No applications match this search.").is_none(),
        "the no-match line must go away with the chooser"
    );
    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        before,
        "searching and cancelling must not write the list"
    );
}

#[test]
fn default_apps_chooser_fits_minimum_window() {
    let app = default_apps_app("default-apps-chooser-minimum");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);
    set_window_size(&app, 920, 600);
    settle(300);
    open_web_chooser(&app);

    let search = app.find_text_input("Search applications");
    let cancel = default_apps_cancel_button(&app);
    for (name, element) in [("search", &search), ("cancel", &cancel)] {
        let position = element.absolute_position();
        let size = element.size();
        assert!(
            position.x >= 0.0
                && position.y >= 0.0
                && position.x + size.width <= 920.5
                && position.y + size.height <= 600.5,
            "{name} clips outside the 920x600 window: {position:?} {size:?}"
        );
    }
    assert!(
        search.absolute_position().y + search.size().height <= cancel.absolute_position().y,
        "the search field must not overlap the dialog footer"
    );

    for name in ["Firefox", "Zen Browser"] {
        let choice = default_apps_app_choice(&app, name)
            .unwrap_or_else(|| panic!("choice {name:?} is missing at the minimum window"));
        let position = choice.absolute_position();
        let size = choice.size();
        assert!(
            position.x >= 0.0
                && position.y >= 0.0
                && position.x + size.width <= 920.5
                && position.y + size.height <= 600.5,
            "choice {name:?} clips outside the 920x600 window: {position:?} {size:?}"
        );
    }
}

#[test]
fn default_apps_chooser_writes_all_web_mimes() {
    let app = default_apps_app("default-apps-all-web-mimes");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);
    open_web_chooser(&app);
    choose_default_app(&app, "Firefox");

    let bytes = std::fs::read(default_apps_list_path(&app)).unwrap();
    let list = vespera::mimeapps::MimeAppsList::parse(&bytes);
    for mime in [
        "text/html",
        "application/xhtml+xml",
        "x-scheme-handler/http",
        "x-scheme-handler/https",
        "x-scheme-handler/chrome",
    ] {
        assert_eq!(
            list.default_for(mime),
            Some("firefox.desktop"),
            "choosing a Web browser must write {mime} too"
        );
    }
}

#[test]
fn default_apps_initial_section_loads() {
    let roots = support::XdgRoots::new("default-apps-initial");
    write_synthetic_desktop(
        &roots.data_home().join("applications"),
        "zen.desktop",
        "Zen Browser",
        &["text/html"],
        &[],
    );
    std::fs::write(roots.config_home().join("mimeapps.list"), DEFAULT_APPS_LIST).unwrap();
    let app = TestApp::new_in_section_with_xdg(
        "default-apps-initial",
        "[appearance]\nrounded_corners = false\n",
        SCHEMA,
        "default_apps",
        roots,
    );
    settle(300);

    assert_eq!(app.ui.get_page_title().as_str(), "Default Apps");
    set_window_size(&app, 1180, 1600);
    settle(300);
    assert!(
        default_apps_row_shows(&app, "Web browser", "Zen Browser"),
        "the initial section must load the rows and current default"
    );
    assert!(
        app.find_button_opt("Choose default Web browser").is_some(),
        "the initial section must mount the category controls"
    );
}

#[test]
fn default_apps_available_with_packaged_config() {
    let app = TestApp::new_discovered(
        "default-apps-packaged",
        None,
        Some("[appearance]\nrounded_corners = false\n"),
        SCHEMA,
        false,
    );
    assert!(
        !app.ui.get_editing_enabled(),
        "the packaged Umbriel config must stay read-only"
    );
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    assert_eq!(app.ui.get_page_title().as_str(), "Default Apps");
    let choose = app.find_button("Choose default Web browser");
    assert_eq!(
        choose.accessible_enabled(),
        Some(true),
        "Default Apps must stay editable with a read-only Umbriel config"
    );
    open_web_chooser(&app);
    choose_default_app(&app, "Firefox");
    assert!(
        default_apps_row_shows(&app, "Web browser", "Firefox"),
        "the read-only Umbriel config must not block the mimeapps save"
    );

    app.click_sidebar("Appearance");
    settle(300);
    assert_eq!(app.ui.get_page_title().as_str(), "Appearance");
    assert!(
        !app.ui.get_editing_enabled(),
        "the Umbriel settings page must remain read-only"
    );
    assert!(
        find_accessible_text(&app, "Rounded Corners").is_some(),
        "the read-only page must still render its rows"
    );
    let toggles = ElementQuery::from_root(&app.ui)
        .match_accessible_role(AccessibleRole::Switch)
        .match_accessible_label("Rounded Corners")
        .find_all();
    assert!(
        toggles.is_empty(),
        "a read-only config must not render an editable switch"
    );
}

#[test]
fn default_apps_row_current_fallback() {
    {
        let app = default_apps_app("default-apps-current-uninstalled");
        let apps = SyntheticApps::install(&app);
        add_default_apps_web_apps(&apps);
        seed_default_apps_list(&app, "[Default Applications]\ntext/html=ghost.desktop;\n");
        open_default_apps(&app);

        assert!(
            default_apps_row_shows(&app, "Web browser", "ghost.desktop"),
            "an installed-choices row with an uninstalled default must show the raw ID"
        );
        assert!(
            !default_apps_row_shows(&app, "Web browser", "Not set"),
            "an uninstalled current default must not read Not set"
        );
    }

    {
        let app = default_apps_app("default-apps-current-no-mime");
        let apps = SyntheticApps::install(&app);
        add_default_apps_web_apps(&apps);
        apps.add("viewer.desktop", "Viewer", &[], &[]);
        seed_default_apps_list(&app, "[Default Applications]\ntext/html=viewer.desktop;\n");
        open_default_apps(&app);

        assert!(
            default_apps_row_shows(&app, "Web browser", "Viewer"),
            "an installed default that does not advertise the MIME must still show its name"
        );
        assert!(
            !default_apps_row_shows(&app, "Web browser", "Not set"),
            "a configured current default must not read Not set because choices exist"
        );
    }
}

#[test]
fn default_apps_no_apps_does_not_show_false_discovery_card() {
    let app = default_apps_app("default-apps-empty-discovery");
    let _apps = SyntheticApps::install(&app);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);

    assert!(
        find_accessible_text(&app, "No installed applications support this type.").is_some(),
        "each category without applications must state the per-row reason"
    );
    assert!(
        find_accessible_text_containing(
            &app,
            "could not discover any installed desktop applications"
        )
        .is_none(),
        "a loaded empty page must not show the false discovery card"
    );
    assert!(
        find_accessible_text(&app, "No default applications found").is_none(),
        "the page-level discovery card must stay hidden while ten rows are loaded"
    );
    if let Some(refresh) = app.find_button_opt("Refresh") {
        let label = refresh.accessible_label().unwrap_or_default();
        let label = label.to_lowercase();
        assert!(
            !label.contains("discover") && !label.contains("application"),
            "the header Refresh must not claim to fix application discovery: {label:?}"
        );
    }
}

fn dispatch_backtab(app: &TestApp) {
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed {
            text: slint::platform::Key::Backtab.into(),
        });
}

#[test]
fn default_apps_chooser_tab_backtab_and_return_focus() {
    let app = default_apps_app("default-apps-chooser-focus");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    let before = std::fs::read(default_apps_list_path(&app)).unwrap();
    open_default_apps(&app);
    open_web_chooser(&app);

    // Search holds focus on open. Backtab wraps to Cancel and forward Tab brings
    // it back; a typed key proves the search field owns focus again.
    dispatch_backtab(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_some(),
        "Backtab must not close the chooser"
    );
    dispatch_tab(&app);
    settle(300);
    app.ui
        .window()
        .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: "z".into() });
    settle(300);
    assert!(
        default_apps_has_app_choice(&app, "Zen Browser"),
        "Tab from Cancel must return focus to Search"
    );
    assert!(
        !default_apps_has_app_choice(&app, "Firefox"),
        "the typed key must filter through the search field"
    );
    app.find_button("Clear the application search")
        .invoke_accessible_default_action();
    settle(300);

    // Backtab reaches Cancel, and Return activates it without saving.
    dispatch_backtab(&app);
    settle(300);
    dispatch_enter(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_none(),
        "Backtab then Return must activate Cancel and close the chooser"
    );
    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        before,
        "Cancel must leave the list unchanged"
    );

    // Reopen: forward Tab reaches the first visible choice, and Return selects it.
    open_web_chooser(&app);
    dispatch_tab(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_some(),
        "Tab from Search must keep the chooser open"
    );
    dispatch_enter(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_none(),
        "Tab then Return must activate the first choice and close the chooser"
    );
    let saved = std::fs::read_to_string(default_apps_list_path(&app)).unwrap();
    assert!(
        saved.contains("text/html=firefox.desktop;"),
        "the first sorted choice is Firefox: {saved}"
    );

    // The save returns focus to the invoking Choose button, so Return reopens.
    dispatch_enter(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_some(),
        "focus must return to the category's Choose button after the save"
    );
    dispatch_escape(&app);
    settle(300);
    assert!(
        app.find_text_input_opt("Search applications").is_none(),
        "Escape must close the reopened chooser"
    );
}

#[test]
fn default_apps_invalid_choice_leaves_the_file_untouched() {
    let app = default_apps_app("default-apps-invalid-choice");
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);
    let before = std::fs::read(default_apps_list_path(&app)).unwrap();

    app.ui
        .invoke_choose_default_app("web".into(), "foo;bar.desktop".into());
    settle(300);

    assert_eq!(
        std::fs::read(default_apps_list_path(&app)).unwrap(),
        before,
        "an invalid choice must not write the list"
    );
    assert!(
        default_apps_reports(&app, "Could not set Web browser"),
        "an invalid choice must surface a page error: error {:?}",
        app.ui.get_error_message()
    );
    assert!(
        default_apps_row_shows(&app, "Web browser", "Zen Browser"),
        "the row must keep the previous default after a rejected choice"
    );
}

#[test]
fn default_apps_keeps_a_global_error_banner_across_choose_and_undo() {
    let state = TestApp::reserve_state("default-apps-global-error");
    let original = b"[appearance]\nrounded_corners = false\n".to_vec();
    let published = b"[appearance]\nrounded_corners = true\n".to_vec();
    let hand_edit = "[appearance]\nrounded_corners = false\n# hand edit\n";
    let app = TestApp::with_seeded_state(
        state,
        hand_edit,
        SCHEMA,
        RECOVERY_INVALID,
        &[],
        |state_root, config_path| {
            write_save_marker(
                state_root,
                config_path,
                vec![(config_path, original.clone(), published.clone())],
            );
        },
    );
    assert!(
        !app.ui.get_error_message().is_empty(),
        "the conflict seed must produce a global error"
    );
    assert!(
        find_accessible_text_containing(&app, "Could not make that change").is_some(),
        "the global error banner must be visible before Default Apps opens"
    );

    let _config_home = DefaultAppsConfigHome::install(&app);
    let apps = SyntheticApps::install(&app);
    add_default_apps_web_apps(&apps);
    seed_default_apps_list(&app, DEFAULT_APPS_LIST);
    open_default_apps(&app);
    assert!(
        find_accessible_text_containing(&app, "Could not make that change").is_some(),
        "opening Default Apps must not clear the global error banner"
    );

    // A page-local failure is the only error the page may replace.
    app.ui
        .invoke_choose_default_app("web".into(), "foo;bar.desktop".into());
    settle(300);
    assert!(
        app.ui
            .get_error_message()
            .contains("Could not set Web browser"),
        "the invalid choice must surface a page error: {:?}",
        app.ui.get_error_message()
    );

    // A successful save clears the page-local error but must leave the global
    // Umbriel error untouched.
    open_web_chooser(&app);
    choose_default_app(&app, "Firefox");
    assert!(
        default_apps_row_shows(&app, "Web browser", "Firefox"),
        "the successful choice must update the row"
    );
    let after_choose = app.ui.get_error_message();
    assert!(
        after_choose.contains("save marker is kept"),
        "a successful Default Apps save must preserve the unrelated global error: {after_choose:?}"
    );
    assert!(
        !after_choose.contains("Could not set Web browser"),
        "a successful save must clear only the page-local error: {after_choose:?}"
    );
    assert!(
        find_accessible_text_containing(&app, "Could not make that change").is_some(),
        "the global banner must still be visible after the save"
    );

    // Undo's successful restore must preserve the same global error.
    default_apps_undo_button(&app).invoke_accessible_default_action();
    settle(300);
    let after_undo = app.ui.get_error_message();
    assert!(
        after_undo.contains("save marker is kept"),
        "a successful Default Apps undo must preserve the unrelated global error: {after_undo:?}"
    );
    assert!(
        find_accessible_text_containing(&app, "Could not make that change").is_some(),
        "the global banner must still be visible after undo"
    );
}
