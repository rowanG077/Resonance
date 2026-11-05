use std::{collections::BTreeMap, sync::Arc};
use symphonia_script::schema::{AssetSchema, Graph};
use symphonia_script::vm::{Fault, Host, Memory, Vm};
use symphonia_script_compiler::{Compilation, Diagnostic, compile_assets};

struct Pure;
impl Host for Pure {}

fn patch<T: AssetSchema>(source: &str) -> Result<Compilation, Diagnostic> {
    let mut graph = Graph::default();
    let root = graph.register::<T>();
    graph.export("assets::Document", root).unwrap();
    let sources = BTreeMap::from([("main".into(), source.into())]);
    compile_assets("main", &sources, &graph, root)
}

fn run<T: AssetSchema>(source: &str, input: serde_json::Value) -> Result<serde_json::Value, Fault> {
    let program = Arc::new(patch::<T>(source).unwrap().program);
    let module = program.managed_module().unwrap();
    let input = module
        .graph
        .normalize(module.result, input)
        .map_err(Fault::Managed)?;
    let mut vm = Vm::with_normalized_argument(program.clone(), module.result, &input.into())
        .map_err(|error| error.fault)?;
    vm.run(&mut Pure, &mut Memory::default(), 10_000)
        .map_err(|error| error.fault)?;
    module
        .graph
        .normalize(module.result, vm.into_managed_value()?.into())
        .map_err(Fault::Managed)
}

#[test]
fn patches_share_control_flow_and_preserve_nested_copies_typed_keys_and_u64() {
    let input = serde_json::json!({"7":[18446744073709551615_u64, 2]});
    let result = run::<BTreeMap<u32, Vec<u64>>>(
        r#"
        script assets;
        use assets::Document;
        use std;
        fn edit(values: List<u64>) -> List<u64> {
            let mut copy = values;
            copy[0] = ~u64(1);
            return std::list::push(copy, values[0]);
        }
        pub fn patch(original: Document) -> Document {
            let mut changed = original;
            for key in std::map::keys(original) {
                changed[key] = edit(original[key]);
            }
            if original[7][0] != 18446744073709551615 { return original; }
            return changed;
        }
    "#,
        input.clone(),
    )
    .unwrap();
    assert_eq!(
        result,
        serde_json::json!({"7":[18446744073709551614_u64, 2, 18446744073709551615_u64]})
    );
    assert_eq!(input["7"][0], u64::MAX);
    let nested = r#"script assets; use assets::Document;
        enum Pair { Both(i32,i32) }
        pub fn patch(original:Document)->Document {
            let pairs = [Pair::Both(original, 7)];
            let mut copy = pairs;
            copy[0][1] += 2;
            return copy[0][1] - pairs[0][1];
        }"#;
    assert_eq!(run::<i32>(nested, 11.into()).unwrap(), 2);
    let boolean = run::<BTreeMap<bool, u64>>(
        r#"
        script assets; use assets::Document; use std;
        pub fn patch(original: Document) -> Document {
            let mut result = original;
            for key in std::map::keys(original) { result[key] += 1; }
            return result;
        }
    "#,
        serde_json::json!({"true": 8, "false": 4}),
    )
    .unwrap();
    assert_eq!(boolean, serde_json::json!({"true": 9, "false": 5}));
    type Groups = BTreeMap<bool, Vec<u16>>;
    let source = r#"script assets; use assets::Document; use std;
        pub fn patch(original: Document)->Document {
            let mut copy=original;
            copy=std::map::insert(std::map::new(),true,[7]);
            return std::map::remove(copy,true);
        }"#;
    assert_eq!(
        run::<Groups>(source, serde_json::json!({"false":[3]})).unwrap(),
        serde_json::json!({})
    );
    let absent = source.replace("remove(copy,true)", "remove(copy,false)");
    assert!(
        matches!(run::<Groups>(&absent, serde_json::json!({})), Err(Fault::Managed(message)) if message.contains("missing key"))
    );
    assert!(patch::<Groups>(&source.replace("[7]", "[false]")).is_err());
}

#[test]
fn integer_domains_fail_at_the_operation_and_loops_use_the_existing_vm_budget() {
    assert!(matches!(
        run::<u64>(
            r#"
        script assets; use assets::Document;
        pub fn patch(original: Document) -> Document { return (original - 1) + 1; }
    "#,
            0.into()
        ),
        Err(Fault::Managed(_))
    ));
    assert_eq!(
        run::<u64>(
            r#"
        script assets; use assets::Document;
        pub fn patch(original: Document) -> Document { while true {} return original; }
    "#,
            1.into()
        ),
        Err(Fault::Budget(10_000))
    );
}

#[test]
fn recursive_source_records_remain_typed_through_helpers_and_nested_options() {
    let source = r#"
        script assets; use assets::Document; use std;
        struct Node { value:u32, branch:Option<Branch> }
        struct Branch { children:List<Node> }
        fn append(branch:Branch, value:u32)->Branch {
            let mut copy=branch;
            copy.children=std::list::push(copy.children,Node {value:value,branch:None});
            return copy;
        }
        pub fn patch(original:Document)->Document {
            let empty=Branch {children:[]};
            let root=Node {value:original,branch:Some(append(empty,original+1))};
            match root.branch {
                Some(child)=>{ return child.children[0].value + u32(std::len(empty.children)); },
                None=>{ return original; },
            }
        }"#;
    assert_eq!(run::<u32>(source, 3.into()).unwrap(), 4);
    for (from, to) in [
        ("child.children[0].value", "child.children[0].typo"),
        ("branch:None", "branch:Some(false)"),
        ("Option<Branch>", "Option<Missing>"),
    ] {
        let error = patch::<u32>(&source.replace(from, to)).unwrap_err();
        assert_eq!(error.location.file, "main");
    }
}

#[test]
fn source_type_visibility_applies_to_patch_helpers_and_enum_patterns() {
    let mut graph = Graph::default();
    let root = graph.register::<i32>();
    graph.export("assets::Document", root).unwrap();
    let helper = "script library; enum Mode { Single(i32) }
        pub fn mode(n:i32) -> Mode { return Mode::Single(n); }";
    let patch = "script assets; use assets::Document; use helpers;
        pub fn patch(x:Document) -> Document {
            match helpers::mode(x) { helpers::Mode::Single(n) => { return n; } }
        }";
    let mut sources = BTreeMap::from([
        ("helpers".into(), helper.into()),
        ("main".into(), patch.into()),
    ]);
    let error = compile_assets("main", &sources, &graph, root).unwrap_err();
    assert_eq!(error.location.file, "main");
    assert!(error.message.contains("'helpers::Mode' is private"));
    sources.insert(
        "helpers".into(),
        helper.replace("enum Mode", "pub enum Mode"),
    );
    compile_assets("main", &sources, &graph, root).unwrap();
}

#[test]
fn patches_match_recursive_values_without_changing_the_wire_format() {
    use serde_json::json;
    #[derive(serde::Serialize, serde::Deserialize, symphonia_script::AssetSchema)]
    #[serde(untagged)]
    enum Expression {
        Constant(i32),
        Operation(Operation),
    }

    #[derive(serde::Serialize, serde::Deserialize, symphonia_script::AssetSchema)]
    #[serde(rename_all = "snake_case")]
    enum Operation {
        Add(Vec<Expression>),
        State(u16),
    }

    let source = r#"script assets; use assets::Document;
        pub fn patch(original:Document)->Document {
            match original {
                Document::Constant(n)=>{ return Document::Constant(n+1); },
                Document::Operation(op)=>{ return Document::Operation(op); },
            }
        }"#;
    for (input, expected) in [
        (json!(4), json!(5)),
        (
            json!({"add":[{"state":40},2]}),
            json!({"add":[{"state":40},2]}),
        ),
    ] {
        let output = run::<Expression>(source, input).unwrap();
        let expression = serde_json::from_value::<Expression>(output).unwrap();
        assert_eq!(serde_json::to_value(expression).unwrap(), expected);
    }
    assert!(matches!(
        run::<Expression>(source, json!({"add":[{"state":65536},2]})),
        Err(Fault::Managed(_))
    ));
    for invalid in [
        source.replace("n+1", "false"),
        source.replace(
            "Document::Operation(op)=>{ return Document::Operation(op); },",
            "",
        ),
        source.replace("Document::Operation(op)=>", "Document::Constant(op)=>"),
    ] {
        assert!(patch::<Expression>(&invalid).is_err());
    }
}

#[test]
fn dynamic_authored_assets_survive_calls_tasks_and_saved_state_without_bank_insertion() {
    use symphonia_script::vm::{AuthoredBindings, NativeResult, NativeValue};
    use symphonia_script::{Program, authored::*};
    use symphonia_script_compiler::compile;
    const ASSET: Type = Type::Asset("game::Projectile");
    const CURRENT: NativeDeclaration = NativeDeclaration {
        name: "game::current",
        opcode: 1,
        parameters: &[],
        result: Some(ASSET),
        suspends: false,
    };
    #[derive(Default)]
    struct Resources {
        state: ScriptState,
        program: Option<Arc<Program>>,
        child: Option<Vec<NativeValue>>,
    }
    impl Host for Resources {
        const AUTHORED_NATIVES: AuthoredBindings<Self> = AuthoredBindings::<Self>::new()
            .register_typed_values(CURRENT, |_, _, _| {
                Ok(NativeResult::Resource(NativeValue::Asset(AssetReference {
                    family: "effects".into(),
                    key: "effects/mod/current".into(),
                })))
            });
        fn resolve_asset(&self, declaration: &AssetDeclaration) -> Result<AssetReference, String> {
            Ok(AssetReference {
                family: "effects".into(),
                key: declaration.path.clone(),
            })
        }
        fn validate_asset(&self, asset: &AssetReference, kind: &str) -> Result<(), String> {
            assert_eq!(kind, "game::Projectile");
            assert_eq!(asset.family, "effects");
            Ok(())
        }
        fn load_state(&self, name: &str) -> Result<Option<NativeValue>, String> {
            Ok(self.state.get(name).cloned())
        }
        fn store_state(&mut self, name: &str, value: NativeValue) -> Result<(), String> {
            self.state.insert(name.into(), value);
            Ok(())
        }
        fn spawn_values(
            &mut self,
            function: u16,
            arguments: &[NativeValue],
        ) -> Result<i32, String> {
            let program = self.program.clone().unwrap();
            let entry = program.authored().unwrap().functions[function as usize].entry;
            let mut child = Vm::with_values(program, entry, arguments).unwrap();
            child.run(self, &mut Memory::default(), 1000).unwrap();
            self.child = child.result_values();
            Ok(1)
        }
        fn join_values(&mut self, _: i32) -> Result<Option<Vec<NativeValue>>, String> {
            Ok(self.child.take())
        }
    }
    let mut host = Resources::default();
    for (extra, body) in [
        (
            "",
            "pub task main() -> game::Projectile { selected = await choose(); return selected; }",
        ),
        (
            "asset extra: game::Projectile = \"effects/extra\";",
            "pub fn main() -> game::Projectile { return selected; }",
        ),
    ] {
        let source = format!(
            r#"script field; use game;
            {extra}
            asset initial: game::Projectile = "effects/default";
            state selected: game::Projectile = initial;
            fn identity(value: game::Projectile) -> game::Projectile {{ return value; }}
            task choose() -> game::Projectile {{ return identity(game::current()); }}
            {body}"#
        );
        let program = Arc::new(
            compile(
                "main",
                &BTreeMap::from([("main".into(), source)]),
                &[CURRENT],
            )
            .unwrap()
            .program,
        );
        assert!(
            program
                .authored()
                .unwrap()
                .assets
                .iter()
                .all(|asset| asset.path != "effects/mod/current")
        );
        host.program = Some(program.clone());
        let entry = program
            .authored()
            .unwrap()
            .functions
            .iter()
            .find(|f| f.name == "main::main")
            .unwrap()
            .entry;
        let mut vm = Vm::new(program, entry).unwrap();
        vm.run(&mut host, &mut Memory::default(), 1000).unwrap();
        let asset = vm.result_values().unwrap().remove(0);
        assert_eq!(asset.asset_ref().unwrap().key, "effects/mod/current");
        host.state = serde_json::from_value(serde_json::to_value(&host.state).unwrap()).unwrap();
        assert_eq!(host.state["main::selected"], asset);
    }
}
