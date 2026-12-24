use agent_ui::thread_metadata_store::{ThreadMetadata, ThreadMetadataStore};
use agent_ui::{Agent, AgentPanel, AgentThreadSource};
use editor::{Editor, EditorElement, EditorStyle};
use gpui::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, FocusHandle, Focusable, Pixels,
    Render, SharedString, Stateful, Subscription, TextStyle, WeakEntity, Window, px,
};
use settings::Settings as _;
use theme_settings::ThemeSettings;
use ui::prelude::*;
use workspace::{
    MultiWorkspace, Sidebar as WorkspaceSidebar, SidebarEvent, SidebarSide, Workspace, noah_palette,
};

const RAIL_WIDTH: f32 = 90.;
const LIST_WIDTH: f32 = 272.;
const RECENT_LIMIT: usize = 12;

/// noah's home sidebar: the rooms rail on the window's edge, then the
/// threads. It replaces the stock threads list so the window reads as one
/// calm place to talk to shepherd, with every room one click away.
pub struct NoahHome {
    multi_workspace: WeakEntity<MultiWorkspace>,
    focus_handle: FocusHandle,
    search_editor: Entity<Editor>,
    observed_workspace: Option<(EntityId, Subscription)>,
}

impl NoahHome {
    pub fn new(
        multi_workspace: WeakEntity<MultiWorkspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(store) = ThreadMetadataStore::try_global(cx) {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
        }
        let search_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("search threads", window, cx);
            editor
        });
        cx.subscribe(&search_editor, |_, _, event, cx| {
            if let editor::EditorEvent::BufferEdited = event {
                cx.notify();
            }
        })
        .detach();
        // The rail shows which room is open, so it redraws whenever the
        // window's active workspace changes or opens a different room. The
        // multi-workspace observes this sidebar and notifies itself in turn,
        // so redrawing on every one of its notifications would loop forever.
        if let Some(multi_workspace) = multi_workspace.upgrade() {
            cx.observe(&multi_workspace, |this, _, cx| {
                if this.observe_active_workspace(cx) {
                    cx.notify();
                }
            })
            .detach();
        }
        let mut this = Self {
            multi_workspace,
            focus_handle: cx.focus_handle(),
            search_editor,
            observed_workspace: None,
        };
        this.observe_active_workspace(cx);
        this
    }

    /// Returns whether the active workspace changed since the last call.
    fn observe_active_workspace(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(workspace) = self.workspace(cx) else {
            return false;
        };
        if self
            .observed_workspace
            .as_ref()
            .is_some_and(|(id, _)| *id == workspace.entity_id())
        {
            return false;
        }
        let subscription = cx.observe(&workspace, |_, _, cx| cx.notify());
        self.observed_workspace = Some((workspace.entity_id(), subscription));
        true
    }

    fn workspace(&self, cx: &App) -> Option<Entity<Workspace>> {
        self.multi_workspace
            .upgrade()
            .map(|multi_workspace| multi_workspace.read(cx).workspace().clone())
    }

    fn agent_panel(&self, window: &mut Window, cx: &mut App) -> Option<Entity<AgentPanel>> {
        let workspace = self.workspace(cx)?;
        workspace.update(cx, |workspace, cx| {
            let panel = workspace.panel::<AgentPanel>(cx)?;
            workspace.focus_panel::<AgentPanel>(window, cx);
            Some(panel)
        })
    }

    fn open_thread(&self, metadata: &ThreadMetadata, window: &mut Window, cx: &mut App) {
        if metadata.folder_paths().paths().len() == 1 {
            agent_ui::open_thread_in_its_room(metadata.clone(), cx).detach_and_log_err(cx);
            return;
        }
        let Some(panel) = self.agent_panel(window, cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.load_agent_thread(
                Agent::from(metadata.agent_id.clone()),
                metadata.thread_id,
                Some(metadata.folder_paths().clone()),
                metadata.title.clone(),
                true,
                AgentThreadSource::Sidebar,
                window,
                cx,
            );
        });
    }

    /// The most recent threads, or, while something is typed in the search
    /// box, every thread whose title contains it.
    fn threads(&self, query: &str, cx: &App) -> Vec<ThreadMetadata> {
        let Some(store) = ThreadMetadataStore::try_global(cx) else {
            return Vec::new();
        };
        let query = query.trim().to_lowercase();
        let mut threads: Vec<ThreadMetadata> = store
            .read(cx)
            .entries()
            .filter(|thread| !thread.archived && !thread.is_draft())
            .filter(|thread| {
                query.is_empty() || thread.display_title().to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
        if query.is_empty() {
            threads.truncate(RECENT_LIMIT);
        }
        threads
    }

    /// Which room a thread was started in, for the tag on its row: a talk
    /// room by its name, a code project by its folder's name.
    fn room_name(thread: &ThreadMetadata) -> Option<SharedString> {
        let paths = thread.folder_paths().paths();
        let [folder] = paths else {
            return None;
        };
        let rooms = [
            (paths::chat_directory(), "chat"),
            (paths::pages_directory(), "pages"),
            (paths::search_directory(), "search"),
            (paths::board_directory(), "board"),
            (paths::ledger_directory(), "ledger"),
            (paths::reading_directory(), "reading"),
        ];
        if let Some((_, name)) = rooms.iter().find(|(directory, _)| directory == folder) {
            return Some(SharedString::new_static(name));
        }
        folder
            .file_name()
            .map(|name| SharedString::from(name.to_string_lossy().to_string()))
    }

    fn row(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        h_flex()
            .id(id)
            .w_full()
            .flex_none()
            .h(px(36.))
            .px(px(12.75))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(15.))
            .text_color(noah_palette::ink())
            .hover(|style| {
                style
                    .bg(noah_palette::hover_background())
                    .text_color(noah_palette::hover_text())
            })
            .child(div().min_w_0().truncate().child(label.into()))
    }

    fn section(label: &'static str) -> impl IntoElement {
        div()
            .px(px(12.))
            .pt(px(19.))
            .pb(px(6.))
            .text_size(px(11.85))
            .text_color(noah_palette::section())
            .child(label)
    }

    fn render_search(&self, cx: &App) -> impl IntoElement {
        let settings = ThemeSettings::get_global(cx);
        let text_style = TextStyle {
            color: noah_palette::search_text(),
            font_family: settings.ui_font.family.clone(),
            font_features: settings.ui_font.features.clone(),
            font_fallbacks: settings.ui_font.fallbacks.clone(),
            font_size: px(15.).into(),
            font_weight: settings.ui_font.weight,
            line_height: relative(1.3),
            ..Default::default()
        };
        h_flex()
            .w_full()
            .h(px(36.))
            .px(px(12.75))
            .gap(px(8.))
            .rounded(px(7.))
            .bg(noah_palette::search_background())
            .child(
                Icon::new(IconName::RoomSearch)
                    .size(IconSize::Custom(rems_from_px(17_f32)))
                    .color(Color::Custom(noah_palette::glyph())),
            )
            .child(div().flex_1().min_w_0().child(EditorElement::new(
                &self.search_editor,
                EditorStyle {
                    background: noah_palette::search_background(),
                    local_player: cx.theme().players().local(),
                    text: text_style,
                    ..Default::default()
                },
            )))
    }
}

impl Focusable for NoahHome {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<SidebarEvent> for NoahHome {}

impl WorkspaceSidebar for NoahHome {
    fn width(&self, _cx: &App) -> Pixels {
        px(RAIL_WIDTH + LIST_WIDTH)
    }

    fn set_width(&mut self, _width: Option<Pixels>, _cx: &mut Context<Self>) {}

    fn has_notifications(&self, _cx: &App) -> bool {
        false
    }

    fn side(&self, _cx: &App) -> SidebarSide {
        SidebarSide::Left
    }
}

impl Render for NoahHome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search_editor.read(cx).text(cx);
        let searching = !query.trim().is_empty();
        let threads = self.threads(&query, cx);
        let rail: Option<AnyElement> = self.workspace(cx).map(|workspace| {
            workspace.update(cx, |workspace, cx| {
                workspace.render_room_rail(window, cx).into_any_element()
            })
        });

        // Each pin is a saved asherin.chat agent; its file in the chat
        // agents folder holds its instructions and, optionally, its model.
        let pins = [
            ("home-pin-aureon", "aureon"),
            ("home-pin-axrlen", "axrlen"),
            ("home-pin-zophiel", "zophiel"),
        ];

        let list =
            v_flex()
                .id("noah-home-list")
                .w(px(LIST_WIDTH))
                .h_full()
                .flex_none()
                .overflow_y_scroll()
                .pt(px(16.5))
                .px(px(11.7))
                .pb(px(7.5))
                .child(
                    div()
                        .px(px(11.))
                        .pt(px(6.))
                        .pb(px(23.))
                        .text_size(px(23.25))
                        .text_color(noah_palette::title())
                        .child("noah"),
                )
                .child(self.render_search(cx))
                .when(!searching, |this| {
                    this.child(Self::section("pinned"))
                        .children(pins.into_iter().map(|(id, agent)| {
                            Self::row(id, agent).on_click(move |_, window, cx| {
                                window.dispatch_action(
                                    Box::new(zed_actions::OpenAsherinChatAgent {
                                        agent: agent.to_string(),
                                    }),
                                    cx,
                                )
                            })
                        }))
                })
                .child(Self::section(if searching { "threads" } else { "recents" }))
                .when(threads.is_empty(), |this| {
                    this.child(
                        div()
                            .px(px(12.75))
                            .text_size(px(13.))
                            .text_color(noah_palette::section())
                            .child(if searching {
                                "no threads match"
                            } else {
                                "no threads yet"
                            }),
                    )
                })
                .children(threads.into_iter().enumerate().map(|(index, thread)| {
                    let title = thread.display_title();
                    let room = Self::room_name(&thread);
                    Self::row(("home-thread", index), title)
                        .gap_2()
                        .when_some(room, |row, room| {
                            row.child(
                                div()
                                    .ml_auto()
                                    .flex_none()
                                    .text_size(px(11.85))
                                    .text_color(noah_palette::section())
                                    .child(room),
                            )
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_thread(&thread, window, cx)
                        }))
                }));

        h_flex()
            .id("noah-home")
            .track_focus(&self.focus_handle)
            .h_full()
            .bg(noah_palette::window())
            .children(rail)
            .child(list)
    }
}
