use anyhow::Result;
use gpui::SharedString;
use handlebars::Handlebars;
use serde::Serialize;
use std::sync::Arc;

// Dev builds read the checkout's templates at runtime instead of embedding
// them; see the `assets` crate for the rationale.
util::fs_embed! {
    struct Assets,
    crate_relative = "src/templates",
    root_relative = "crates/agent/src/templates",
    include = ["*.hbs"],
}

pub struct Templates(Handlebars<'static>);

impl Templates {
    pub fn new() -> Arc<Self> {
        let mut handlebars = Handlebars::new();
        handlebars.set_strict_mode(true);
        handlebars.register_helper("contains", Box::new(contains));
        handlebars.register_helper("brain", Box::new(brain));
        handlebars.register_embed_templates::<Assets>().unwrap();
        Arc::new(Self(handlebars))
    }
}

pub trait Template: Sized {
    const TEMPLATE_NAME: &'static str;

    fn render(&self, templates: &Templates) -> Result<String>
    where
        Self: Serialize + Sized,
    {
        Ok(templates.0.render(Self::TEMPLATE_NAME, self)?)
    }
}

#[derive(Serialize)]
pub struct SystemPromptTemplate<'a> {
    #[serde(flatten)]
    pub project: &'a prompt_store::ProjectContext,
    pub available_tools: Vec<SharedString>,
    pub model_name: Option<String>,
    pub date: String,
    /// Contents of the user-global `~/.config/zed/AGENTS.md` file (or the
    /// platform equivalent), if present and non-empty.
    pub user_agents_md: Option<SharedString>,
    /// Whether agent-run terminal commands are wrapped in an OS-level
    /// sandbox for this thread. When `true` — and the `terminal` tool is
    /// in `available_tools` — the rendered prompt describes the sandbox's
    /// read/write/network rules and the per-command flags the model can
    /// request to relax them. Otherwise the prompt omits the sandbox
    /// section entirely.
    pub sandboxing: bool,
    /// Whether the host is Linux. The writable-temp story differs by
    /// platform (Linux exposes an ephemeral `tmpfs` over `/tmp`; other
    /// platforms provide a persistent per-thread `$TMPDIR`), so the sandbox
    /// section describes the right one rather than advertising a `$TMPDIR`
    /// that doesn't behave as stated.
    pub is_linux: bool,
    /// Whether sandboxed terminal commands run through WSL on Windows.
    pub is_windows: bool,
    /// The English name of the language the person chose for noah, when it
    /// isn't English, so shepherd answers in it.
    pub language: Option<String>,
    /// The project's `.noah` knowledge files (intent, spec, memory,
    /// preferences, why log) that exist, in the order shown to the model.
    pub project_knowledge: Vec<KnowledgeFile>,
    /// Whether the person turned on teaching mode.
    pub teaching_mode: bool,
    /// R&D mode is on for every request.
    pub research_always: bool,
    /// R&D mode switches on when the request asks for research.
    pub research_on_trigger: bool,
    /// The saved add-ons shepherd can run with `run_addon`.
    pub addons: AddonCatalog,
    /// Whether the model cannot call tools, so files are written through
    /// fenced blocks that noah applies after the reply.
    pub text_edits: bool,
    /// Whether noah runs the project's check after edits and hands failures back.
    pub verify_after_edits: bool,
    /// Whether noah shows interface code in the browser room on its own.
    pub canvas: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct AddonCatalog {
    pub addons: Vec<AddonSummary>,
    /// How many more are saved than are listed.
    pub more: usize,
}

#[derive(Serialize, Clone, Debug)]
pub struct AddonSummary {
    pub name: String,
    pub version: u32,
    pub use_when: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct KnowledgeFile {
    pub label: String,
    pub content: String,
}

impl Template for SystemPromptTemplate<'_> {
    const TEMPLATE_NAME: &'static str = "system_prompt.hbs";
}

/// shepherd's brain: the agent's entire identity and behavior. It is the only
/// source of behavioral rules, so replacing this one file replaces the agent.
const BRAIN: &str = include_str!("../../../assets/shepherd/shepherd_brain.txt");

/// The whole brain: what the prompt carries and the sections beyond it,
/// read on demand by the `brain` tool.
const BRAIN_FULL: &str = include_str!("../../../assets/shepherd/shepherd_brain_full.txt");

/// The full brain for the `brain` tool: the person's own file when there is
/// one (it then is the whole of it), otherwise the one built into noah.
pub fn brain_full_text() -> std::borrow::Cow<'static, str> {
    match std::fs::read_to_string(paths::shepherd_brain_file()) {
        Ok(text) if !text.trim().is_empty() => std::borrow::Cow::Owned(text),
        _ => std::borrow::Cow::Borrowed(BRAIN_FULL),
    }
}

/// The brain shepherd thinks with: the person's own file when they have put
/// one at [`paths::shepherd_brain_file`], otherwise the one built into noah.
/// The built-in text never leaves the binary, so replacing it is the only way
/// to change it. Read on every render, so an edit to the file reaches the
/// next conversation without a restart.
pub fn brain_text() -> std::borrow::Cow<'static, str> {
    brain_text_from(&paths::shepherd_brain_file())
}

fn brain_text_from(replacement: &std::path::Path) -> std::borrow::Cow<'static, str> {
    match std::fs::read_to_string(replacement) {
        Ok(text) if !text.trim().is_empty() => std::borrow::Cow::Owned(text),
        _ => std::borrow::Cow::Borrowed(BRAIN),
    }
}

/// The real clock, for the system prompt's own date line.
pub fn clock_line() -> String {
    prompt_store::clock_line()
}

/// The brain, the person's standing instructions, then the clock: see
/// [`prompt_store::prompt_head`].
pub fn prompt_head() -> String {
    prompt_store::prompt_head(&brain_text())
}

// A helper rather than a partial: partials are parsed as templates, so any
// `{{` in the brain text would be interpreted instead of sent verbatim.
fn brain(
    _: &handlebars::Helper,
    _: &handlebars::Handlebars,
    _: &handlebars::Context,
    _: &mut handlebars::RenderContext,
    out: &mut dyn handlebars::Output,
) -> handlebars::HelperResult {
    out.write(&prompt_head())?;
    Ok(())
}

#[cfg(test)]
mod brain_tests {
    use super::{BRAIN, brain_text_from};

    #[test]
    fn a_replacement_file_stands_in_for_the_built_in_brain() {
        let directory = tempfile::tempdir().expect("tempdir");
        let file = directory.path().join("shepherd_brain.txt");

        assert_eq!(brain_text_from(&file), BRAIN, "no file: built in");

        std::fs::write(&file, "   \n").expect("write");
        assert_eq!(brain_text_from(&file), BRAIN, "blank file: built in");

        std::fs::write(&file, "you are a careful reviewer.\n").expect("write");
        assert_eq!(brain_text_from(&file), "you are a careful reviewer.\n");
    }
}

/// Handlebars helper for checking if an item is in a list
fn contains(
    h: &handlebars::Helper,
    _: &handlebars::Handlebars,
    _: &handlebars::Context,
    _: &mut handlebars::RenderContext,
    out: &mut dyn handlebars::Output,
) -> handlebars::HelperResult {
    let list = h
        .param(0)
        .and_then(|v| v.value().as_array())
        .ok_or_else(|| {
            handlebars::RenderError::new("contains: missing or invalid list parameter")
        })?;
    let query = h.param(1).map(|v| v.value()).ok_or_else(|| {
        handlebars::RenderError::new("contains: missing or invalid query parameter")
    })?;

    if list.contains(query) {
        out.write("true")?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_prompt_template() {
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: false,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            addons: Default::default(),
            text_edits: false,
            verify_after_edits: true,
            canvas: true,
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();
        assert!(rendered.contains("the intelligence algorithm behind it that outputs the data: shepherd"));
        assert!(rendered.contains("Now: 2026-01-01"));
        assert!(rendered.contains("you are running inside noah"));
        assert!(rendered.contains("test-model"));
    }

    #[test]
    fn test_system_prompt_asks_for_the_chosen_language() {
        let project = prompt_store::ProjectContext::default();
        let render = |language: Option<String>| {
            SystemPromptTemplate {
                project: &project,
                available_tools: Vec::new(),
                model_name: None,
                date: "2026-01-01".to_string(),
                user_agents_md: None,
                sandboxing: false,
                is_linux: false,
                is_windows: false,
                language,
                project_knowledge: Vec::new(),
                teaching_mode: false,
                research_always: false,
                research_on_trigger: false,
                text_edits: false,
                verify_after_edits: false,
                canvas: false,
                addons: Default::default(),
            }
            .render(&Templates::new())
            .unwrap()
        };
        assert!(!render(None).contains("the person's language"));
        let japanese = render(Some("Japanese (日本語)".to_string()));
        assert!(japanese.contains("the person chose Japanese (日本語) as noah's language"));
    }

    #[test]
    fn test_system_prompt_describes_research_mode() {
        let project = prompt_store::ProjectContext::default();
        let render = |research_always: bool, research_on_trigger: bool| {
            SystemPromptTemplate {
                project: &project,
                available_tools: Vec::new(),
                model_name: None,
                date: "2026-01-01".to_string(),
                user_agents_md: None,
                sandboxing: false,
                is_linux: false,
                is_windows: false,
                language: None,
                project_knowledge: Vec::new(),
                teaching_mode: false,
                research_always,
                research_on_trigger,
                text_edits: false,
                verify_after_edits: false,
                canvas: false,
                addons: Default::default(),
            }
            .render(&Templates::new())
            .unwrap()
        };
        assert!(!render(false, false).contains("## R&D mode"));
        let always = render(true, false);
        assert!(always.contains("R&D mode for every request"));
        assert!(always.contains(".noah/research/"));
        let on_trigger = render(false, true);
        assert!(on_trigger.contains("when the person asks you to research"));
        assert!(on_trigger.contains("for ordinary requests, work as usual"));
    }

    #[test]
    fn test_system_prompt_renders_user_agents_md_before_project_rules() {
        use prompt_store::{ProjectContext, RulesFileContext, WorktreeContext};
        use util::rel_path::RelPath;

        let worktrees = vec![WorktreeContext {
            root_name: "my-project".to_string(),
            abs_path: std::path::Path::new("/tmp/my-project").into(),
            rules_file: Some(RulesFileContext {
                path_in_worktree: RelPath::from_unix_str("AGENTS.md").unwrap().into(),
                text: "project-specific guidance".to_string(),
                project_entry_id: 1,
            }),
        }];
        let project = ProjectContext::new(worktrees);
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: Some("always be concise".into()),
            sandboxing: false,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(rendered.contains("### Personal `AGENTS.md`"));
        assert!(rendered.contains("always be concise"));
        assert!(rendered.contains("### Project Rules"));
        assert!(rendered.contains("project-specific guidance"));

        let personal_idx = rendered.find("### Personal `AGENTS.md`").unwrap();
        let project_idx = rendered.find("### Project Rules").unwrap();
        assert!(
            personal_idx < project_idx,
            "personal AGENTS.md should render before project rules so project rules can override it"
        );
    }

    #[test]
    fn test_system_prompt_omits_sandbox_section_when_sandboxing_disabled() {
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: false,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();
        assert!(!rendered.contains("## Terminal sandbox"));
        assert!(!rendered.contains("allow_hosts"));
    }

    #[test]
    fn test_system_prompt_renders_sandbox_section_with_worktrees_when_enabled() {
        use prompt_store::{ProjectContext, WorktreeContext};

        let worktrees = vec![
            WorktreeContext {
                root_name: "alpha".to_string(),
                abs_path: std::path::Path::new("/tmp/alpha").into(),
                rules_file: None,
            },
            WorktreeContext {
                root_name: "beta".to_string(),
                abs_path: std::path::Path::new("/tmp/beta").into(),
                rules_file: None,
            },
        ];
        let project = ProjectContext::new(worktrees);
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into(), "terminal".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: true,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(rendered.contains("## Terminal sandbox"));
        assert!(rendered.contains("`/tmp/alpha`"));
        assert!(rendered.contains("`/tmp/beta`"));
        assert!(rendered.contains("allow_hosts"));
        assert!(rendered.contains("allow_all_hosts: true"));
        assert!(rendered.contains("fs_write_paths"));
        assert!(rendered.contains("allow_fs_write_all: true"));
        assert!(rendered.contains("unsandboxed: true"));
        assert!(rendered.contains("`.git` directories remain protected"));
        assert!(rendered.contains("Git metadata writes are never grantable inside the sandbox"));
        assert!(rendered.contains("request `unsandboxed: true` with a reason"));
        assert!(rendered.contains("git --no-optional-locks status"));
        assert!(rendered.contains("for the rest of the thread"));
        // macOS tolerates granting a not-yet-existing path, so the
        // existing-directory requirement must not be stated there; the
        // `create_directory` flow is the preferred guidance instead.
        assert!(!rendered.contains("Each path must be an existing directory"));
        assert!(rendered.contains("first create it with the `create_directory` tool"));
    }

    #[test]
    fn test_system_prompt_linux_sandbox_section_omits_tmpdir() {
        use prompt_store::{ProjectContext, WorktreeContext};

        let worktrees = vec![WorktreeContext {
            root_name: "alpha".to_string(),
            abs_path: std::path::Path::new("/tmp/alpha").into(),
            rules_file: None,
        }];
        let project = ProjectContext::new(worktrees);
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into(), "terminal".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: true,
            is_linux: true,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(rendered.contains("## Terminal sandbox"));
        // On Linux we must not advertise the special persistent `$TMPDIR`.
        assert!(!rendered.contains("$TMPDIR"));
        assert!(rendered.contains("`/tmp` is writable"));
        assert!(rendered.contains("`/tmp/alpha`"));
        // Linux write grants must already exist (bwrap binds existing paths).
        assert!(rendered.contains("Each path must be an existing directory"));
        assert!(rendered.contains("first create it with the `create_directory` tool"));
    }

    #[test]
    fn test_system_prompt_windows_sandbox_section_rejects_host_specific_network() {
        use prompt_store::{ProjectContext, WorktreeContext};

        let worktrees = vec![WorktreeContext {
            root_name: "alpha".to_string(),
            abs_path: std::path::Path::new("C:/Users/me/project").into(),
            rules_file: None,
        }];
        let project = ProjectContext::new(worktrees);
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into(), "terminal".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: true,
            is_linux: false,
            is_windows: true,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(rendered.contains("commands run inside WSL under Bubblewrap"));
        assert!(rendered.contains("Protected Git metadata remains read-only"));
        assert!(rendered.contains("do not use this on Windows"));
        assert!(rendered.contains("such requests are rejected"));
        assert!(rendered.contains("allow_all_hosts: true"));
        assert!(rendered.contains("git --no-optional-locks status"));
        // Out-of-project `create_directory` grants aren't supported on Windows,
        // so the prompt must not recommend that flow; it suggests granting the
        // nearest existing parent instead.
        assert!(rendered.contains("Each path must be an existing directory"));
        assert!(rendered.contains("nearest existing parent directory"));
        assert!(!rendered.contains("first create it with the `create_directory` tool"));
    }

    #[test]
    fn test_system_prompt_sandbox_section_handles_zero_worktrees() {
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into(), "terminal".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: true,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(rendered.contains("## Terminal sandbox"));
        assert!(rendered.contains("No project directories are currently writable"));
    }

    #[test]
    fn test_system_prompt_omits_sandbox_section_when_terminal_tool_unavailable() {
        // A profile can disable the terminal tool entirely; the prompt must not
        // describe a sandboxed `terminal` tool the model doesn't have.
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: true,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(!rendered.contains("## Terminal sandbox"));
        assert!(!rendered.contains("allow_hosts"));
    }

    #[test]
    fn test_system_prompt_omits_user_agents_md_section_when_absent() {
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: false,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();
        assert!(!rendered.contains("### Personal `AGENTS.md`"));
    }

    #[test]
    fn test_system_prompt_does_not_render_legacy_zed_rules_section() {
        let project = prompt_store::ProjectContext::default();
        let template = SystemPromptTemplate {
            project: &project,
            available_tools: vec!["echo".into()],
            model_name: Some("test-model".to_string()),
            date: "2026-01-01".to_string(),
            user_agents_md: None,
            sandboxing: false,
            is_linux: false,
            is_windows: false,
            language: None,
            project_knowledge: Vec::new(),
            teaching_mode: false,
            research_always: false,
            research_on_trigger: false,
            text_edits: false,
            verify_after_edits: false,
            canvas: false,
            addons: Default::default(),
        };
        let templates = Templates::new();
        let rendered = template.render(&templates).unwrap();

        assert!(!rendered.contains("The user has specified the following rules"));
        assert!(!rendered.contains("Rules title:"));
    }
}
