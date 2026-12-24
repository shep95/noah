use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::schema::v1 as acp;
use anyhow::{Context as _, Result};
use futures::FutureExt as _;
use gpui::{App, AppContext as _, AsyncApp, Task};
use noah_device::checks::{Check, Status};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ui::SharedString;

use crate::{AgentTool, ToolCallEventStream, ToolInput};

/// Asks the person before a room's tool changes or shares something, the
/// way every other tool that writes does.
async fn authorize(
    tool_name: &'static str,
    description: String,
    event_stream: &ToolCallEventStream,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    let authorize = cx.update(|cx| {
        let context = crate::ToolPermissionContext::new(tool_name, vec![description.clone()]);
        event_stream.authorize(description.clone(), context, cx)
    });
    futures::select! {
        result = authorize.fuse() => result.map_err(|error| error.to_string()),
        _ = event_stream.cancelled_by_user().fuse() => Err("cancelled".to_string()),
    }
}

/// Writes through a temporary file, so the room never reads half a file.
fn write_atomically(path: &Path, text: &str) -> Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

/// The person's notepad: one markdown file they keep beside every room
/// (`~/.noah/notes.md`). Use it when they say "use my notes", "note this
/// down" or "put it in my notes".
///
/// Actions: `read` shows the notes; `append` adds `text` at the end;
/// `replace` rewrites the whole pad with `text`. Prefer `append`, and only
/// `replace` when the person asks for the notes to be rewritten.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct NotepadToolInput {
    pub action: NotepadAction,
    /// What to add, or the pad's new contents.
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NotepadAction {
    Read,
    Append,
    Replace,
}

pub struct NotepadTool;

impl AgentTool for NotepadTool {
    type Input = NotepadToolInput;
    type Output = String;

    const NAME: &'static str = "notepad";

    fn kind() -> acp::ToolKind {
        acp::ToolKind::Other
    }

    fn allow_in_restricted_mode() -> bool {
        false
    }

    fn initial_title(
        &self,
        input: Result<Self::Input, serde_json::Value>,
        _cx: &mut App,
    ) -> SharedString {
        match input.map(|input| input.action) {
            Ok(NotepadAction::Read) => "read your notes".into(),
            Ok(NotepadAction::Append) => "add to your notes".into(),
            Ok(NotepadAction::Replace) => "rewrite your notes".into(),
            Err(_) => "notepad".into(),
        }
    }

    fn run(
        self: Arc<Self>,
        input: ToolInput<Self::Input>,
        event_stream: ToolCallEventStream,
        cx: &mut App,
    ) -> Task<Result<Self::Output, Self::Output>> {
        cx.spawn(async move |cx| {
            let input = input.recv().await.map_err(|error| error.to_string())?;
            let path = paths::notes_file();
            if input.action == NotepadAction::Read {
                let notes = cx
                    .background_spawn(async move { std::fs::read_to_string(&path) })
                    .await
                    .unwrap_or_default();
                return Ok(if notes.trim().is_empty() {
                    "the notepad is empty".to_string()
                } else {
                    notes
                });
            }
            let text = input
                .text
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| "give the `text`".to_string())?;
            let description = match input.action {
                NotepadAction::Append => format!("add to your notes: {}", text.trim()),
                _ => "rewrite your notes".to_string(),
            };
            authorize(Self::NAME, description, &event_stream, cx).await?;
            let action = input.action;
            cx.background_spawn(async move {
                let updated = match action {
                    NotepadAction::Append => {
                        let existing = std::fs::read_to_string(&path).unwrap_or_default();
                        append_note(&existing, &text)
                    }
                    _ => text.trim_end().to_string() + "\n",
                };
                write_atomically(&path, &updated)?;
                anyhow::Ok("saved to the notepad".to_string())
            })
            .await
            .map_err(|error| format!("{error:#}"))
        })
    }
}

fn append_note(existing: &str, text: &str) -> String {
    let existing = existing.trim_end();
    if existing.is_empty() {
        text.trim().to_string() + "\n"
    } else {
        format!("{existing}\n\n{}\n", text.trim())
    }
}

/// asherin.board, the person's whiteboard. Use it when they say "draw this",
/// "put it on the board" or ask what is on the board. Coordinates are board
/// pixels; x grows to the right and y downward, and a readable layout keeps
/// shapes about 24px apart.
///
/// Actions: `read` lists what is on the board, numbered; `add` places
/// `items`; `remove` takes away the numbered `indexes` from `read`; `clear`
/// empties the board.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct BoardToolInput {
    pub action: BoardAction,
    /// For `add`: what to draw.
    #[serde(default)]
    pub items: Vec<BoardItem>,
    /// For `remove`: the numbers `read` gave.
    #[serde(default)]
    pub indexes: Vec<usize>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoardAction {
    Read,
    Add,
    Remove,
    Clear,
}

/// A shape to draw. `color` is one of ink, muted, accent, red, green, blue
/// or yellow; ink when left out.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BoardItem {
    Text {
        x: f32,
        y: f32,
        text: String,
        #[serde(default)]
        color: Option<String>,
        /// Font size in pixels; 16 when left out.
        #[serde(default)]
        size: Option<f32>,
    },
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        fill: bool,
    },
    Ellipse {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        fill: bool,
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        #[serde(default)]
        color: Option<String>,
    },
}

const BOARD_COLORS: [&str; 7] = ["ink", "muted", "accent", "red", "green", "blue", "yellow"];

impl BoardItem {
    /// The shape as asherin.board stores it in `board.json`.
    fn to_shape(&self) -> Value {
        let color = |color: &Option<String>| {
            color
                .as_deref()
                .filter(|color| BOARD_COLORS.contains(color))
                .unwrap_or("ink")
                .to_string()
        };
        match self {
            BoardItem::Text {
                x,
                y,
                text,
                color: text_color,
                size,
            } => json!({
                "kind": "text",
                "origin": [x, y],
                "text": text,
                "color": color(text_color),
                "size": size.unwrap_or(16.0).clamp(6.0, 200.0),
            }),
            BoardItem::Rect {
                x,
                y,
                width,
                height,
                color: rect_color,
                fill,
            } => json!({
                "kind": "rect",
                "origin": [x, y],
                "size": [width, height],
                "color": color(rect_color),
                "fill": fill,
            }),
            BoardItem::Ellipse {
                x,
                y,
                width,
                height,
                color: ellipse_color,
                fill,
            } => json!({
                "kind": "ellipse",
                "origin": [x, y],
                "size": [width, height],
                "color": color(ellipse_color),
                "fill": fill,
            }),
            BoardItem::Line {
                from,
                to,
                color: line_color,
            } => json!({
                "kind": "line",
                "from": from,
                "to": to,
                "color": color(line_color),
            }),
        }
    }
}

pub struct BoardTool;

impl AgentTool for BoardTool {
    type Input = BoardToolInput;
    type Output = String;

    const NAME: &'static str = "board";

    fn kind() -> acp::ToolKind {
        acp::ToolKind::Other
    }

    fn allow_in_restricted_mode() -> bool {
        false
    }

    fn initial_title(
        &self,
        input: Result<Self::Input, serde_json::Value>,
        _cx: &mut App,
    ) -> SharedString {
        match input {
            Ok(input) => match input.action {
                BoardAction::Read => "look at the board".into(),
                BoardAction::Add => {
                    format!("draw {} on the board", plural(input.items.len(), "shape")).into()
                }
                BoardAction::Remove => format!(
                    "take {} off the board",
                    plural(input.indexes.len(), "shape")
                )
                .into(),
                BoardAction::Clear => "clear the board".into(),
            },
            Err(_) => "board".into(),
        }
    }

    fn run(
        self: Arc<Self>,
        input: ToolInput<Self::Input>,
        event_stream: ToolCallEventStream,
        cx: &mut App,
    ) -> Task<Result<Self::Output, Self::Output>> {
        cx.spawn(async move |cx| {
            let input = input.recv().await.map_err(|error| error.to_string())?;
            let path = paths::board_directory().join("board.json");
            let description = match input.action {
                BoardAction::Read => None,
                BoardAction::Add if input.items.is_empty() => {
                    return Err("give the `items` to draw".to_string());
                }
                BoardAction::Add => Some(format!(
                    "draw {} on the board",
                    plural(input.items.len(), "shape")
                )),
                BoardAction::Remove if input.indexes.is_empty() => {
                    return Err("give the `indexes` from `read`".to_string());
                }
                BoardAction::Remove => Some(format!(
                    "take {} off the board",
                    plural(input.indexes.len(), "shape")
                )),
                BoardAction::Clear => Some("clear everything off the board".to_string()),
            };
            if let Some(description) = description {
                authorize(Self::NAME, description, &event_stream, cx).await?;
            }
            cx.background_spawn(async move { apply_to_board(&path, &input) })
                .await
                .map_err(|error| format!("{error:#}"))
        })
    }
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// The board is kept as JSON rather than parsed into shapes, so anything
/// this tool doesn't draw itself (strokes, pictures) passes through intact.
fn apply_to_board(path: &Path, input: &BoardToolInput) -> Result<String> {
    let mut board = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .with_context(|| format!("{} isn't a board", path.display()))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => {
            return Err(error).with_context(|| format!("couldn't read {}", path.display()));
        }
    };
    let object = board
        .as_object_mut()
        .with_context(|| format!("{} isn't a board", path.display()))?;
    let items = object
        .entry("items")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .with_context(|| format!("{} isn't a board", path.display()))?;
    let summary = match input.action {
        BoardAction::Read => return Ok(describe_board(items)),
        BoardAction::Add => {
            items.extend(input.items.iter().map(BoardItem::to_shape));
            format!("drew {} on the board", plural(input.items.len(), "shape"))
        }
        BoardAction::Remove => {
            let count = items.len();
            let mut index = 0;
            items.retain(|_| {
                index += 1;
                !input.indexes.contains(&index)
            });
            let removed = count - items.len();
            if removed == 0 {
                return Ok(format!(
                    "nothing removed: the board has {}",
                    plural(count, "shape")
                ));
            }
            format!("took {} off the board", plural(removed, "shape"))
        }
        BoardAction::Clear => {
            items.clear();
            "cleared the board".to_string()
        }
    };
    let revision = object.get("revision").and_then(Value::as_u64).unwrap_or(0) + 1;
    object.insert("revision".to_string(), Value::from(revision));
    write_atomically(path, &serde_json::to_string_pretty(&board)?)?;
    Ok(summary)
}

fn describe_board(items: &[Value]) -> String {
    if items.is_empty() {
        return "the board is empty".to_string();
    }
    let point = |value: Option<&Value>| match value.and_then(Value::as_array).map(Vec::as_slice) {
        Some([x, y]) => format!(
            "{},{}",
            x.as_f64().unwrap_or_default().round(),
            y.as_f64().unwrap_or_default().round()
        ),
        _ => "?".to_string(),
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let kind = item.get("kind").and_then(Value::as_str).unwrap_or("shape");
            let color = item.get("color").and_then(Value::as_str).unwrap_or("ink");
            let detail = match kind {
                "text" => format!(
                    "{:?} at {}",
                    item.get("text").and_then(Value::as_str).unwrap_or_default(),
                    point(item.get("origin"))
                ),
                "line" => format!(
                    "from {} to {}",
                    point(item.get("from")),
                    point(item.get("to"))
                ),
                "stroke" => {
                    let points = item.get("points").and_then(Value::as_array);
                    format!(
                        "a hand-drawn stroke starting at {}",
                        point(points.and_then(|points| points.first()))
                    )
                }
                "image" => format!(
                    "{} at {}",
                    item.get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("a picture"),
                    point(item.get("origin"))
                ),
                _ => format!(
                    "at {}, size {}",
                    point(item.get("origin")),
                    point(item.get("size"))
                ),
            };
            format!("{}. {kind} ({color}) {detail}", index + 1)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// asherin.ledger, where the person's spending is gathered: AI spend, the
/// receipts they drop in, their subscriptions. Read it when they ask what
/// they spent, never to guess. Money is private, so the person is asked
/// before any of it is shared with the model.
///
/// Parts: `month` is the summary shepherd keeps (`month.md`); `ai_spend` is
/// noah's own statement of AI spend for `month`; `subscriptions` is the
/// list of repeating charges; `receipts` lists the receipt files.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LedgerToolInput {
    pub part: LedgerPart,
    /// For `ai_spend`: the month as YYYY-MM; this month when left out.
    #[serde(default)]
    pub month: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LedgerPart {
    Month,
    AiSpend,
    Subscriptions,
    Receipts,
}

impl LedgerPart {
    fn label(self) -> &'static str {
        match self {
            LedgerPart::Month => "this month's summary",
            LedgerPart::AiSpend => "AI spend statement",
            LedgerPart::Subscriptions => "subscriptions",
            LedgerPart::Receipts => "list of receipts",
        }
    }
}

pub struct LedgerTool;

impl AgentTool for LedgerTool {
    type Input = LedgerToolInput;
    type Output = String;

    const NAME: &'static str = "ledger";

    fn kind() -> acp::ToolKind {
        acp::ToolKind::Read
    }

    fn initial_title(
        &self,
        input: Result<Self::Input, serde_json::Value>,
        _cx: &mut App,
    ) -> SharedString {
        match input {
            Ok(input) => format!("read the ledger's {}", input.part.label()).into(),
            Err(_) => "ledger".into(),
        }
    }

    fn run(
        self: Arc<Self>,
        input: ToolInput<Self::Input>,
        event_stream: ToolCallEventStream,
        cx: &mut App,
    ) -> Task<Result<Self::Output, Self::Output>> {
        cx.spawn(async move |cx| {
            let input = input.recv().await.map_err(|error| error.to_string())?;
            let month = match input.month.as_deref().map(str::trim) {
                Some(month) if !month.is_empty() => {
                    chrono::NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
                        .map_err(|_| format!("`{month}` isn't a month; write it as YYYY-MM"))?;
                    month.to_string()
                }
                _ => chrono::Local::now().format("%Y-%m").to_string(),
            };
            authorize(
                Self::NAME,
                format!("share your ledger's {} with the model", input.part.label()),
                &event_stream,
                cx,
            )
            .await?;
            let part = input.part;
            cx.background_spawn(
                async move { read_ledger(&paths::ledger_directory(), part, &month) },
            )
            .await
            .map_err(|error| format!("{error:#}"))
        })
    }
}

fn read_ledger(ledger: &Path, part: LedgerPart, month: &str) -> Result<String> {
    let read = |relative: &str, missing: &str| match std::fs::read_to_string(ledger.join(relative))
    {
        Ok(text) if !text.trim().is_empty() => Ok(text),
        Ok(_) => Ok(missing.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(missing.to_string()),
        Err(error) => Err(error).with_context(|| format!("couldn't read the ledger's {relative}")),
    };
    match part {
        LedgerPart::Month => read(
            "month.md",
            "there's no month summary yet; open asherin.ledger to have shepherd write one",
        ),
        LedgerPart::AiSpend => read(
            &format!("ai-spend/{month}.md"),
            &format!("no AI spend was recorded for {month}"),
        ),
        LedgerPart::Subscriptions => read("subscriptions.json", "no subscriptions are listed"),
        LedgerPart::Receipts => {
            let mut names = match std::fs::read_dir(ledger.join("receipts")) {
                Ok(entries) => entries
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.path().is_file())
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                Err(error) => return Err(error).context("couldn't list the receipts"),
            };
            names.sort();
            Ok(if names.is_empty() {
                "no receipts have been dropped into the ledger".to_string()
            } else {
                format!(
                    "receipts in {} (read one with read_file):\n{}",
                    ledger.join("receipts").display(),
                    names.join("\n")
                )
            })
        }
    }
}

/// The device room's findings about this computer. `security` runs its
/// security checks (firewall, disk encryption, updates, open ports...);
/// `health` reports what is straining the machine (memory, disk space,
/// temperatures). Each finding says how it stands and what to do about it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct DeviceToolInput {
    pub part: DevicePart,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DevicePart {
    Security,
    Health,
}

pub struct DeviceTool;

impl AgentTool for DeviceTool {
    type Input = DeviceToolInput;
    type Output = String;

    const NAME: &'static str = "device";

    fn kind() -> acp::ToolKind {
        acp::ToolKind::Read
    }

    fn initial_title(
        &self,
        input: Result<Self::Input, serde_json::Value>,
        _cx: &mut App,
    ) -> SharedString {
        match input.map(|input| input.part) {
            Ok(DevicePart::Security) => "check this computer's security".into(),
            Ok(DevicePart::Health) => "check this computer's health".into(),
            Err(_) => "device".into(),
        }
    }

    fn run(
        self: Arc<Self>,
        input: ToolInput<Self::Input>,
        _event_stream: ToolCallEventStream,
        cx: &mut App,
    ) -> Task<Result<Self::Output, Self::Output>> {
        cx.spawn(async move |cx| {
            let input = input.recv().await.map_err(|error| error.to_string())?;
            // The checks run system commands and wait on them.
            let checks = cx
                .background_spawn(async move {
                    match input.part {
                        DevicePart::Security => noah_device::checks::run_security_checks(),
                        DevicePart::Health => {
                            noah_device::health::findings(&noah_device::health::snapshot())
                        }
                    }
                })
                .await;
            Ok(describe_checks(&checks))
        })
    }
}

/// Everything the device room checks, security first, as text for the
/// model. Runs system commands, so call it off the main thread.
pub fn device_report() -> String {
    let security = describe_checks(&noah_device::checks::run_security_checks());
    let health = describe_checks(&noah_device::health::findings(
        &noah_device::health::snapshot(),
    ));
    format!("# this computer\n\n## security\n\n{security}\n\n## health\n\n{health}\n")
}

fn describe_checks(checks: &[Check]) -> String {
    if checks.is_empty() {
        return "nothing to report".to_string();
    }
    let mut checks = checks.iter().collect::<Vec<_>>();
    checks.sort_by_key(|check| match check.status {
        Status::Bad => 0,
        Status::Warning => 1,
        Status::Unknown => 2,
        Status::Good => 3,
    });
    checks
        .into_iter()
        .map(|check| {
            let status = match check.status {
                Status::Bad => "needs attention",
                Status::Warning => "warning",
                Status::Unknown => "couldn't tell",
                Status::Good => "fine",
            };
            let mut line = format!("- {status}: {} — {}", check.title, check.detail);
            if let Some(recommendation) = &check.recommendation {
                line.push_str(&format!(" (what to do: {recommendation})"));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_input(
        action: BoardAction,
        items: Vec<BoardItem>,
        indexes: Vec<usize>,
    ) -> BoardToolInput {
        BoardToolInput {
            action,
            items,
            indexes,
        }
    }

    #[test]
    fn drawing_keeps_what_the_person_drew() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("board.json");
        std::fs::write(
            &path,
            r#"{"revision": 4, "grid": "dots", "items": [{"kind": "stroke", "points": [[1.0, 2.0]], "color": "red", "width": 2.0}]}"#,
        )?;
        let drawn = apply_to_board(
            &path,
            &board_input(
                BoardAction::Add,
                vec![
                    BoardItem::Text {
                        x: 10.0,
                        y: 20.0,
                        text: "plan".into(),
                        color: Some("blue".into()),
                        size: None,
                    },
                    BoardItem::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 50.0,
                        height: 30.0,
                        color: Some("purple".into()),
                        fill: false,
                    },
                ],
                Vec::new(),
            ),
        )?;
        assert_eq!(drawn, "drew 2 shapes on the board");
        let board: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(board["revision"], 5);
        assert_eq!(board["grid"], "dots");
        assert_eq!(board["items"][0]["kind"], "stroke");
        assert_eq!(board["items"][1]["text"], "plan");
        assert_eq!(board["items"][1]["color"], "blue");
        assert_eq!(board["items"][2]["color"], "ink");

        let listing = apply_to_board(
            &path,
            &board_input(BoardAction::Read, Vec::new(), Vec::new()),
        )?;
        assert!(listing.starts_with("1. stroke (red)"), "{listing}");
        assert!(
            listing.contains("2. text (blue) \"plan\" at 10,20"),
            "{listing}"
        );

        apply_to_board(
            &path,
            &board_input(BoardAction::Remove, Vec::new(), vec![1]),
        )?;
        let board: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(board["items"].as_array().map(Vec::len), Some(2));
        assert_eq!(board["items"][0]["text"], "plan");
        Ok(())
    }

    #[test]
    fn a_missing_board_starts_empty() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("board").join("board.json");
        assert_eq!(
            apply_to_board(
                &path,
                &board_input(BoardAction::Read, Vec::new(), Vec::new())
            )?,
            "the board is empty"
        );
        apply_to_board(
            &path,
            &board_input(
                BoardAction::Add,
                vec![BoardItem::Line {
                    from: [0.0, 0.0],
                    to: [10.0, 10.0],
                    color: None,
                }],
                Vec::new(),
            ),
        )?;
        let board: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(board["revision"], 1);
        assert_eq!(board["items"][0]["kind"], "line");
        Ok(())
    }

    #[test]
    fn notes_are_appended_after_a_blank_line() {
        assert_eq!(append_note("", "  first  "), "first\n");
        assert_eq!(append_note("# notes\n\n", "second"), "# notes\n\nsecond\n");
    }

    #[test]
    fn the_ledger_says_what_is_missing() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let ledger = directory.path();
        assert_eq!(
            read_ledger(ledger, LedgerPart::AiSpend, "2026-11")?,
            "no AI spend was recorded for 2026-11"
        );
        std::fs::create_dir_all(ledger.join("ai-spend"))?;
        std::fs::write(ledger.join("ai-spend/2026-11.md"), "# ai spend\n")?;
        assert_eq!(
            read_ledger(ledger, LedgerPart::AiSpend, "2026-11")?,
            "# ai spend\n"
        );
        std::fs::create_dir_all(ledger.join("receipts"))?;
        std::fs::write(ledger.join("receipts/b.pdf"), "")?;
        std::fs::write(ledger.join("receipts/a.eml"), "")?;
        let receipts = read_ledger(ledger, LedgerPart::Receipts, "2026-11")?;
        assert!(receipts.ends_with("a.eml\nb.pdf"), "{receipts}");
        Ok(())
    }

    #[test]
    fn device_findings_put_problems_first() {
        let check = |status, title: &str| Check {
            id: "test",
            title: title.to_string(),
            category: noah_device::checks::Category::Health,
            status,
            detail: "detail".to_string(),
            recommendation: None,
        };
        let described =
            describe_checks(&[check(Status::Good, "memory"), check(Status::Bad, "disk")]);
        assert!(
            described.starts_with("- needs attention: disk"),
            "{described}"
        );
    }
}
