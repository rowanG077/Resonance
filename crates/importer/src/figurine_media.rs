use resonance_content::model_behavior::ModelBehaviorBinding;
use symphonia_constants::FigurineId;

pub fn preview_behavior(id: FigurineId) -> Option<ModelBehaviorBinding> {
    (id == FigurineId::Efreet).then(|| ModelBehaviorBinding {
        module: "preview::efreet".into(),
        function: "apply".into(),
    })
}
