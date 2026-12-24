use gpui::StyledImage as _;
use gpui::{
    Action, App, Context, Div, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    actions, div, px,
};
use settings::Settings as _;
use ui::{ButtonLike, IconButton, IconName, IconSize, Tooltip, prelude::*};

use crate::{QuietMode, Workspace, noah_palette};

actions!(
    workspace,
    [
        /// Closes every side room and returns to the code.
        EnterWriteRoom,
        /// Opens shepherd, the agent, and closes the other rooms.
        EnterShepherdRoom,
        /// Opens the project files and closes the other rooms.
        EnterFilesRoom,
        /// Opens the git changes and closes the other rooms.
        EnterChangesRoom,
        /// Opens the terminal and closes the other rooms.
        EnterTerminalRoom,
        /// Opens the browser shepherd shares with you and closes the other rooms.
        EnterBrowserRoom,
        /// Opens mission control, where shepherd's work is supervised.
        EnterMissionRoom,
        /// Opens the device room: this computer's security and health.
        EnterDeviceRoom,
        /// Shows how to support noah with a bitcoin donation.
        OpenDonate,
    ]
);

/// Badges the agent panel reports through `Panel::icon_label`, so the rail can
/// show whether shepherd is busy or needs a decision without depending on it.
pub const SHEPHERD_WORKING: &str = "working";
pub const SHEPHERD_AWAITING_APPROVAL: &str = "awaiting approval";

/// The places a person works in noah. Only one is open at a time, so the
/// window reads as a room you are standing in rather than a wall of panels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Room {
    Write,
    Shepherd,
    Files,
    Changes,
    Terminal,
    Browser,
    Mission,
    Device,
}

impl Room {
    const ALL: [Room; 8] = [
        Room::Write,
        Room::Shepherd,
        Room::Files,
        Room::Changes,
        Room::Terminal,
        Room::Browser,
        Room::Mission,
        Room::Device,
    ];

    // Must match each panel's `Panel::persistent_name`.
    fn panel_name(self) -> Option<&'static str> {
        match self {
            Room::Write => None,
            Room::Shepherd => Some("AgentPanel"),
            Room::Files => Some("Project Panel"),
            Room::Changes => Some("GitPanel"),
            Room::Terminal => Some("TerminalPanel"),
            Room::Browser => Some("BrowserPanel"),
            Room::Mission => Some("MissionControlPanel"),
            Room::Device => Some("DevicePanel"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Room::Write => "write",
            Room::Shepherd => "shepherd",
            Room::Files => "files",
            Room::Changes => "changes",
            Room::Terminal => "terminal",
            Room::Browser => "browser",
            Room::Mission => "mission control",
            Room::Device => "device",
        }
    }

    fn action(self) -> Box<dyn Action> {
        match self {
            Room::Write => Box::new(EnterWriteRoom),
            Room::Shepherd => Box::new(EnterShepherdRoom),
            Room::Files => Box::new(EnterFilesRoom),
            Room::Changes => Box::new(EnterChangesRoom),
            Room::Terminal => Box::new(EnterTerminalRoom),
            Room::Browser => Box::new(EnterBrowserRoom),
            Room::Mission => Box::new(EnterMissionRoom),
            Room::Device => Box::new(EnterDeviceRoom),
        }
    }
}

pub(crate) fn room_actions(div: Div, cx: &mut Context<Workspace>) -> Div {
    div.on_action(cx.listener(|workspace, _: &EnterWriteRoom, window, cx| {
        workspace.enter_room(Room::Write, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterShepherdRoom, window, cx| {
        workspace.enter_room(Room::Shepherd, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterFilesRoom, window, cx| {
        workspace.enter_room(Room::Files, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterChangesRoom, window, cx| {
        workspace.enter_room(Room::Changes, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterTerminalRoom, window, cx| {
        workspace.enter_room(Room::Terminal, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterBrowserRoom, window, cx| {
        workspace.enter_room(Room::Browser, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterMissionRoom, window, cx| {
        workspace.enter_room(Room::Mission, window, cx)
    }))
    .on_action(cx.listener(|workspace, _: &EnterDeviceRoom, window, cx| {
        workspace.enter_room(Room::Device, window, cx)
    }))
    .on_action(
        cx.listener(|workspace, _: &OpenDonate, window, cx| workspace.open_donate(window, cx)),
    )
    .on_action(cx.listener(
        |workspace, _: &zed_actions::ToggleBackgroundColors, _window, cx| {
            let adapts = crate::WorkspaceSettings::get_global(cx).wallpaper_adapts_theme;
            let fs = workspace.app_state().fs.clone();
            settings::update_settings_file(fs, cx, move |settings, _| {
                settings.workspace.wallpaper_adapts_theme = Some(!adapts);
            });
        },
    ))
    .on_action(
        cx.listener(|workspace, _: &zed_actions::ToggleFocusMode, _window, cx| {
            workspace.toggle_quiet_mode(QuietMode::Focus, cx)
        }),
    )
    .on_action(cx.listener(
        |workspace, _: &zed_actions::ToggleSilentMode, _window, cx| {
            workspace.toggle_quiet_mode(QuietMode::Silent, cx)
        },
    ))
    .on_action(
        cx.listener(|workspace, _: &zed_actions::ToggleOffline, _window, cx| {
            let offline = crate::OfflineMode::is_on(cx);
            let fs = workspace.app_state().fs.clone();
            settings::update_settings_file(fs, cx, move |settings, _| {
                settings.agent.get_or_insert_default().offline = Some(!offline);
            });
        }),
    )
    .on_action(
        cx.listener(|workspace, _: &noah_capture::TakeScreenshot, window, cx| {
            workspace.take_screenshot(window, cx)
        }),
    )
    .on_action(cx.listener(
        |workspace, _: &noah_capture::DownloadProjectZip, _window, cx| {
            workspace.download_project_zip(cx)
        },
    ))
    .on_action(
        cx.listener(|workspace, _: &noah_capture::DownloadFile, _window, cx| {
            workspace.download_active_file(cx)
        }),
    )
    .on_action(cx.listener(
        |workspace, _: &noah_capture::ToggleScreenRecording, window, cx| {
            workspace.toggle_screen_recording(window, cx)
        },
    ))
    .on_action(cx.listener(
        |workspace, _: &noah_capture::ToggleCameraInRecordings, _window, cx| {
            workspace.toggle_camera_in_recordings(cx)
        },
    ))
}

struct CaptureNotification;

/// AI providers whose API key has stopped working, with why. Kept here so the
/// rail can flag them without knowing about AI providers.
struct KeyAlerts(Vec<(SharedString, SharedString)>);

impl gpui::Global for KeyAlerts {}

pub fn set_key_alerts(alerts: Vec<(SharedString, SharedString)>, cx: &mut App) {
    let changed = cx
        .try_global::<KeyAlerts>()
        .is_none_or(|current| current.0 != alerts);
    if changed {
        cx.set_global(KeyAlerts(alerts));
        cx.refresh_windows();
    }
}

/// What's wrong with noah's own updates, when something is: kept here, like
/// the key alerts, so the rail can flag it without knowing about updates.
struct UpdateAlert(Option<SharedString>);

impl gpui::Global for UpdateAlert {}

pub fn set_update_alert(alert: Option<SharedString>, cx: &mut App) {
    let changed = cx
        .try_global::<UpdateAlert>()
        .is_none_or(|current| current.0 != alert);
    if changed {
        cx.set_global(UpdateAlert(alert));
        cx.refresh_windows();
    }
}

/// Where the studio page can reach noah to chat with the keys saved here.
#[derive(Clone)]
pub struct StudioBridgeAddress {
    pub url: String,
    pub token: String,
}

struct StudioBridge {
    start: fn(&mut App) -> anyhow::Result<StudioBridgeAddress>,
    address: Option<StudioBridgeAddress>,
}

impl gpui::Global for StudioBridge {}

/// The bridge is started by whoever knows about AI providers, and only once
/// the studio is first opened, so no port is open until then.
pub fn set_studio_bridge(start: fn(&mut App) -> anyhow::Result<StudioBridgeAddress>, cx: &mut App) {
    cx.set_global(StudioBridge {
        start,
        address: None,
    });
}

fn studio_bridge_address(cx: &mut App) -> Option<StudioBridgeAddress> {
    let bridge = cx.try_global::<StudioBridge>()?;
    if let Some(address) = &bridge.address {
        return Some(address.clone());
    }
    let start = bridge.start;
    match start(cx) {
        Ok(address) => {
            cx.global_mut::<StudioBridge>().address = Some(address.clone());
            Some(address)
        }
        Err(error) => {
            log::error!("the studio can't use noah's keys: {error:#}");
            None
        }
    }
}

pub fn open_studio(cx: &mut App) -> anyhow::Result<()> {
    let directory = paths::data_dir().join("studio");
    std::fs::create_dir_all(&directory)?;
    let file = directory.join("index.html");
    std::fs::write(&file, include_bytes!("noah_studio.html"))?;
    // The page reads this file to find noah. It is rewritten every time, so
    // a page left from an earlier run never points at an old port.
    let bridge = studio_bridge_address(cx)
        .map(|address| serde_json::json!({ "url": address.url, "token": address.token }))
        .unwrap_or(serde_json::Value::Null);
    let bridge_file = directory.join("bridge.js");
    std::fs::write(&bridge_file, format!("window.noahBridge={bridge};\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&bridge_file, std::fs::Permissions::from_mode(0o600))?;
    }
    let url = url::Url::from_file_path(file).map_err(|_| anyhow::anyhow!("invalid studio path"))?;
    cx.open_url(url.as_str());
    Ok(())
}

impl Workspace {
    fn toggle_camera_in_recordings(&mut self, cx: &mut Context<Self>) {
        let message = match noah_capture::toggle_camera(cx) {
            Ok(true) => {
                "your camera joins the next recording, as a small rounded window in the corner"
                    .to_string()
            }
            Ok(false) => "recordings are the screen only again".to_string(),
            Err(error) => format!("couldn't turn the camera on: {error:#}"),
        };
        self.show_capture_toast(message, None, cx);
    }

    fn download_active_file(&mut self, cx: &mut Context<Self>) {
        let source = self
            .active_item(cx)
            .and_then(|item| item.project_path(cx))
            .and_then(|path| self.project().read(cx).absolute_path(&path, cx));
        let Some(source) = source else {
            self.show_capture_toast(
                "open a file first; this saves a copy of the one you are looking at".to_string(),
                None,
                cx,
            );
            return;
        };
        let task = noah_capture::download_file(source, cx);
        cx.spawn(async move |workspace, cx| {
            let result = task.await;
            workspace.update(cx, |workspace, cx| match result {
                Ok(path) => workspace.show_capture_toast(
                    format!("saved to {}", path.display()),
                    Some(path),
                    cx,
                ),
                Err(error) => workspace.show_capture_toast(
                    format!("couldn't save the file: {error:#}"),
                    None,
                    cx,
                ),
            })
        })
        .detach();
    }

    fn download_project_zip(&mut self, cx: &mut Context<Self>) {
        let roots: Vec<(String, std::path::PathBuf)> = self
            .visible_worktrees(cx)
            .map(|worktree| {
                let worktree = worktree.read(cx);
                (
                    worktree.root_name().to_string(),
                    worktree.abs_path().to_path_buf(),
                )
            })
            .collect();
        let task = noah_capture::zip_project(roots, cx);
        cx.spawn(async move |workspace, cx| {
            let result = task.await;
            workspace.update(cx, |workspace, cx| match result {
                Ok(path) => workspace.show_capture_toast(
                    format!("project zipped to {}", path.display()),
                    Some(path),
                    cx,
                ),
                Err(error) => workspace.show_capture_toast(
                    format!("couldn't zip the project: {error:#}"),
                    None,
                    cx,
                ),
            })
        })
        .detach_and_log_err(cx);
    }

    fn take_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = noah_capture::take_screenshot(window, cx);
        cx.spawn(async move |workspace, cx| {
            let result = task.await;
            workspace.update(cx, |workspace, cx| match result {
                Ok(path) => workspace.show_capture_toast(
                    format!("screenshot saved to {} and copied", path.display()),
                    Some(path),
                    cx,
                ),
                Err(error) => workspace.show_capture_toast(
                    format!("couldn't take a screenshot: {error:#}"),
                    None,
                    cx,
                ),
            })
        })
        .detach_and_log_err(cx);
    }

    fn toggle_screen_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = noah_capture::toggle_recording(window, cx);
        cx.notify();
        cx.spawn(async move |workspace, cx| {
            let result = task.await;
            workspace.update(cx, |workspace, cx| {
                match result {
                    Ok(Some(path)) => workspace.show_capture_toast(
                        format!("recording saved to {}", path.display()),
                        Some(path),
                        cx,
                    ),
                    Ok(None) => {}
                    Err(error) => workspace.show_capture_toast(
                        format!("the recording didn't work: {error:#}"),
                        None,
                        cx,
                    ),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    fn show_capture_toast(
        &mut self,
        message: String,
        path: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let mut toast = crate::Toast::new(
            crate::notifications::NotificationId::unique::<CaptureNotification>(),
            message,
        );
        // Only successes fade on their own; a failure stays until it is read.
        if let Some(path) = path {
            toast = toast
                .on_click("show in folder", move |_, cx| cx.reveal_path(&path))
                .autohide();
        }
        self.show_toast(toast, cx);
    }

    /// The room whose panel is showing, or the writing room when none is.
    pub fn active_room(&self, cx: &App) -> Room {
        for dock in self.all_docks() {
            let dock = dock.read(cx);
            if !dock.is_open() {
                continue;
            }
            let Some(panel) = dock.visible_panel() else {
                continue;
            };
            let name = panel.persistent_name();
            if let Some(room) = Room::ALL
                .into_iter()
                .find(|room| room.panel_name() == Some(name))
            {
                return room;
            }
        }
        Room::Write
    }

    /// Opens `room` and closes every other one. Entering the room you are
    /// already in, or the writing room, returns focus to the code.
    pub fn enter_room(&mut self, room: Room, window: &mut Window, cx: &mut Context<Self>) {
        // In one of noah's own rooms (asherin.chat, the board...) the code
        // rooms belong to the person's project, so they lead back to it:
        // the project workspace this window showed last, in this window.
        let code_room = matches!(
            room,
            Room::Write | Room::Files | Room::Changes | Room::Terminal
        );
        if code_room && self.noah_room_folder(cx).is_some() {
            let Some(multi_workspace) = window.root::<crate::MultiWorkspace>().flatten() else {
                return;
            };
            // This workspace is mid-update, so it is skipped by handle rather
            // than read; it is a room anyway, never the project.
            let this_workspace = cx.entity_id();
            let project =
                multi_workspace
                    .read(cx)
                    .most_recent_workspace_where(cx, |workspace, cx| {
                        workspace.entity_id() != this_workspace
                            && workspace.read(cx).noah_room_folder(cx).is_none()
                    });
            if let Some(project) = project {
                // Activating reads this workspace, which is mid-update here,
                // so the switch waits for the update to finish.
                window.defer(cx, move |window, cx| {
                    multi_workspace.update(cx, |multi_workspace, cx| {
                        multi_workspace.activate(project.clone(), None, window, cx);
                    });
                    project.update(cx, |project, cx| project.enter_room(room, window, cx));
                });
                return;
            }
        }
        let already_here = self.active_room(cx) == room;
        self.leave_rooms(window, cx);
        let Some(panel_name) = room.panel_name().filter(|_| !already_here) else {
            self.focus_center_pane(window, cx);
            return;
        };

        for dock in self.all_docks().map(Clone::clone) {
            let Some(panel_index) = dock
                .read(cx)
                .panel_index_for_persistent_name(panel_name, cx)
            else {
                continue;
            };
            let panel = dock.update(cx, |dock, cx| {
                dock.activate_panel(panel_index, window, cx);
                dock.set_open(true, window, cx);
                dock.active_panel().cloned()
            });
            if let Some(panel) = panel {
                // shepherd is the room itself, so it fills the card the way
                // the code does in the write room; its zoom button still
                // puts it back beside the code.
                if room == Room::Shepherd {
                    // Dock::set_panel_zoomed would update this workspace,
                    // which is mid-update here.
                    panel.set_zoomed(true, window, cx);
                    self.zoomed = Some(panel.to_any().downgrade());
                    self.zoomed_position = Some(dock.read(cx).position());
                    cx.emit(crate::Event::ZoomChanged);
                    // The zoomed panel is drawn in a new place next frame;
                    // focusing it before then leaves the message box
                    // without the cursor.
                    let focus_handle = panel.activation_focus_handle(cx);
                    window.defer(cx, move |window, cx| focus_handle.focus(window, cx));
                }
                panel.panel_focus_handle(cx).focus(window, cx);
            }
            break;
        }
        cx.notify();
        self.serialize_workspace(window, cx);
    }

    /// Closes whichever room is open, so the tabs in the centre (the code,
    /// or settings) fill the card again.
    pub fn leave_rooms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A panel zoomed to fill the card belongs to the room being left.
        if self.zoomed_position.is_some() {
            for dock in self.all_docks().map(Clone::clone) {
                dock.update(cx, |dock, cx| dock.zoom_out(window, cx));
            }
            self.zoomed = None;
            self.zoomed_position = None;
            cx.emit(crate::Event::ZoomChanged);
        }
        self.close_all_docks(window, cx);
    }

    fn room_badge(&self, room: Room, window: &Window, cx: &App) -> Option<String> {
        let panel_name = room.panel_name()?;
        self.all_docks().into_iter().find_map(|dock| {
            let dock = dock.read(cx);
            let index = dock.panel_index_for_persistent_name(panel_name, cx)?;
            dock.panel_at(index)?.icon_label(window, cx)
        })
    }

    /// Switches `mode` on, or off again when it is already the one in force.
    pub fn toggle_quiet_mode(&mut self, mode: QuietMode, cx: &mut Context<Self>) {
        let current = crate::WorkspaceSettings::get_global(cx).quiet;
        let next = if current == mode {
            QuietMode::Off
        } else {
            mode
        };
        let fs = self.app_state().fs.clone();
        settings::update_settings_file(fs, cx, move |settings, _| {
            settings.workspace.quiet = Some(next);
        });
    }

    pub fn render_room_rail(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let quiet = crate::WorkspaceSettings::get_global(cx).quiet;
        // Focus mode keeps the rooms and the notepad and nothing else on the
        // rail; silent mode keeps the rail but takes the dots off it.
        let focus = quiet == QuietMode::Focus;
        let silent = quiet == QuietMode::Silent;
        let notices_held = self.held_notification_count() > 0 && quiet != QuietMode::Off;
        let failing_keys = cx
            .try_global::<KeyAlerts>()
            .map(|alerts| alerts.0.clone())
            .unwrap_or_default();
        let keys_failing = !failing_keys.is_empty();
        let update_alert = cx
            .try_global::<UpdateAlert>()
            .and_then(|alert| alert.0.clone())
            .filter(|_| !silent);
        let updates_failing = update_alert.is_some();
        let settings_dot = keys_failing || updates_failing || notices_held;
        let active_room = self.active_room(cx);
        let room_folder = self.noah_room_folder(cx);
        let in_noah_room = room_folder.is_some();
        let is_this_room =
            |folder: std::path::PathBuf| room_folder.as_deref() == Some(folder.as_path());
        let pages_here = is_this_room(paths::pages_directory());
        let board_here = is_this_room(paths::board_directory());
        // A tab such as the plugins page or settings is a place of its own:
        // its entry lights, and the editor doesn't, while it is in front.
        let front_tab = self.active_item(cx).and_then(|item| item.rail_entry(cx));
        let plugins_here = front_tab == Some("plugins");
        // asherin.chat, search, the ledger and reading open from the settings
        // menu, so while one of them is the room, settings is where you are.
        let settings_here =
            front_tab == Some("settings") || (in_noah_room && !pages_here && !board_here);
        let settings_text = if settings_here {
            noah_palette::selected_text()
        } else {
            noah_palette::rail_settings_text()
        };

        // The rooms that need the network say so while offline mode is on.
        let offline = crate::OfflineMode::is_on(cx);
        let room_entry =
            |room: Room, glyph: IconName, caption: &'static str, cx: &mut Context<Self>| {
                let is_active = room == active_room
                    && (!in_noah_room
                        || matches!(room, Room::Browser | Room::Mission | Room::Device))
                    && !(room == Room::Write && front_tab.is_some());
                let badge = self.room_badge(room, window, cx);
                let label = noah_i18n::t(cx, room.label());
                let tooltip_label: SharedString = match &badge {
                    Some(badge) => format!("{label} · {}", noah_i18n::t(cx, badge)).into(),
                    None if offline && room == Room::Browser => {
                        format!("{label} · needs the network, off while offline").into()
                    }
                    None => label.into(),
                };
                rail_entry(
                    room.label(),
                    glyph,
                    caption,
                    is_active,
                    badge.filter(|_| !silent),
                )
                .tooltip(move |_window, cx| {
                    Tooltip::for_action(tooltip_label.clone(), &*room.action(), cx)
                })
                .on_click(cx.listener(move |workspace, _, window, cx| {
                    workspace.enter_room(room, window, cx);
                }))
            };

        let action_entry = |id: &'static str,
                            glyph: IconName,
                            caption: &'static str,
                            is_active: bool,
                            tooltip: &'static str,
                            action: Box<dyn Action>| {
            let tooltip_action = action.boxed_clone();
            rail_entry(id, glyph, caption, is_active, None)
                .tooltip(move |_window, cx| Tooltip::for_action(tooltip, &*tooltip_action, cx))
                .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        };

        let controls = v_flex()
            .id("room-rail")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .px(px(5.))
            .py(px(6.))
            .gap(px(2.))
            .child(room_entry(Room::Write, IconName::RoomEditor, "editor", cx))
            .child(room_entry(
                Room::Shepherd,
                IconName::RoomShepherd,
                "shepherd",
                cx,
            ))
            .child(room_entry(
                Room::Files,
                IconName::RoomProjects,
                "projects",
                cx,
            ))
            .when(!focus, |this| {
                this.child(action_entry(
                    "plugins",
                    IconName::RoomPlugins,
                    "plugins",
                    plugins_here,
                    if offline {
                        "plugins · need the network, off while offline"
                    } else {
                        "plugins"
                    },
                    Box::new(zed_actions::Extensions::default()),
                ))
            })
            .child(room_entry(
                Room::Terminal,
                IconName::RoomTerminal,
                "terminal",
                cx,
            ))
            .child(room_entry(
                Room::Browser,
                IconName::RoomBrowser,
                "browser",
                cx,
            ))
            .child(room_entry(Room::Mission, IconName::RoomTasks, "tasks", cx))
            .child(room_entry(Room::Device, IconName::RoomDevice, "device", cx))
            .child(div().flex_1().min_h(px(12.)))
            .when(!focus, |this| {
                this.child(action_entry(
                    "slides",
                    IconName::RoomSlides,
                    "slides",
                    pages_here,
                    "asherin.pages: documents, books and slideshows",
                    Box::new(zed_actions::OpenAsherinPages),
                ))
                .child(action_entry(
                    "board",
                    IconName::RoomBoard,
                    "board",
                    board_here,
                    "asherin.board",
                    Box::new(zed_actions::OpenAsherinBoard),
                ))
            })
            .child(action_entry(
                "notepad",
                IconName::RoomNotepad,
                "notepad",
                false,
                "notes: a pad of your own, drag it anywhere",
                Box::new(zed_actions::ToggleNotes),
            ))
            // Recording shows on the rail only while it runs, so stopping
            // stays one click; starting it lives in the settings menu.
            .when_some(noah_capture::recording_elapsed(cx), |this, elapsed| {
                this.child(
                    h_flex().w_full().justify_center().py_1().child(
                        IconButton::new("screen-recording", IconName::Stop)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Error)
                            .toggle_state(true)
                            .tooltip(move |_window, cx| {
                                let label: SharedString = format!(
                                    "recording {}:{:02}: click to stop and save",
                                    elapsed.as_secs() / 60,
                                    elapsed.as_secs() % 60
                                )
                                .into();
                                Tooltip::for_action(label, &noah_capture::ToggleScreenRecording, cx)
                            })
                            .on_click(cx.listener(|workspace, _, window, cx| {
                                workspace.toggle_screen_recording(window, cx)
                            })),
                    ),
                )
            })
            .child(
                div()
                    .w_full()
                    .rounded(px(8.))
                    .when(settings_here, |this| {
                        this.bg(noah_palette::selected_background())
                    })
                    .child(
                        ButtonLike::new("settings")
                            .full_width()
                            .height(px(49.).into())
                            .child(
                                v_flex()
                                    .relative()
                                    .w_full()
                                    .items_center()
                                    .gap(px(2.))
                                    .text_color(settings_text)
                                    .child(
                                        Icon::new(IconName::RoomSettings)
                                            .size(IconSize::Custom(rems_from_px(17_f32)))
                                            .color(Color::Custom(settings_text)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .line_height(px(16.))
                                            .child("settings"),
                                    )
                                    // A key that stopped working matters more than
                                    // trouble with updates, which matters more than
                                    // notices that focus or silent mode are holding;
                                    // all three are dealt with in settings.
                                    .when(settings_dot, |this| {
                                        this.child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .right(px(13.))
                                                .size(px(6.))
                                                .rounded_full()
                                                .bg(if keys_failing {
                                                    cx.theme().status().error
                                                } else if updates_failing {
                                                    cx.theme().status().warning
                                                } else {
                                                    noah_palette::rail_text()
                                                }),
                                        )
                                    }),
                            )
                            .tooltip(move |_window, cx| {
                                let text: SharedString = if let [(provider, _)] =
                                    failing_keys.as_slice()
                                {
                                    format!("settings · the {provider} key isn't working").into()
                                } else if keys_failing {
                                    let providers = failing_keys
                                        .iter()
                                        .map(|(provider, _)| provider.as_ref())
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    format!("settings · keys for {providers} aren't working").into()
                                } else if let Some(alert) = &update_alert {
                                    format!("settings · updates: {alert}").into()
                                } else if notices_held {
                                    noah_i18n::t(cx, "settings · notices are waiting").into()
                                } else {
                                    noah_i18n::t(cx, "settings").into()
                                };
                                Tooltip::simple(text, cx)
                            })
                            .on_click(move |_, window, cx| {
                                let action: Box<dyn Action> = if keys_failing {
                                    Box::new(zed_actions::OpenSettingsAt {
                                        path: "llm_providers".into(),
                                        target: None,
                                    })
                                } else if updates_failing {
                                    Box::new(zed_actions::OpenSettingsAt {
                                        path: "auto_update".into(),
                                        target: None,
                                    })
                                } else {
                                    Box::new(zed_actions::OpenSettings)
                                };
                                window.dispatch_action(action, cx);
                            }),
                    ),
            );

        // The photo shows through a dark veil that lifts around the lotus,
        // low on the rail, and closes again at the foot.
        let veil = |top: f32, height: f32, from: f32, to: f32| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(gpui::relative(top))
                .h(gpui::relative(height))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(noah_palette::window().opacity(from), 0.),
                    gpui::linear_color_stop(noah_palette::window().opacity(to), 1.),
                ))
        };

        div()
            .flex_none()
            .w(px(90.))
            .h_full()
            .pl(px(10.))
            .py(px(10.))
            .bg(noah_palette::window())
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded(px(16.))
                    .overflow_hidden()
                    .bg(noah_palette::rail_card())
                    .child(
                        gpui::img("images/noah/lotus.webp")
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover)
                            // overflow_hidden clips to a square, so the photo
                            // rounds its own corners to sit inside the card.
                            .rounded(px(16.)),
                    )
                    .child(veil(0., 0.52, 0.4, 0.65))
                    .child(veil(0.52, 0.2, 0.65, 0.275))
                    .child(veil(0.72, 0.28, 0.275, 0.75))
                    .child(controls),
            )
    }
}

fn rail_entry(
    id: &'static str,
    glyph: IconName,
    caption: &'static str,
    is_active: bool,
    badge: Option<String>,
) -> gpui::Stateful<Div> {
    let (text, background) = if is_active {
        (
            noah_palette::selected_text(),
            Some(noah_palette::selected_background()),
        )
    } else {
        (noah_palette::rail_text(), None)
    };
    // Only a decision waiting on the person earns the accent; work in
    // progress stays in the neutral mist.
    let awaiting_approval = badge.as_deref() == Some(SHEPHERD_AWAITING_APPROVAL);
    v_flex()
        .id(id)
        .relative()
        .w_full()
        .flex_none()
        .h(px(49.))
        .items_center()
        .justify_center()
        .gap(px(2.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(text)
        .when_some(background, |this, background| this.bg(background))
        .hover(|style| {
            style
                .bg(noah_palette::hover_background())
                .text_color(noah_palette::hover_text())
        })
        .when(badge.is_some(), |this| {
            this.child(
                div()
                    .absolute()
                    .top(px(5.))
                    .right(px(13.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(if awaiting_approval {
                        noah_palette::selected_text()
                    } else {
                        noah_palette::rail_text()
                    }),
            )
        })
        .child(
            Icon::new(glyph)
                .size(IconSize::Custom(rems_from_px(17_f32)))
                .color(Color::Custom(text)),
        )
        .child(div().text_size(px(12.)).line_height(px(16.)).child(caption))
}

impl Workspace {
    pub fn open_donate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_modal(window, cx, |_window, cx| {
            crate::donate_modal::DonateModal::new(cx)
        });
    }
}
