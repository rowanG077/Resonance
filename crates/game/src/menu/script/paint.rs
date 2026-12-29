//! A paint pass starts from scratch with a snapshot of script state,
//! read-only gameplay queries and the drawing primitives below.
use super::{Assets, Draw, Reply, equip, painting, painting::Surface, read};
use crate::menu::equipment;
use anyhow::{Context, Result, ensure};
use resonance_content::font::BitmapFont;
use std::{collections::BTreeMap, fmt::Write, sync::Arc};
use symphonia_script::{
    Program,
    authored::{AssetDeclaration, AssetReference, NativeDeclaration, State, Type},
};
use symphonia_script::{
    authored::Type::{Bool, F32, I32},
    stdlib::{TEXT, TextStore},
};
use symphonia_script_vm::{
    AuthoredBindings as NativeBindings, Host, Memory, NativeResult, RunEvent, Vm,
};

pub mod art;
pub mod query;

const INSTRUCTION_LIMIT: u32 = 100_000;
pub(super) const CAPTION: Type = variants!(
    "game::paint::Caption",
    Key(Type::String) = 0,
    Artwork(Type::String, Type::String) = 1,
    InventoryTab(I32) = 2,
    StrategyGroup(I32) = 3,
);

// Rich text additionally contains styled spans and inline controller icons.
const RICH_TEXT: Type = Type::Handle("game::paint::RichText");

/// The other endpoint of the same script instance. Both render passes
/// use the same time fraction, even when sampling from the later tick.
#[derive(Clone, Copy)]
pub struct Interpolation<'a> {
    pub other: &'a super::UiState,
    pub alpha: f32,
    pub reverse: bool,
}

const INTERPOLATION: Type =
    record!("game::paint::Interpolation", alpha: Type::F32, reverse: Type::Bool);

pub fn menu_label<'a>(labels: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str> {
    labels
        .get(key)
        .map(String::as_str)
        .with_context(|| format!("menu label {key:?} was not prepared"))
}

/// The presentation layer supplies a read-only view of game data and owns
/// the drawing output and any text handles for the duration of this pass.
pub trait Canvas: query::View {
    fn prediction(&self) -> Option<Interpolation<'_>> {
        None
    }

    fn menu(&self) -> Result<&crate::menu::Menu> {
        anyhow::bail!("no menu")
    }
    fn party(&self) -> Result<&resonance_events::party::Party> {
        anyhow::bail!("no party")
    }
    fn data(&self) -> Result<&resonance_content::menu_data::MenuData> {
        anyhow::bail!("no menu data")
    }
    fn service_view(&self) -> Result<super::ServiceView<'_>> {
        anyhow::bail!("no field service")
    }
    fn library(&self) -> Option<&resonance_content::library::Library> {
        None
    }
    fn experience(&self) -> &[u32] {
        self.session().map_or(&[], |s| s.experience.as_slice())
    }
    fn session(&self) -> Result<&resonance_content::session::SessionData> {
        Ok(&self
            .menu()?
            .resources
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no session"))?
            .session)
    }
    fn projection(&self) -> crate::menu::stats::Projection<'_> {
        Default::default()
    }
    fn tech_page(&self) -> Result<crate::menu::techniques::Page<'_>> {
        anyhow::bail!("no techniques")
    }
    fn strategy_page(&self) -> Result<crate::menu::strategy::Page<'_>> {
        anyhow::bail!("no strategy")
    }
    fn unison_page(&self) -> Result<crate::menu::unison::Page<'_>> {
        anyhow::bail!("no unison")
    }
    fn battle_items(&self) -> Option<&[crate::menu::items::ItemRow]> {
        None
    }
    /// Committed stats and equipped slots can be read even when Equip is locked.
    fn equipment(&self, _require_access: bool) -> Result<equipment::Page<'_>> {
        anyhow::bail!("equipment is unavailable on this canvas")
    }

    fn font(&self) -> Option<&BitmapFont> {
        None
    }
    fn draw(&mut self, command: Draw) -> Result<()> {
        anyhow::bail!("unsupported menu command {command:?}")
    }

    fn text_store(&mut self) -> Option<&mut TextStore> {
        None
    }
    fn art(&self) -> Option<&resonance_content::menu::MenuArt> {
        None
    }
    fn caption_override(&self, _key: &str) -> Option<String> {
        None
    }
    fn call(&mut self, op: Operation) -> Result<i32> {
        anyhow::bail!("unsupported drawing operation {op:?}")
    }
}

struct Painter<'a> {
    assets: Assets<'a>,
    program: &'a Program,
    ui: &'a super::UiState,
    context: Option<&'a super::ui::PaintContext>,
    predicted: bool,
    canvas: &'a mut dyn Canvas,
    calls_left: usize,
    glyphs: usize,
    cache: read::Cache,
}

impl painting::Surface for Painter<'_> {
    fn program(&self) -> &Program {
        self.program
    }
    fn glyphs(&mut self) -> &mut usize {
        &mut self.glyphs
    }
    fn caption_override(&self, key: &str) -> Option<String> {
        self.canvas.caption_override(key)
    }
    fn measure(&mut self, args: &[i32]) -> Reply {
        self.invoke(
            "game::paint::measure",
            Operation::Measure(args.try_into().unwrap()),
            true,
        )
    }
    fn draw(&mut self, command: Draw) -> super::Reply {
        self.charge()?;
        self.canvas
            .draw(command)
            .map_err(|error| error.to_string())?;
        Ok(super::DONE)
    }
}

impl read::Read for Painter<'_> {
    fn context(&self) -> super::ui::ContextValues {
        self.context.map(|c| c.values).unwrap_or_default()
    }
    fn link(&self, root: bool, index: i32, texts: &mut TextStore) -> Reply {
        self.context
            .ok_or("no menu entries")?
            .link(root, index, texts)
    }
    fn cache(&mut self) -> &mut read::Cache {
        &mut self.cache
    }
    fn font(&self) -> Option<&BitmapFont> {
        self.canvas.font()
    }
    fn library(&self) -> Option<&resonance_content::library::Library> {
        self.canvas
            .library()
            .or(self.assets.session)
            .or(self.assets.menus)
    }
    fn art(&self) -> Option<&resonance_content::menu::MenuArt> {
        self.canvas.art()
    }
    fn experience(&self) -> &[u32] {
        self.canvas.experience()
    }
    fn session(&self) -> Result<&resonance_content::session::SessionData, String> {
        self.canvas.session().map_err(|e| e.to_string())
    }
    fn projection(&self) -> crate::menu::stats::Projection<'_> {
        self.canvas.projection()
    }
    fn roster(&self) -> Result<crate::menu::techniques::Page<'_>, String> {
        self.canvas.tech_page().map_err(|e| e.to_string())
    }
    fn equipment(
        &mut self,
        require_access: bool,
    ) -> Result<(equipment::Page<'_>, &mut equip::Cache), String> {
        let page = self
            .canvas
            .equipment(require_access)
            .map_err(|error| error.to_string())?;
        Ok((page, &mut self.cache.equipment))
    }
    fn charge_read(&mut self) -> Result<(), String> {
        self.charge()
    }
    fn menu(&self) -> Result<&crate::menu::Menu, String> {
        self.canvas.menu().map_err(|e| e.to_string())
    }
    fn party(&self) -> Result<&resonance_events::party::Party, String> {
        self.canvas.party().map_err(|e| e.to_string())
    }
    fn data(&self) -> Result<&resonance_content::menu_data::MenuData, String> {
        self.canvas.data().map_err(|e| e.to_string())
    }
    fn service_view(&self) -> Result<super::ServiceView<'_>, String> {
        self.canvas.service_view().map_err(|e| e.to_string())
    }
    fn tech(
        &mut self,
    ) -> Result<(crate::menu::techniques::Page<'_>, &mut super::tech::Cache), String> {
        Ok((
            self.canvas.tech_page().map_err(|e| e.to_string())?,
            &mut self.cache.tech,
        ))
    }
    fn unison(&self) -> Result<crate::menu::unison::Page<'_>, String> {
        self.canvas.unison_page().map_err(|e| e.to_string())
    }
    fn strategy(&self) -> Result<crate::menu::strategy::Page<'_>, String> {
        self.canvas.strategy_page().map_err(|e| e.to_string())
    }
    fn battle_items(&self) -> Option<&[crate::menu::items::ItemRow]> {
        self.canvas.battle_items()
    }
    fn access(&self) -> Option<super::Page> {
        self.context.and_then(|c| c.access)
    }
    fn service(&self, service: super::Service) -> Result<&crate::menu::Menu, String> {
        let menu = self.menu()?;
        if !menu.has_party() || !menu.supports_service(service, None) {
            return Err("unavailable menu service".into());
        }
        Ok(menu)
    }
    fn menu_and_cache(&mut self) -> Result<(&crate::menu::Menu, &mut read::Cache), String> {
        Ok((
            self.canvas.menu().map_err(|e| e.to_string())?,
            &mut self.cache,
        ))
    }
}

impl Painter<'_> {
    fn sample(&self) -> &super::UiState {
        if self.predicted {
            self.canvas.prediction().map_or(self.ui, |p| p.other)
        } else {
            self.ui
        }
    }

    fn charge(&mut self) -> Result<(), String> {
        self.calls_left = self
            .calls_left
            .checked_sub(1)
            .ok_or("paint call budget exhausted")?;
        Ok(())
    }

    fn invoke(&mut self, name: &str, op: Operation, returns_value: bool) -> Reply {
        self.charge()?;
        if let Operation::Portrait([tag, i, j, ..]) = op
            && matches!(art::portrait(tag, i, j), Ok(art::Portrait::Saved(..)))
        {
            super::slots::browser(self)?;
        }
        let result = self
            .canvas
            .call(op)
            .map_err(|error| format!("{name}: {error:#}"))?;
        Ok(NativeResult::Continue(returns_value.then_some(result)))
    }
}

// One declaration fixes both the script signature and the width of the
// operands matched by render backends. Only paint-time operations live here.
macro_rules! canvas_api {
    ($($op:ident => $module:ident::$name:ident($($arg:ident: $ty:expr),*) $(-> $ret:expr)?;)*) => {
        #[derive(Clone,Copy,Debug)]
        pub enum Operation {
            Measure([i32; 2]),
            $($op([i32; 0 $(+ $ty.slots())*]),)*
        }
        impl Painter<'_> {
            const fn bindings(api: NativeBindings<Self>) -> NativeBindings<Self> {
                menu_api! { @register api;
                    $($module::$name($($arg: $ty),*) $(-> $ret)? => |host, args| {
                        const NAME: &str = concat!("game::", stringify!($module), "::", stringify!($name));
                        const RESULT: Option<Type> = menu_api!(@result $($ret)?);
                        // The declaration above fixes the exact VM slot count.
                        host.invoke(NAME, Operation::$op(args.try_into().unwrap()), RESULT.is_some())
                    };)*
                }
            }
        }
    };
}

canvas_api! {
    HalfCells => paint::half_cells(text: TEXT) -> I32;
    Wrapped => paint::wrapped(text: TEXT, width: F32, max_width: F32) -> TEXT;
    RichWidth => paint::rich_width(text: RICH_TEXT, line: I32, width: F32) -> F32;
    RichLines => paint::rich_lines(text: RICH_TEXT) -> I32;
    RichLine => paint::rich_line(text: RICH_TEXT, line: I32, x: F32, y: F32, width: F32);
    HeadingMark => paint::heading_mark(x: F32, y: F32, width: F32) -> F32;
    Prompt => paint::prompt(action: art::BUTTON, x: F32, y: F32, size: F32, default_keys: Bool);
    Button => paint::button(button_id: I32, x: F32, y: F32);
    Line => paint::line(x0: F32, y0: F32, x1: F32, y1: F32, thickness: F32);
    Plane => paint::plane(n: I32);
    Opacity => paint::opacity(alpha: I32);
    Offset => paint::offset(dx: F32, dy: F32);
    Scroll => paint::scroll(top: F32, bottom: F32, shift: F32);
    Fit => paint::fit(w: F32, h: F32, aspect_width: I32, aspect_height: I32);
    Portrait => paint::portrait(source: art::PORTRAIT, x: F32, y: F32);
    Glyphs => paint::glyphs(font: art::FONT, text: TEXT, x: F32, y: F32, w: F32, h: F32, advance: F32, skew: F32, upper: I32, lower: I32);
    BindingIcons => paint::binding_icons(source: art::BINDING_SOURCE, separator: TEXT, x: F32, y: F32, w: F32, h: F32);
}

impl Host for Painter<'_> {
    fn text_store(&mut self) -> Option<&mut TextStore> {
        self.canvas.text_store()
    }

    fn load_menu_state(&self, slot: &State) -> Result<Option<i32>, String> {
        Ok(self.sample().read(slot))
    }

    fn resolve_asset(&self, declaration: &AssetDeclaration) -> Result<AssetReference, String> {
        self.assets.resolve(declaration)
    }

    fn validate_asset(&self, reference: &AssetReference, kind: &str) -> Result<(), String> {
        self.assets.validate(reference, kind)
    }

    const AUTHORED_NATIVES: NativeBindings<Self> = {
        let api = Self::bindings(painting::shared(read::bindings::<Self>()));
        let api = menu_api! { @register api;
            paint::texture(source: art::TEXTURE, x: F32, y: F32, w: F32, h: F32) => |h,a| {
                let (source, rect) = art::Texture::decode(a).map_err(|e| e.to_string())?;
                if matches!(source, art::Texture::Screenshot(_)) {
                    super::slots::browser(h)?;
                }
                h.draw(Draw::Texture(source,rect))
            };
            paint::prediction(enabled: Bool) -> INTERPOLATION => |host,args| {
                host.charge()?;
                host.predicted = args[0] != 0;
                let (alpha, reverse) = host.canvas.prediction()
                    .map_or((0., false), |p| (p.alpha, p.reverse));
                Ok(NativeResult::Values(vec![alpha.to_bits() as i32, reverse.into()]))
            };
        };
        query::bindings(api)
    };
}

pub fn native_declarations() -> Vec<NativeDeclaration> {
    Painter::AUTHORED_NATIVES.declarations().collect()
}

pub fn native_reference() -> String {
    symphonia_script_compiler::native_reference_with_parameters(
        Painter::AUTHORED_NATIVES.signatures(),
    )
}

pub(super) fn run_with_ui(
    program: Arc<Program>,
    assets: Assets<'_>,
    ui: &super::UiState,
    context: Option<&super::ui::PaintContext>,
    canvas: &mut dyn Canvas,
) -> Result<()> {
    let mut vm = Vm::new(program.clone(), program.entry())?;
    let mut painter = Painter {
        assets,
        ui,
        context,
        predicted: false,
        program: &program,
        canvas,
        calls_left: super::MAX_COMMANDS,
        glyphs: 0,
        cache: Default::default(),
    };
    let outcome = vm
        .run(&mut painter, &mut Memory::default(), INSTRUCTION_LIMIT)
        .map_err(|error| {
            let mut message = format!("menu paint: {error}");
            for frame in vm.source_trace(error.pc) {
                write!(message, "\n  in {}", frame.function).unwrap();
                if let Some(at) = frame.location {
                    write!(message, " ({}:{}:{})", at.file, at.line, at.column).unwrap();
                }
            }
            anyhow::Error::msg(message)
        })?;
    ensure!(
        outcome.event == RunEvent::Halted,
        "menu paint cannot suspend"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn run(program: Arc<Program>, canvas: &mut dyn Canvas) -> Result<()> {
        run_with_ui(
            program,
            Default::default(),
            &Default::default(),
            Default::default(),
            canvas,
        )
    }

    fn compile(source: String) -> Result<Arc<Program>> {
        let sources = BTreeMap::from([("fixture".to_owned(), source)]);
        let compiled = symphonia_script_compiler::compile_menu_painter(
            "fixture",
            &sources,
            &native_declarations(),
        )?;
        Ok(Arc::new(compiled.program))
    }

    fn program(body: &str) -> Result<Arc<Program>> {
        compile(format!(
            "script menu; use game::paint; pub task run() {{ {body} }}"
        ))
    }

    #[derive(Default)]
    struct Probe {
        draws: usize,
        bindings: Vec<art::BindingSource>,
        texts: TextStore,
    }

    impl query::View for Probe {}
    impl Canvas for Probe {
        fn text_store(&mut self) -> Option<&mut TextStore> {
            Some(&mut self.texts)
        }
        fn draw(&mut self, _: Draw) -> Result<()> {
            self.draws += 1;
            Ok(())
        }
        fn call(&mut self, op: Operation) -> Result<i32> {
            let Operation::BindingIcons([tag, i, caster, id, separator, x, y, w, h]) = op else {
                anyhow::bail!("unexpected canvas call")
            };
            assert_eq!(self.texts.text(separator).unwrap(), "+");
            self.bindings.push(art::binding_source(tag, i, caster, id)?);
            assert_eq!(art::rect(x, y, w, h)?, [0.5, 1., 32., 16.]);
            Ok(99)
        }
    }

    #[test]
    fn declared_items_and_links_survive_frame_replay_without_a_live_menu() -> Result<()> {
        use super::super::catalog::tests::{library, prepare};
        use crate::menu::{Menu, Page};
        let files = [
            (
                "menus/main/screen.jsonc",
                r#"{"module":"screen","paint":"background"}"#,
            ),
            (
                "scripts/screen.sym",
                "script menu; pub task run() { game::page::paint(); await game::ui::next_tick(); }",
            ),
            (
                "scripts/background.sym",
                r#"script menu;
                use game::items::Item;
                asset Apple: Item = "items/apple";
                asset Orange: Item = "items/orange";
                fn is_apple(item: Item) -> bool { return item == Apple; }
                pub task run() {
                    if game::ui::context().links == 1 && game::ui::link(0).enabled
                        && std::text::length(game::ui::root_link(0).label) == 5
                        && is_apple(Apple) && !is_apple(Orange) {
                        game::paint::cursor(1.0,1.0,game::paint::Cursor::Animated);
                    }
                }"#,
            ),
            (
                "menus/notes/screen.jsonc",
                r#"{"module":"screen","entries":{"menus/main":{"label":"Notes","order":1}}}"#,
            ),
            ("items/apple/item.jsonc", r#"{"category":"gel"}"#),
            ("items/orange/item.jsonc", r#"{"category":"gel"}"#),
        ];
        let missing = prepare(&library(&files[..files.len() - 1])?).unwrap_err();
        assert!(
            format!("{missing:#}").contains("items/orange"),
            "{missing:#}"
        );

        let mut menu = Menu::new(Page::Main, None, false);
        menu.install_scripts(Arc::new(prepare(&library(&files)?)?))?;
        menu.prime_page()?;
        let frame = menu.script_frame().unwrap().clone();
        drop(menu);
        let mut probe = Probe::default();
        frame.run_paint(&mut probe)?;
        frame.run_paint(&mut probe)?;
        assert_eq!(probe.draws, 2);
        Ok(())
    }

    #[test]
    fn a_child_painter_cannot_read_its_callers_files() -> Result<()> {
        use super::super::{Catalog, Menu, Mode, Page};
        struct Browser<'a>(&'a Menu);
        impl query::View for Browser<'_> {}
        impl Canvas for Browser<'_> {
            fn menu(&self) -> Result<&Menu> {
                Ok(self.0)
            }
        }
        for read in [
            "let files = game::slots::directory();",
            "game::paint::texture(Texture::Screenshot(0), 0.0, 0.0, 1.0, 1.0);",
            "game::paint::portrait(Portrait::Saved(0, 0), 0.0, 0.0);",
        ] {
            let probe = format!(
                "script menu; use game::paint::Texture; use game::paint::Portrait; pub task run() {{ {read} }}"
            );
            let catalog = Catalog::stock_overlay(&[
                (
                    "scripts/menu/load.sym",
                    r#"script menu; use game::ui; asset Child: ui::Screen = "menus/child";
                pub task run() { let result = await ui::push(Child); }"#,
                ),
                (
                    "menus/child/screen.jsonc",
                    r#"{"module":"child","paint":"probe"}"#,
                ),
                (
                    "scripts/child.sym",
                    "script menu; pub task run() { game::page::paint(); await game::ui::next_tick(); }",
                ),
                ("scripts/probe.sym", &probe),
            ])?;
            let mut menu = Menu::new(Page::Slots(Mode::Load), None, false);
            menu.install_scripts(Arc::new(catalog))?;
            assert_eq!(menu.take_command(), Some(crate::menu::Command::ReadSlots));
            menu.finish(None);
            menu.prime_page()?;
            let error = menu
                .script_frame()
                .unwrap()
                .run_paint(&mut Browser(&menu))
                .unwrap_err();
            assert!(
                format!("{error:#}").contains("page unavailable"),
                "{error:#}"
            );
        }
        Ok(())
    }

    #[test]
    fn prediction_samples_typed_state_without_leaking_to_the_next_read() -> Result<()> {
        struct Samples(Option<super::super::UiState>, Vec<i32>);
        impl query::View for Samples {}
        impl Canvas for Samples {
            fn prediction(&self) -> Option<Interpolation<'_>> {
                self.0.as_ref().map(|other| Interpolation {
                    other,
                    alpha: 0.5,
                    reverse: false,
                })
            }

            fn call(&mut self, op: Operation) -> Result<i32> {
                let Operation::Opacity([alpha]) = op else {
                    anyhow::bail!("unexpected operation")
                };
                self.1.push(alpha);
                Ok(0)
            }
        }
        let code = compile(
            r#"
            script menu;
            use game::paint;
            instance local: i32 = 2;
            visit shared: i32 = 3;
            pub task run() {
                paint::opacity(local + shared);
                paint::prediction(true);
                paint::opacity(local + shared);
                paint::prediction(false);
                paint::opacity(local + shared);
            }
        "#
            .into(),
        )?;
        let mut next = super::super::UiState::default();
        next.set_instance("fixture::local", 4);
        next.set("fixture::shared", 7);
        let mut samples = Samples(Some(next), vec![]);
        run(code.clone(), &mut samples)?;
        assert_eq!(samples.1, [5, 11, 5]);
        let mut samples = Samples(None, vec![]);
        run(code, &mut samples)?;
        assert_eq!(samples.1, [5, 5, 5]);
        Ok(())
    }

    #[test]
    fn binding_sources_preserve_payload_separator_and_geometry() -> Result<()> {
        use art::BindingSource::*;
        let mut probe = Probe::default();
        let code = compile(
            r#"script menu;
            use game::paint;
            use game::paint::BindingSource;
            fn icons(source: BindingSource) {
                paint::binding_icons(source, std::text::literal("+"), 0.5, 1.0, 32.0, 16.0);
            }
            pub task run() {
                icons(BindingSource::Action(1));
                icons(BindingSource::Arte(2, 0, 55));
                icons(BindingSource::KeyCapture);
                icons(BindingSource::ArteCapture);
            }"#
            .into(),
        )?;
        run(code, &mut probe)?;
        assert_eq!(
            probe.bindings,
            [
                Action(resonance_content::input::StandardAction::Cancel),
                Arte {
                    owner: 2,
                    caster: 0,
                    id: 55
                },
                KeyCapture,
                ArteCapture,
            ]
        );
        Ok(())
    }

    #[test]
    fn paint_rejects_mistyped_operands_and_controller_operations() {
        for body in [
            "let n = game::view::frame(1);",
            "let n: i32 = game::view::title_slot(0).top;",
            "let n = std::text::length(game::view::item_text(0).details);",
            "paint::rich_line(game::view::party_member(0).name, 0, 0.0, 0.0, 24.0);",
            r#"let name = game::view::label("save");"#,
            "paint::binding_icons(paint::BindingSource::KeyCapture, 1, 0.0, 0.0, 16.0, 16.0);",
            r#"paint::binding_icons(0, std::text::literal("/"), 0.0, 0.0, 16.0, 16.0);"#,
            "let source = paint::BindingSource::Arte(0);",
            "let item = game::equip::item(0, 0, 1, 0);",
            "let edit = game::equip::optimize(0, false);",
            "game::ui::set_result(1);",
        ] {
            assert!(program(body).is_err(), "{body}");
        }
    }

    #[test]
    fn canvas_failures_report_native_and_script() -> Result<()> {
        let err = run(program("paint::opacity(200);")?, &mut Probe::default()).unwrap_err();
        let message = err.to_string();
        assert!(
            message.contains("game::paint::opacity: unexpected canvas call"),
            "{message}"
        );
        assert!(message.contains("fixture"), "{message}");
        Ok(())
    }

    #[test]
    fn paint_has_no_controller_or_persistent_state_access() -> Result<()> {
        let source =
            "script menu; state saved: i32 = 0; pub task run() { game::paint::opacity(saved); }";
        assert!(compile(source.into()).is_err());
        // Even a program linked under the controller compiler's looser
        // rules cannot load persistent state in the paint VM.
        let sources = BTreeMap::from([("fixture".to_owned(), source.to_owned())]);
        let compiled =
            symphonia_script_compiler::compile("fixture", &sources, &native_declarations())?;
        let err = run(Arc::new(compiled.program), &mut Probe::default()).unwrap_err();
        assert!(err.to_string().contains("persistent script state"), "{err}");
        Ok(())
    }

    #[test]
    fn bounds_both_script_and_canvas_work() -> Result<()> {
        let mut probe = Probe::default();
        let err = run(program("while true {}")?, &mut probe).unwrap_err();
        assert!(err.to_string().contains("instruction budget"), "{err}");
        let err = run(
            program("while true { paint::cursor(1.0,1.0,paint::Cursor::Animated); }")?,
            &mut probe,
        )
        .unwrap_err();
        assert!(err.to_string().contains("paint call budget"), "{err}");
        assert_eq!(probe.draws, super::super::MAX_COMMANDS);
        Ok(())
    }
}
