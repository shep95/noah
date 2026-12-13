use agent_client_protocol::schema::v1 as acp;
use agent_ui::thread_metadata_store::{ThreadMetadata, ThreadMetadataStore};
use agent_ui::{Agent, AgentInitialContent, AgentPanel, AgentThreadSource};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Render, SharedString, Stateful,
    WeakEntity, Window, px,
};
use ui::prelude::*;
use ui::{Divider, Tooltip};
use workspace::{
    MultiWorkspace, Room, Sidebar as WorkspaceSidebar, SidebarEvent, SidebarSide, Workspace,
};

const RAIL_WIDTH: f32 = 56.;
const LIST_WIDTH: f32 = 248.;
const RECENT_LIMIT: usize = 12;

/// noah's home sidebar: the icon rail on the window's edge, then the chats.
/// It replaces the stock threads list so the window reads as one calm place
/// to talk to shepherd, with every room one click away.
pub struct NoahHome {
    multi_workspace: WeakEntity<MultiWorkspace>,
    focus_handle: FocusHandle,
}

impl NoahHome {
    pub fn new(multi_workspace: WeakEntity<MultiWorkspace>, cx: &mut Context<Self>) -> Self {
        if let Some(store) = ThreadMetadataStore::try_global(cx) {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
        }
        Self {
            multi_workspace,
            focus_handle: cx.focus_handle(),
        }
    }

    fn workspace(&self, cx: &App) -> Option<Entity<Workspace>> {
        self.multi_workspace
            .upgrade()
            .map(|multi_workspace| multi_workspace.read(cx).workspace().clone())
    }

    fn enter_room(&self, room: Room, window: &mut Window, cx: &mut App) {
        if let Some(workspace) = self.workspace(cx) {
            workspace.update(cx, |workspace, cx| workspace.enter_room(room, window, cx));
        }
    }

    fn agent_panel(&self, window: &mut Window, cx: &mut App) -> Option<Entity<AgentPanel>> {
        let workspace = self.workspace(cx)?;
        workspace.update(cx, |workspace, cx| {
            let panel = workspace.panel::<AgentPanel>(cx)?;
            workspace.focus_panel::<AgentPanel>(window, cx);
            Some(panel)
        })
    }

    fn new_chat(&self, prefill: Option<&'static str>, window: &mut Window, cx: &mut App) {
        let Some(panel) = self.agent_panel(window, cx) else {
            return;
        };
        panel.update(cx, |panel, cx| match prefill {
            Some(text) => {
                panel.new_thread_with_content(
                    AgentInitialContent::ContentBlock {
                        blocks: vec![acp::ContentBlock::Text(acp::TextContent::new(text))],
                        auto_submit: false,
                    },
                    window,
                    cx,
                );
            }
            None => panel.new_thread(&agent_ui::NewThread, window, cx),
        });
    }

    fn open_thread(&self, metadata: &ThreadMetadata, window: &mut Window, cx: &mut App) {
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

    fn recent_threads(&self, cx: &App) -> Vec<ThreadMetadata> {
        let Some(store) = ThreadMetadataStore::try_global(cx) else {
            return Vec::new();
        };
        let mut threads: Vec<ThreadMetadata> = store
            .read(cx)
            .entries()
            .filter(|thread| !thread.archived && !thread.is_draft())
            .cloned()
            .collect();
        threads.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        threads.truncate(RECENT_LIMIT);
        threads
    }

    fn project_names(&self, cx: &App) -> Vec<SharedString> {
        let Some(workspace) = self.workspace(cx) else {
            return Vec::new();
        };
        workspace
            .read(cx)
            .project()
            .read(cx)
            .visible_worktrees(cx)
            .map(|worktree| SharedString::from(worktree.read(cx).root_name_str().to_string()))
            .collect()
    }

    fn rail_button(
        id: &'static str,
        icon: IconName,
        label: &'static str,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        IconButton::new(id, icon)
            .icon_size(IconSize::Small)
            .icon_color(Color::Muted)
            .size(ButtonSize::Large)
            .tooltip(Tooltip::text(label))
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
    }

    fn row(
        id: impl Into<ElementId>,
        icon: Option<IconName>,
        label: impl Into<SharedString>,
        cx: &App,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors();
        h_flex()
            .id(id)
            .w_full()
            .h(px(32.))
            .px_2p5()
            .gap_2p5()
            .rounded_lg()
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .when_some(icon, |this, icon| {
                this.child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            })
            .child(Label::new(label.into()).truncate())
    }

    fn section(label: &'static str) -> impl IntoElement {
        div().px_2p5().pt_4().pb_1().child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border_variant = cx.theme().colors().border_variant;
        let background = cx.theme().colors().background;
        let recents = self.recent_threads(cx);
        let projects = self.project_names(cx);

        let rail = v_flex()
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .items_center()
            .py_3()
            .gap_1()
            .border_r_1()
            .border_color(border_variant)
            .child(Self::rail_button("home-shepherd", IconName::ZedAgent, "shepherd", |this, window, cx| this.enter_room(Room::Shepherd, window, cx), cx))
            .child(Self::rail_button("home-files", IconName::Folder, "files", |this, window, cx| this.enter_room(Room::Files, window, cx), cx))
            .child(Self::rail_button("home-write", IconName::Pencil, "write", |this, window, cx| this.enter_room(Room::Write, window, cx), cx))
            .child(Self::rail_button("home-changes", IconName::GitBranch, "changes", |this, window, cx| this.enter_room(Room::Changes, window, cx), cx))
            .child(Self::rail_button("home-terminal", IconName::Terminal, "terminal", |this, window, cx| this.enter_room(Room::Terminal, window, cx), cx))
            .child(Self::rail_button("home-browser", IconName::ToolWeb, "browser", |this, window, cx| this.enter_room(Room::Browser, window, cx), cx))
            .child(Self::rail_button("home-mission", IconName::ListTodo, "mission control", |this, window, cx| this.enter_room(Room::Mission, window, cx), cx))
            .child(Self::rail_button("home-device", IconName::Lock, "device", |this, window, cx| this.enter_room(Room::Device, window, cx), cx))
            .child(div().flex_1())
            .child(Self::rail_button("home-donate", IconName::Sparkle, "donate", |this, window, cx| {
                if let Some(workspace) = this.workspace(cx) {
                    workspace.update(cx, |workspace, cx| workspace.open_donate(window, cx));
                }
            }, cx))
            .child(Self::rail_button("home-settings", IconName::Settings, "settings", |_, window, cx| {
                window.dispatch_action(Box::new(zed_actions::OpenSettings), cx);
            }, cx));

        let list = v_flex()
            .w(px(LIST_WIDTH))
            .h_full()
            .flex_none()
            .px_3()
            .pt_4()
            .gap_0p5()
            .child(
                h_flex()
                    .px_2p5()
                    .pb_3()
                    .gap_1p5()
                    .child(Label::new("noah").size(LabelSize::Large))
                    .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted)),
            )
            .child(Self::row("home-new-chat", Some(IconName::Pencil), "new chat", cx).on_click(cx.listener(|this, _, window, cx| this.new_chat(None, window, cx))))
            .child(Self::row("home-shepherd-row", Some(IconName::ZedAgent), "shepherd", cx).on_click(cx.listener(|this, _, window, cx| this.enter_room(Room::Shepherd, window, cx))))
            .child(Self::section("pinned"))
            .child(Self::row("home-pin-aureon", None, "aureon", cx).on_click(cx.listener(|this, _, window, cx| this.new_chat(Some("aureon: "), window, cx))))
            .child(Self::row("home-pin-axrlen", None, "axrlen", cx).on_click(cx.listener(|this, _, window, cx| this.new_chat(Some("@axrlen "), window, cx))))
            .child(Self::row("home-pin-zophiel", None, "zophiel", cx).on_click(cx.listener(|this, _, window, cx| this.new_chat(Some("zophiel: observe "), window, cx))))
            .child(Self::section("projects"))
            .children(projects.into_iter().enumerate().map(|(index, name)| {
                Self::row(("home-project", index), Some(IconName::Folder), name, cx)
                    .on_click(cx.listener(|this, _, window, cx| this.enter_room(Room::Files, window, cx)))
            }))
            .child(Self::section("recents"))
            .when(recents.is_empty(), |this| {
                this.child(
                    div().px_2p5().child(
                        Label::new("no chats yet")
                            .size(LabelSize::Small)
                            .color(Color::Disabled),
                    ),
                )
            })
            .children(recents.into_iter().enumerate().map(|(index, thread)| {
                let title = thread.display_title();
                Self::row(("home-recent", index), None, title, cx).on_click(cx.listener(
                    move |this, _, window, cx| this.open_thread(&thread, window, cx),
                ))
            }));

        h_flex()
            .id("noah-home")
            .track_focus(&self.focus_handle)
            .h_full()
            .bg(background)
            .child(rail)
            .child(list)
            .child(Divider::vertical().color(ui::DividerColor::BorderVariant))
    }
}
