use anyhow::Context;
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use symphonia_script_compiler::{ScriptKind, SourceResolver, check, native_reference, script_kind};
use symphonia_script_tools::{SourceTree, StandardSources};

#[derive(Parser)]
#[command(about = "Check and format SymphoniaScript using Resonance's native API")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Host {
    Field,
    World,
    /// Menu controllers and their libraries.
    Menu,
    /// Read-only menu painters and their libraries.
    Paint,
    Model,
}

impl Host {
    fn kind(self) -> ScriptKind {
        match self {
            Self::Menu | Self::Paint => ScriptKind::Menu,
            Self::Field | Self::World => ScriptKind::Field,
            Self::Model => ScriptKind::Model,
        }
    }

    fn declarations(self) -> Vec<symphonia_script::authored::NativeDeclaration> {
        match self {
            Self::Field => resonance_events::authored::native_declarations(),
            Self::World => resonance_game::overworld::scripts::native_declarations(),
            Self::Menu => resonance_game::menu::script::native_declarations(),
            Self::Paint => resonance_game::menu::script::paint::native_declarations(),
            Self::Model => resonance_model_behavior::native_declarations(),
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Compile modules and their imports without starting the game.
    Check {
        /// Select a runtime host. Use paint for painters outside the menu::paint namespace.
        #[arg(long)]
        host: Option<Host>,
        /// Resolve std modules from this cooked asset directory.
        #[arg(long)]
        assets: Option<PathBuf>,
        /// Read .messages under this directory, mirroring the paths below ROOT.
        #[arg(long)]
        messages_root: Option<PathBuf>,
        root: String,
        #[arg(required = true)]
        modules: Vec<String>,
    },
    /// Format sources, preserving comments; defaults to all modules in ROOT.
    Fmt {
        #[arg(long)]
        check: bool,
        /// Resolve scenario dialogue labels while keeping translations separate.
        #[arg(long)]
        messages_root: Option<String>,
        root: String,
        modules: Vec<String>,
    },
    /// Print script signatures and named data types for the selected host.
    Api { host: Host },
    /// Print optional .sym node references from a model's current GLB skeleton.
    Nodes { model: PathBuf },
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    match args.command {
        Command::Check {
            host,
            assets,
            messages_root,
            root,
            modules,
        } => {
            let project = SourceTree::load_project(root)?
                .with_messages(messages_root.as_deref(), &modules)?;
            let generated = resonance_script_content::modules();
            let standard = assets
                .map(|assets| SourceTree::load(assets.join("scripts")))
                .transpose()?;
            let sources = StandardSources {
                project: &project,
                standard: standard
                    .as_ref()
                    .map(|tree| tree as &dyn SourceResolver)
                    .unwrap_or(&generated),
            };
            for module in &modules {
                let source = sources
                    .source(module)
                    .with_context(|| format!("module not found: {module}"))?;
                let kind = script_kind(module, source)?;
                let selected = host.or(match kind {
                    ScriptKind::Field => Some(Host::Field),
                    ScriptKind::Menu if module.starts_with("menu::paint::") => Some(Host::Paint),
                    ScriptKind::Menu => Some(Host::Menu),
                    ScriptKind::Model => Some(Host::Model),
                    ScriptKind::Library | ScriptKind::Scenario => None,
                    ScriptKind::Assets => anyhow::bail!(
                        "asset patch '{module}' requires its Rust metadata schema and inherited document or Library context; patches are checked when the containing filesystem mod is loaded. --assets here supplies standard script modules, not a patch target"
                    ),
                });
                anyhow::ensure!(
                    matches!(kind, ScriptKind::Library | ScriptKind::Scenario)
                        || selected.map(Host::kind) == Some(kind),
                    "{kind} script is incompatible with the selected host"
                );
                let natives = selected.map(Host::declarations).unwrap_or_default();
                let painter = matches!(selected, Some(Host::Paint));
                if let (ScriptKind::Library, Some(host)) = (kind, selected) {
                    symphonia_script_compiler::check_library(module, &sources, &natives, host.kind(), painter)
                } else if kind == ScriptKind::Menu && painter {
                    symphonia_script_compiler::compile_menu_painter(module, &sources, &natives).map(drop)
                } else {
                    check(module, &sources, &natives)
                }
                    .with_context(|| if kind == ScriptKind::Library && selected.is_none() {
                        format!("checking library '{module}' without host natives; for host services, check an entry importing this library or specify --host")
                    } else {
                        format!("checking {kind} script '{module}'")
                    })?;
            }
            println!("checked {} module(s)", modules.len());
        }
        Command::Fmt {
            check,
            messages_root,
            root,
            modules,
        } => {
            let mut command = vec!["fmt".into()];
            if check {
                command.push("--check".into());
            }
            if let Some(messages_root) = messages_root {
                command.extend(["--messages-root".into(), messages_root]);
            }
            command.push(root);
            command.extend(modules);
            symphonia_script_tools::run(command, &[], &mut std::io::stdout().lock())?;
        }
        Command::Api { host } => {
            let reference = match host {
                Host::Field => symphonia_script_compiler::native_reference_with_parameters(
                    resonance_events::authored::native_signatures(),
                ),
                Host::Menu => resonance_game::menu::script::native_reference(),
                Host::Paint => resonance_game::menu::script::paint::native_reference(),
                _ => native_reference(&host.declarations()),
            };
            print!("{reference}");
        }
        Command::Nodes { model } => {
            let bytes =
                std::fs::read(&model).with_context(|| format!("read model {}", model.display()))?;
            let names = resonance_content::animation::joint_names_from_glb(&bytes)?;
            print!(
                "{}",
                resonance_script_content::node_definitions(
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                )
            );
        }
    }
    Ok(())
}
