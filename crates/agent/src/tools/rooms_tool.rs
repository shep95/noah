use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::schema::v1 as acp;
use anyhow::{Context as _, Result};
use collections::HashMap;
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
/// `items`; `diagram` draws boxes and arrows from a `diagram` of parts and
/// links, laying them out itself below what is already there (use it for
/// architecture, flows and anything else that is parts and connections);
/// `remove` takes away the numbered `indexes` from `read`; `clear` empties
/// the board.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct BoardToolInput {
    pub action: BoardAction,
    /// For `add`: what to draw.
    #[serde(default)]
    pub items: Vec<BoardItem>,
    /// For `remove`: the numbers `read` gave.
    #[serde(default)]
    pub indexes: Vec<usize>,
    /// For `diagram`: the parts and how they connect.
    #[serde(default)]
    pub diagram: Option<BoardDiagram>,
}

/// Parts and the links between them. Parts that others depend on or call
/// are drawn lower, so the diagram reads from the top down.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BoardDiagram {
    /// A heading drawn above the diagram.
    #[serde(default)]
    pub title: Option<String>,
    pub nodes: Vec<DiagramNode>,
    #[serde(default)]
    pub links: Vec<DiagramLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DiagramNode {
    /// A short name the links refer to.
    pub id: String,
    /// What the box says: a few words.
    pub label: String,
    /// One more line under the label, in smaller text.
    #[serde(default)]
    pub note: Option<String>,
    /// The box's color, from the same names as shapes; accent when left out.
    #[serde(default)]
    pub color: Option<String>,
}

/// An arrow from one part to another, such as "calls" or "depends on".
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DiagramLink {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoardAction {
    Read,
    Add,
    Diagram,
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
                BoardAction::Diagram => match &input.diagram {
                    Some(diagram) => format!(
                        "draw a diagram of {} on the board",
                        plural(diagram.nodes.len(), "part")
                    )
                    .into(),
                    None => "draw a diagram on the board".into(),
                },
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
                BoardAction::Diagram => match &input.diagram {
                    Some(diagram) if !diagram.nodes.is_empty() => Some(format!(
                        "draw a diagram of {} on the board",
                        plural(diagram.nodes.len(), "part")
                    )),
                    _ => return Err("give the `diagram` with its `nodes`".to_string()),
                },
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
        BoardAction::Diagram => {
            let diagram = input
                .diagram
                .as_ref()
                .context("give the `diagram` with its `nodes`")?;
            let top = bottom_of(items).map_or(DIAGRAM_MARGIN, |bottom| bottom + 64.0);
            let shapes = lay_out_diagram(diagram, top)?;
            items.extend(shapes);
            format!(
                "drew a diagram of {} and {} on the board, starting {}px from the top",
                plural(diagram.nodes.len(), "part"),
                plural(diagram.links.len(), "link"),
                top.round()
            )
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

const DIAGRAM_MARGIN: f32 = 40.0;
const DIAGRAM_MAX_NODES: usize = 40;
const DIAGRAM_ROW_GAP: f32 = 72.0;
const DIAGRAM_COLUMN_GAP: f32 = 40.0;
const DIAGRAM_LABEL_SIZE: f32 = 16.0;
const DIAGRAM_NOTE_SIZE: f32 = 13.0;

/// How far down the board's drawings reach, so a new diagram goes beneath
/// them instead of on top.
fn bottom_of(items: &[Value]) -> Option<f32> {
    let number = |value: &Value| value.as_f64().map(|number| number as f32);
    let point_y = |value: Option<&Value>| match value.and_then(Value::as_array).map(Vec::as_slice) {
        Some([_, y]) => number(y),
        _ => None,
    };
    items
        .iter()
        .filter_map(|item| {
            let top = point_y(item.get("origin"));
            match item.get("kind").and_then(Value::as_str) {
                Some("rect" | "ellipse" | "image") => Some(top? + point_y(item.get("size"))?),
                Some("text") => {
                    let size = item.get("size").and_then(number).unwrap_or(16.0);
                    Some(top? + size * 1.4)
                }
                Some("line") => Some(point_y(item.get("from"))?.max(point_y(item.get("to"))?)),
                Some("stroke") => item
                    .get("points")
                    .and_then(Value::as_array)?
                    .iter()
                    .filter_map(|point| point_y(Some(point)))
                    .reduce(f32::max),
                _ => None,
            }
        })
        .reduce(f32::max)
}

fn clipped(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let kept: String = text.chars().take(limit - 1).collect();
        format!("{}…", kept.trim_end())
    }
}

/// A rough width for `text`; the board has no way to measure it, and the
/// boxes only need to be wide enough to hold it.
fn text_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.56
}

/// Lays `diagram` out in rows from `top` down: each part sits one row below
/// the lowest part linking to it, and a link that would close a loop is
/// drawn without moving anything.
fn lay_out_diagram(diagram: &BoardDiagram, top: f32) -> Result<Vec<Value>> {
    let nodes = &diagram.nodes;
    if nodes.is_empty() {
        anyhow::bail!("the diagram has no `nodes`");
    }
    if nodes.len() > DIAGRAM_MAX_NODES {
        anyhow::bail!(
            "the diagram has {} parts; draw at most {DIAGRAM_MAX_NODES} at a time, grouping smaller parts together",
            nodes.len()
        );
    }
    let mut index_of = HashMap::default();
    for (index, node) in nodes.iter().enumerate() {
        if index_of.insert(node.id.as_str(), index).is_some() {
            anyhow::bail!("two parts share the id {:?}", node.id);
        }
    }
    let mut edges = Vec::with_capacity(diagram.links.len());
    let mut unknown = Vec::new();
    for link in &diagram.links {
        match (
            index_of.get(link.from.as_str()),
            index_of.get(link.to.as_str()),
        ) {
            (Some(&from), Some(&to)) => edges.push((from, to, link.label.as_deref())),
            (from, to) => {
                if from.is_none() {
                    unknown.push(link.from.clone());
                }
                if to.is_none() {
                    unknown.push(link.to.clone());
                }
            }
        }
    }
    if !unknown.is_empty() {
        unknown.sort();
        unknown.dedup();
        anyhow::bail!(
            "links name parts that aren't in `nodes`: {}",
            unknown.join(", ")
        );
    }

    let count = nodes.len();
    let mut waiting_on = vec![0usize; count];
    for &(from, to, _) in &edges {
        if from != to {
            waiting_on[to] += 1;
        }
    }
    let mut row = vec![0usize; count];
    let mut placed = vec![false; count];
    let mut reached = vec![false; count];
    for _ in 0..count {
        // A part whose links in have all been placed goes next. When only
        // loops are left, one is broken at the part with the fewest links
        // still to come, preferring one a placed part already links to, so
        // a single link back up a chain doesn't put its end at the top.
        let Some(node) = (0..count)
            .filter(|&node| !placed[node])
            .min_by_key(|&node| (waiting_on[node], !reached[node], node))
        else {
            break;
        };
        placed[node] = true;
        for &(from, to, _) in &edges {
            if from == node && to != node && !placed[to] {
                waiting_on[to] = waiting_on[to].saturating_sub(1);
                reached[to] = true;
                row[to] = row[to].max(row[node] + 1);
            }
        }
    }

    let row_count = row.iter().copied().max().unwrap_or(0) + 1;
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); row_count];
    for node in 0..count {
        rows[row[node]].push(node);
    }
    // Ordering each row by where the parts linking to it sit keeps most
    // arrows from crossing.
    let mut column = vec![0.0f32; count];
    for row_nodes in &mut rows {
        let position = |node: usize, column: &[f32]| {
            let parents: Vec<f32> = edges
                .iter()
                .filter(|&&(from, to, _)| to == node && row[from] < row[node])
                .map(|&(from, _, _)| column[from])
                .collect();
            if parents.is_empty() {
                None
            } else {
                Some(parents.iter().sum::<f32>() / parents.len() as f32)
            }
        };
        let mut keyed: Vec<(usize, f32)> = row_nodes
            .iter()
            .enumerate()
            .map(|(order, &node)| (node, position(node, &column).unwrap_or(order as f32)))
            .collect();
        keyed.sort_by(|left, right| left.1.total_cmp(&right.1));
        *row_nodes = keyed.into_iter().map(|(node, _)| node).collect();
        for (order, &node) in row_nodes.iter().enumerate() {
            column[node] = order as f32;
        }
    }

    let labels: Vec<String> = nodes.iter().map(|node| clipped(&node.label, 28)).collect();
    let notes: Vec<Option<String>> = nodes
        .iter()
        .map(|node| {
            node.note
                .as_deref()
                .filter(|note| !note.trim().is_empty())
                .map(|note| clipped(note, 36))
        })
        .collect();
    let box_width = (0..count)
        .map(|node| {
            let label = text_width(&labels[node], DIAGRAM_LABEL_SIZE);
            let note = notes[node]
                .as_deref()
                .map_or(0.0, |note| text_width(note, DIAGRAM_NOTE_SIZE));
            label.max(note) + 32.0
        })
        .fold(120.0f32, f32::max)
        .min(260.0);
    let box_height = if notes.iter().any(Option::is_some) {
        60.0
    } else {
        44.0
    };
    let widest_row = rows.iter().map(Vec::len).max().unwrap_or(1) as f32;
    let full_width = widest_row * box_width + (widest_row - 1.0) * DIAGRAM_COLUMN_GAP;

    let mut shapes = Vec::new();
    let mut y = top;
    if let Some(title) = diagram
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
    {
        shapes.push(json!({
            "kind": "text",
            "origin": [DIAGRAM_MARGIN, y],
            "text": clipped(title, 60),
            "color": "ink",
            "size": 20.0,
        }));
        y += 44.0;
    }
    let mut origin = vec![(0.0f32, 0.0f32); count];
    for (row_index, row_nodes) in rows.iter().enumerate() {
        let used = row_nodes.len() as f32;
        let row_width = used * box_width + (used - 1.0) * DIAGRAM_COLUMN_GAP;
        let left = DIAGRAM_MARGIN + (full_width - row_width) / 2.0;
        let row_top = y + row_index as f32 * (box_height + DIAGRAM_ROW_GAP);
        for (order, &node) in row_nodes.iter().enumerate() {
            origin[node] = (
                left + order as f32 * (box_width + DIAGRAM_COLUMN_GAP),
                row_top,
            );
        }
    }

    let color = |color: Option<&str>, fallback: &str| {
        color
            .filter(|color| BOARD_COLORS.contains(color))
            .unwrap_or(fallback)
            .to_string()
    };
    for node in 0..count {
        let (x, y) = origin[node];
        shapes.push(json!({
            "kind": "rect",
            "origin": [x, y],
            "size": [box_width, box_height],
            "color": color(nodes[node].color.as_deref(), "accent"),
            "fill": false,
        }));
        let label_width = text_width(&labels[node], DIAGRAM_LABEL_SIZE).min(box_width - 16.0);
        let label_top = if notes[node].is_some() {
            y + 10.0
        } else {
            y + 12.0
        };
        shapes.push(json!({
            "kind": "text",
            "origin": [x + (box_width - label_width) / 2.0, label_top],
            "text": labels[node],
            "color": "ink",
            "size": DIAGRAM_LABEL_SIZE,
        }));
        if let Some(note) = &notes[node] {
            let note_width = text_width(note, DIAGRAM_NOTE_SIZE).min(box_width - 16.0);
            shapes.push(json!({
                "kind": "text",
                "origin": [x + (box_width - note_width) / 2.0, y + 34.0],
                "text": note,
                "color": "muted",
                "size": DIAGRAM_NOTE_SIZE,
            }));
        }
    }

    let center = |node: usize| {
        let (x, y) = origin[node];
        (x + box_width / 2.0, y + box_height / 2.0)
    };
    // Where the line from the middle of a box toward `toward` leaves it.
    let edge_point = |node: usize, toward: (f32, f32)| {
        let (center_x, center_y) = center(node);
        let (delta_x, delta_y) = (toward.0 - center_x, toward.1 - center_y);
        let reach_x = if delta_x == 0.0 {
            f32::INFINITY
        } else {
            (box_width / 2.0) / delta_x.abs()
        };
        let reach_y = if delta_y == 0.0 {
            f32::INFINITY
        } else {
            (box_height / 2.0) / delta_y.abs()
        };
        let reach = reach_x.min(reach_y).min(1.0);
        (center_x + delta_x * reach, center_y + delta_y * reach)
    };
    for &(from, to, label) in &edges {
        if from == to {
            continue;
        }
        let start = edge_point(from, center(to));
        let end = edge_point(to, center(from));
        shapes.push(json!({
            "kind": "line",
            "from": [start.0, start.1],
            "to": [end.0, end.1],
            "color": "muted",
        }));
        let length = ((end.0 - start.0).powi(2) + (end.1 - start.1).powi(2)).sqrt();
        if length > 0.0 {
            let (back_x, back_y) = ((start.0 - end.0) / length, (start.1 - end.1) / length);
            for side in [-1.0f32, 1.0] {
                let angle = side * 0.45;
                let (sine, cosine) = angle.sin_cos();
                let head_x = back_x * cosine - back_y * sine;
                let head_y = back_x * sine + back_y * cosine;
                shapes.push(json!({
                    "kind": "line",
                    "from": [end.0, end.1],
                    "to": [end.0 + head_x * 10.0, end.1 + head_y * 10.0],
                    "color": "muted",
                }));
            }
        }
        if let Some(label) = label.filter(|label| !label.trim().is_empty()) {
            shapes.push(json!({
                "kind": "text",
                "origin": [(start.0 + end.0) / 2.0 + 6.0, (start.1 + end.1) / 2.0 - 8.0],
                "text": clipped(label, 24),
                "color": "muted",
                "size": DIAGRAM_NOTE_SIZE,
            }));
        }
    }
    Ok(shapes)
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

/// asherin.pages, where the person's documents, books and slideshows live,
/// one folder each (`asherin.<name>`). Use it to make a piece from work done
/// elsewhere, such as a guide or a deck about the project you're in. Each
/// piece is plain HTML and CSS that opens offline.
///
/// Actions: `guide` returns how pieces are made here (read it before making
/// one); `list` names the pieces and their files; `read` returns one file of
/// a `piece`; `write` saves `files` into a `piece`, making it if it's new and
/// replacing only the files given.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct PagesToolInput {
    pub action: PagesAction,
    /// The piece's name, such as "sample guide"; its folder is
    /// `asherin.<name>` with the name in lowercase and dashes.
    #[serde(default)]
    pub piece: Option<String>,
    /// For `read`: the file inside the piece, such as `index.html`.
    #[serde(default)]
    pub path: Option<String>,
    /// For `write`: the files to save, with paths inside the piece.
    #[serde(default)]
    pub files: Vec<PagesFile>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PagesAction {
    Guide,
    List,
    Read,
    Write,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PagesFile {
    /// A path inside the piece, such as `index.html` or `assets/style.css`.
    pub path: String,
    pub content: String,
}

const PAGES_FILE_LIMIT: usize = 2 * 1024 * 1024;
const PAGES_GUIDE: &str = include_str!("../../../../assets/shepherd/pages_guide.md");

/// The folder for a piece called `name`, as the pages room names them.
fn piece_folder_name(name: &str) -> Result<String> {
    let mut slug = String::new();
    for character in name.trim().trim_start_matches("asherin.").chars() {
        if character.is_alphanumeric() {
            slug.extend(character.to_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        anyhow::bail!("give the piece a name with letters or digits");
    }
    Ok(format!("asherin.{slug}"))
}

/// `path` inside a piece, refusing anything that would leave it.
fn path_in_piece(path: &str) -> Result<PathBuf> {
    let relative = Path::new(path.trim());
    let mut clean = PathBuf::new();
    for component in relative.components() {
        match component {
            std::path::Component::Normal(part) => clean.push(part),
            std::path::Component::CurDir => {}
            _ => anyhow::bail!("{path:?} must be a path inside the piece, like assets/style.css"),
        }
    }
    if clean.as_os_str().is_empty() {
        anyhow::bail!("give each file a path inside the piece, like index.html");
    }
    Ok(clean)
}

fn apply_to_pages(pages: &Path, input: &PagesToolInput) -> Result<String> {
    let piece_folder = || -> Result<PathBuf> {
        let piece = input.piece.as_deref().context("give the `piece` to use")?;
        Ok(pages.join(piece_folder_name(piece)?))
    };
    match input.action {
        PagesAction::Guide => Ok(PAGES_GUIDE.to_string()),
        PagesAction::List => list_pieces(pages),
        PagesAction::Read => {
            let folder = piece_folder()?;
            let path = folder.join(path_in_piece(
                input.path.as_deref().unwrap_or("index.html"),
            )?);
            std::fs::read_to_string(&path)
                .with_context(|| format!("couldn't read {}", path.display()))
        }
        PagesAction::Write => {
            let folder = piece_folder()?;
            if input.files.is_empty() {
                anyhow::bail!("give the `files` to save");
            }
            let mut targets = Vec::with_capacity(input.files.len());
            for file in &input.files {
                if file.content.len() > PAGES_FILE_LIMIT {
                    anyhow::bail!("{} is over 2 MB; split it into smaller files", file.path);
                }
                targets.push((folder.join(path_in_piece(&file.path)?), &file.content));
            }
            for (path, content) in &targets {
                write_atomically(path, content)?;
            }
            let names: Vec<String> = input
                .files
                .iter()
                .map(|file| file.path.trim().to_string())
                .collect();
            let mut summary = format!(
                "saved {} in {}: {}",
                plural(names.len(), "file"),
                folder.display(),
                names.join(", ")
            );
            let index = folder.join("index.html");
            if index.exists() {
                summary.push_str(&format!(
                    ". preview it with the browser tool at file://{}",
                    index.display()
                ));
            }
            Ok(summary)
        }
    }
}

fn list_pieces(pages: &Path) -> Result<String> {
    let entries = match std::fs::read_dir(pages) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok("asherin.pages has no pieces yet".to_string());
        }
        Err(error) => {
            return Err(error).with_context(|| format!("couldn't read {}", pages.display()));
        }
    };
    let mut pieces = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !entry.file_type()?.is_dir() || !name.starts_with("asherin.") {
            continue;
        }
        let mut files: Vec<String> = std::fs::read_dir(entry.path())?
            .filter_map(|file| file.ok())
            .map(|file| file.file_name().to_string_lossy().to_string())
            .collect();
        files.sort();
        pieces.push(format!("{name}: {}", files.join(", ")));
    }
    if pieces.is_empty() {
        return Ok("asherin.pages has no pieces yet".to_string());
    }
    pieces.sort();
    Ok(pieces.join("\n"))
}

pub struct PagesTool;

impl AgentTool for PagesTool {
    type Input = PagesToolInput;
    type Output = String;

    const NAME: &'static str = "pages";

    fn kind() -> acp::ToolKind {
        acp::ToolKind::Edit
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
            Ok(input) => match (input.action, input.piece.as_deref()) {
                (PagesAction::Guide, _) => "read how pages are made".into(),
                (PagesAction::List, _) => "look at asherin.pages".into(),
                (PagesAction::Read, Some(piece)) => format!("read {piece} in pages").into(),
                (PagesAction::Write, Some(piece)) => format!("write {piece} in pages").into(),
                _ => "pages".into(),
            },
            Err(_) => "pages".into(),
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
            if input.action == PagesAction::Write {
                let piece = input
                    .piece
                    .as_deref()
                    .ok_or_else(|| "give the `piece` to use".to_string())?;
                let folder = piece_folder_name(piece).map_err(|error| error.to_string())?;
                authorize(
                    Self::NAME,
                    format!(
                        "save {} in asherin.pages/{folder}",
                        plural(input.files.len(), "file")
                    ),
                    &event_stream,
                    cx,
                )
                .await?;
            }
            let pages = paths::pages_directory();
            cx.background_spawn(async move { apply_to_pages(&pages, &input) })
                .await
                .map_err(|error| format!("{error:#}"))
        })
    }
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
            diagram: None,
        }
    }

    fn node(id: &str, label: &str) -> DiagramNode {
        DiagramNode {
            id: id.to_string(),
            label: label.to_string(),
            note: None,
            color: None,
        }
    }

    fn link(from: &str, to: &str) -> DiagramLink {
        DiagramLink {
            from: from.to_string(),
            to: to.to_string(),
            label: None,
        }
    }

    #[test]
    fn diagrams_go_below_the_drawing_and_read_downward() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("board.json");
        std::fs::write(
            &path,
            r#"{"revision": 2, "items": [{"kind": "stroke", "points": [[10, 20], [40, 300]], "color": "ink", "width": 2}]}"#,
        )?;
        let input = BoardToolInput {
            action: BoardAction::Diagram,
            items: Vec::new(),
            indexes: Vec::new(),
            diagram: Some(BoardDiagram {
                title: Some("sample".to_string()),
                nodes: vec![
                    node("storage", "storage"),
                    node("app", "app"),
                    node("api", "api"),
                ],
                // The last link closes a loop back up the chain, which
                // mustn't lift storage to the top.
                links: vec![
                    link("app", "api"),
                    link("api", "storage"),
                    link("storage", "api"),
                ],
            }),
        };
        let drawn = apply_to_board(&path, &input)?;
        assert!(
            drawn.starts_with("drew a diagram of 3 parts and 3 links"),
            "{drawn}"
        );
        let board: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(board["revision"], 3);
        let items = board["items"].as_array().context("items")?;
        assert_eq!(items[0]["kind"], "stroke");
        assert_eq!(items[1]["text"], "sample");
        assert_eq!(items[1]["origin"][1], 364.0);
        let box_top = |label: &str| -> Option<f64> {
            let text = items
                .iter()
                .find(|item| item["kind"] == "text" && item["text"] == label)?;
            text["origin"][1].as_f64()
        };
        let (app, api, storage) = (
            box_top("app").context("app")?,
            box_top("api").context("api")?,
            box_top("storage").context("storage")?,
        );
        assert!(app < api && api < storage, "{app} {api} {storage}");
        let lines = items.iter().filter(|item| item["kind"] == "line").count();
        assert_eq!(lines, 9, "three arrows, each a line and a two-stroke head");
        Ok(())
    }

    #[test]
    fn pieces_get_their_own_folder_and_stay_in_it() -> Result<()> {
        assert_eq!(piece_folder_name("Sample Guide!")?, "asherin.sample-guide");
        assert_eq!(piece_folder_name("asherin.deck")?, "asherin.deck");
        assert!(piece_folder_name("  !! ").is_err());
        assert!(path_in_piece("../notes.md").is_err());
        assert!(path_in_piece("/etc/passwd").is_err());
        assert_eq!(
            path_in_piece("./assets/style.css")?,
            PathBuf::from("assets/style.css")
        );

        let pages = tempfile::tempdir()?;
        let write = PagesToolInput {
            action: PagesAction::Write,
            piece: Some("Sample Guide".to_string()),
            path: None,
            files: vec![
                PagesFile {
                    path: "index.html".to_string(),
                    content: "<h1>sample</h1>".to_string(),
                },
                PagesFile {
                    path: "assets/style.css".to_string(),
                    content: "h1 { color: teal }".to_string(),
                },
            ],
        };
        let saved = apply_to_pages(pages.path(), &write)?;
        assert!(saved.starts_with("saved 2 files in"), "{saved}");
        assert!(
            saved.contains("preview it with the browser tool"),
            "{saved}"
        );

        let list = PagesToolInput {
            action: PagesAction::List,
            piece: None,
            path: None,
            files: Vec::new(),
        };
        assert_eq!(
            apply_to_pages(pages.path(), &list)?,
            "asherin.sample-guide: assets, index.html"
        );
        let read = PagesToolInput {
            action: PagesAction::Read,
            piece: Some("sample guide".to_string()),
            path: None,
            files: Vec::new(),
        };
        assert_eq!(apply_to_pages(pages.path(), &read)?, "<h1>sample</h1>");
        Ok(())
    }

    #[test]
    fn diagrams_name_links_to_missing_parts() {
        let diagram = BoardDiagram {
            title: None,
            nodes: vec![node("app", "app")],
            links: vec![link("app", "database"), link("cache", "app")],
        };
        let error = lay_out_diagram(&diagram, 40.0).map(|_| ()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "links name parts that aren't in `nodes`: cache, database"
        );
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
