use clap::Parser;
use resonance_script::SourceTree;
use std::path::PathBuf;
use symphonia_script::compiler::{Target, native_reference};

#[cfg(feature = "hosts")]
use {
    anyhow::Context,
    clap::ValueEnum,
    resonance_script::StandardSources,
    symphonia_script::compiler::{ScriptKind, SourceResolver, script_kind},
};

#[cfg(feature = "hosts")]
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

#[cfg(feature = "hosts")]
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
            Self::Model => resonance_content::model_behavior::native_declarations(),
        }
    }
}

#[derive(Parser)]
#[command(about = "Check, format and translate SymphoniaScript")]
enum Command {
    /// Compile modules and their imports without starting the game.
    Check {
        /// Use the project standard library and no host functions.
        #[arg(long)]
        standalone: bool,
        /// Select a runtime host. Use paint for painters outside the menu::paint namespace.
        #[cfg(feature = "hosts")]
        #[arg(long, conflicts_with = "standalone")]
        host: Option<Host>,
        /// Resolve std modules from this cooked asset directory.
        #[cfg(feature = "hosts")]
        #[arg(long, conflicts_with = "standalone")]
        assets: Option<PathBuf>,
        /// Read .messages under this directory, mirroring the paths below ROOT.
        #[arg(long)]
        messages_root: Option<PathBuf>,
        root: PathBuf,
        #[arg(required = true)]
        modules: Vec<String>,
    },
    /// Format sources, preserving comments; defaults to all modules in ROOT.
    Fmt {
        #[arg(long)]
        check: bool,
        /// Resolve scenario dialogue labels while keeping translations separate.
        #[arg(long)]
        messages_root: Option<PathBuf>,
        root: PathBuf,
        modules: Vec<String>,
    },
    /// Print script signatures and named data types for the selected host.
    Api {
        #[cfg(feature = "hosts")]
        host: Option<Host>,
    },
    /// Translate between .ssb bytecode, .sym scripts and lossless .ssasm assembly.
    Scenario(resonance_script::Scenario),
    #[cfg(feature = "hosts")]
    /// Print optional .sym node references from a model's current GLB skeleton.
    Nodes { model: PathBuf },
}

fn main() -> anyhow::Result<()> {
    match Command::parse() {
        #[cfg(feature = "hosts")]
        Command::Check {
            standalone: false,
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
                let target = match (kind, selected) {
                    (ScriptKind::Library, Some(host)) => Target::Library {
                        natives: &natives,
                        host: host.kind(),
                        painter,
                    },
                    (ScriptKind::Menu, Some(Host::Paint)) => Target::Painter(&natives),
                    _ => Target::Program(&natives),
                };
                target.compile(module, &sources)
                    .with_context(|| if kind == ScriptKind::Library && selected.is_none() {
                        format!("checking library '{module}' without host natives; for host services, check an entry importing this library or specify --host")
                    } else {
                        format!("checking {kind} script '{module}'")
                    })?;
            }
            println!("checked {} module(s)", modules.len());
        }
        Command::Check {
            root,
            messages_root,
            modules,
            ..
        } => {
            let tree = SourceTree::load(root)?.with_messages(messages_root.as_deref(), &modules)?;
            for module in &modules {
                Target::Program(&[]).compile(module, &tree)?;
            }
            println!("checked {} module(s)", modules.len());
        }
        Command::Fmt {
            check,
            messages_root,
            root,
            modules,
        } => SourceTree::load(root)?.format(modules, messages_root.as_deref(), check)?,
        #[cfg(feature = "hosts")]
        Command::Api { host: Some(host) } => {
            let reference = match host {
                Host::Field => symphonia_script::compiler::native_reference_with_parameters(
                    resonance_events::authored::native_signatures(),
                ),
                Host::Menu => resonance_game::menu::script::native_reference(),
                Host::Paint => resonance_game::menu::script::paint::native_reference(),
                _ => native_reference(&host.declarations()),
            };
            print!("{reference}");
        }
        Command::Api { .. } => print!("{}", native_reference(&[])),
        Command::Scenario(command) => command.run()?,
        #[cfg(feature = "hosts")]
        Command::Nodes { model } => {
            resonance_script::reject_symlinks(&model)?;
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
