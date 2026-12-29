use super::*;
use crate::botany::{ManualPolicy, Operation as Op, OrganEdit, Recipe, dynamics};

pub(super) struct State {
    key: Option<(String, u64)>,
    prefix: Option<String>,
    draft: Option<Recipe>,
    path: String,
    filter: String,
    lod_settings: crate::botany::lod::Settings,
    edit: OrganEdit,
    organ: Option<String>,
    organ_revision: Option<u64>,
    physics: dynamics::Settings,
    root_stem: String,
    roots: crate::botany::roots::Settings,
    roots_enabled: bool,
    living_definition: crate::botany::growth::Definition,
    living_stature: crate::botany::growth::Stature,
    living_continuous: crate::botany::growth::continuous::Profile,
    living_volume: crate::botany::growth::woody_volume::Profile,
    wood_details: Option<crate::botany::wood_details::Details>,
    surface: Option<crate::botany::surface::Profile>,
    moss_layer: Option<crate::botany::moss_layer::Layer>,
    world_environment: crate::botany::moss_world::Environment,
    world_wood: String,
    world_foliage: String,
    world_environment_override:bool,
    cable_network: Option<crate::botany::cable_network::Network>,
    loss_branch: String,
    living_age_years: f64,
    living_observed: Option<(String, u64, u64, Option<u64>)>,
    living_horizon_years: f64,
    species_profile: Option<crate::botany::species::Profile>,
    species_seed: u64,
    species_prefix: String,
    species_position: [f64;3],
    species_age: f64,
    species_error: String,
    species_path: String,
    species_json: String,
    planet_runtime_path:String,
    planet_environment_path:String,
    seasonal_key: Option<(String,u64)>,
    seasonal_json: String,
    seasonal_day: f64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            key: None,
            prefix: None,
            draft: None,
            path: "assets/botany/palmeirinha.ignis-botany".into(),
            filter: String::new(),
            lod_settings: Default::default(),
            edit: Default::default(),
            organ: None,
            organ_revision: None,
            physics: Default::default(),
            root_stem: String::new(),
            roots: Default::default(),
            roots_enabled: false,
            living_definition: Default::default(),
            living_stature: Default::default(),
            living_continuous: Default::default(),
            living_volume: Default::default(),
            wood_details: None,
            surface: None,
            moss_layer: None,
            world_environment: Default::default(),world_wood:String::new(),world_foliage:String::new(),world_environment_override:false,
            cable_network: None,
            loss_branch: String::new(),
            living_age_years: 0.,
            living_observed: None,
            living_horizon_years: 2.,
            species_profile: None,
            species_seed: 42,
            species_prefix: "individual_42".into(),
            species_position: [10.,0.,0.],
            species_age: 50.,
            species_error: String::new(),
            species_path: "examples/species/broadleaf.ignis-species".into(),
            planet_runtime_path:"world/mundo.runtime.json".into(),
            planet_environment_path:"world/mundo-pacotes.environment.json".into(),
            seasonal_key:None, seasonal_json:String::new(), seasonal_day:0.,
            species_json: String::new(),
        }
    }
}
fn send(commands: &mut Vec<Command>, op: Op) {
    commands.push(Command::Botany {
        operation: Box::new(op),
    });
}
fn stature_controls(ui: &mut egui::Ui, stature: &mut crate::botany::growth::Stature) {
    ui.label("O diâmetro adulto define o porte proporcional desta gramática.");
    for (label, value) in [
        ("Diâmetro adulto (m) ", &mut stature.adult_diameter_m),
        (
            "Diâmetro inicial da muda (m) ",
            &mut stature.seedling_diameter_m,
        ),
        ("Idade de maturidade (anos) ", &mut stature.maturity_years),
    ] {
        ui.add(
            egui::DragValue::new(value)
                .range(f64::MIN_POSITIVE..=f64::MAX)
                .speed(0.01)
                .prefix(label),
        );
    }
}
fn continuous_controls(ui: &mut egui::Ui, p: &mut crate::botany::growth::continuous::Profile) {
    ui.label("Altura e diâmetro independentes. Referência = 95% do incremento até o limite.");
    for (label, value) in [
        ("Altura inicial (m) ", &mut p.seedling_height_m),
        ("Limite suave de altura (m) ", &mut p.height_limit_m),
        (
            "Referência de altura (anos) ",
            &mut p.height_reference_years,
        ),
        ("Diâmetro inicial (m) ", &mut p.seedling_diameter_m),
        ("Limite suave de diâmetro (m) ", &mut p.diameter_limit_m),
        (
            "Referência de diâmetro (anos) ",
            &mut p.diameter_reference_years,
        ),
        ("Distância entre nós (m) ", &mut p.internode_m),
    ] {
        ui.add(
            egui::DragValue::new(value)
                .range(f64::MIN_POSITIVE..=f64::MAX)
                .speed(0.01)
                .prefix(label),
        );
    }
    for (label, value) in [
        ("Dias por nó foliar ", &mut p.internode_days),
        ("Expansão do broto (dias) ", &mut p.shoot_expansion_days),
        ("Renovação de folhas (dias) ", &mut p.leaf_turnover_days),
    ] {
        ui.add(
            egui::DragValue::new(value)
                .range(1..=crate::botany::growth::MAX_TIME)
                .prefix(label),
        );
    }
}
pub(super) fn properties(
    ui: &mut egui::Ui,
    service: &Service,
    state: &mut State,
    commands: &mut Vec<Command>,
) {
    egui::ScrollArea::vertical().show(ui,|ui|{
        ui.heading("Vegetação");
        ui.label("Fonte, órgãos e crescimento");
        ui.collapsing("Pacotes de plantas do mundo planetário",|ui|{
            ui.label("Preparar representações preservando o recurso nativo e o ajuste ao solo.");
            ui.label("Reabra a cena após preparar para carregar os novos pacotes.");
            for pack in service.engine.mesh_lods.botanical.iter().filter(|p|p.prefix.starts_with("planet_prop")) {
                ui.label(format!("{} · {} vistas",pack.prefix,pack.impostor.as_ref().map_or(0,|i|u32::from(i.grid).pow(2))));
                ui.horizontal_wrapped(|ui|{
                    if ui.selectable_label(pack.preview.is_none(),"Automático").clicked(){send(commands,Op::PreviewRepresentation{prefix:pack.prefix.clone(),level:None});}
                    for(level,label)in [(0,"Completa"),(1,"Geometria"),(2,"Cards"),(3,"Impostor"),(4,"Billboard")] {
                        if ui.add_enabled(level<3||pack.impostor.is_some(),egui::Button::new(label).selected(pack.preview==Some(level))).clicked(){send(commands,Op::PreviewRepresentation{prefix:pack.prefix.clone(),level:Some(level)});}
                    }
                });
            }
            ui.text_edit_singleline(&mut state.planet_runtime_path);
            ui.text_edit_singleline(&mut state.planet_environment_path);
            if ui.button("Preparar pacotes do ambiente").clicked(){send(commands,Op::PreparePlanetEnvironment{runtime_path:state.planet_runtime_path.clone(),environment_path:state.planet_environment_path.clone()});}
        });
        let selected=service.botany.selected.as_deref();
        egui::ComboBox::from_id_salt("botany_choice").selected_text(selected.unwrap_or("Escolha uma planta")).show_ui(ui,|ui|{
            for r in &service.engine.scene.botany{if ui.selectable_label(selected==Some(&r.prefix),format!("{} · {}",r.source.name,r.prefix)).clicked(){send(commands,Op::Open{open:true,prefix:Some(r.prefix.clone())});}}
        });
        ui.collapsing("Carregar exemplar / fonte",|ui|{
            if ui.button("Sequoia-gigante viva").clicked(){send(commands,Op::CreateLiving{definition:crate::botany::growth::sequoia::definition("sequoia".into(),83),born:0});}
            ui.text_edit_singleline(&mut state.path);
            if ui.button("Carregar fonte").clicked(){send(commands,Op::Load{path:state.path.clone(),publish:true});}
        });
        ui.collapsing("Gerar a partir de um perfil de espécie",|ui|{
            ui.text_edit_singleline(&mut state.species_path);
            ui.text_edit_singleline(&mut state.species_prefix);
            ui.add(egui::DragValue::new(&mut state.species_seed).prefix("Semente "));
            ui.add(egui::DragValue::new(&mut state.species_age).prefix("Idade (anos) "));
            for (axis,value) in ["X ","Y ","Z "].into_iter().zip(&mut state.species_position){ui.add(egui::DragValue::new(value).prefix(axis));}
            if ui.button("Carregar espécie e gerar indivíduo").clicked(){send(commands,Op::LoadSpecies{path:state.species_path.clone(),prefix:state.species_prefix.clone(),seed:state.species_seed,age_years:state.species_age,position:state.species_position,preview:false});}
        });
        ui.collapsing("Nova planta viva · experimental",|ui|{
            let d=&mut state.living_definition;
            ui.text_edit_singleline(&mut d.prefix);
            ui.add(egui::DragValue::new(&mut d.seed).prefix("Semente "));
            egui::ComboBox::from_id_salt("growth_grammar").selected_text(match d.version {1=>"Planta de diagnóstico",2=>"Árvore viva",3=>"Árvore · porte legado",_=>"Árvore · crescimento contínuo"}).show_ui(ui,|ui|{
                ui.selectable_value(&mut d.version,1,"Planta de diagnóstico");ui.selectable_value(&mut d.version,2,"Árvore viva");ui.selectable_value(&mut d.version,3,"Árvore · porte legado");ui.selectable_value(&mut d.version,4,"Árvore · crescimento contínuo");
            });
            if d.version>=2 {
                let p=d.foliage.get_or_insert_with(Default::default);
                ui.collapsing("Folhagem desde a muda",|ui|{
                    ui.add(egui::DragValue::new(&mut p.expansion_days).range(1..=100000).prefix("Dias para expandir folhas "));
                    ui.add(egui::Slider::new(&mut p.apical_leaves,2..=64).text("Folhas no broto inicial"));
                    ui.add(egui::Slider::new(&mut p.primary_leaves,2..=64).text("Folhas por galho principal"));
                    ui.add(egui::Slider::new(&mut p.secondary_leaves,2..=32).text("Folhas por ramo secundário"));
                    ui.add(egui::DragValue::new(&mut p.length_m).range(0.02..=1.).speed(0.01).prefix("Comprimento da folha (m) "));
                    ui.add(egui::DragValue::new(&mut p.width_m).range(0.005..=p.length_m.min(0.5)).speed(0.005).prefix("Largura da folha (m) "));
                });
            }else{d.foliage=None;}
            if d.version==4 {continuous_controls(ui,d.continuous.get_or_insert_with(Default::default));}else{d.continuous=None;}
            if d.version==3 {stature_controls(ui,d.stature.get_or_insert_with(Default::default));}else {d.stature=None;}

            ui.add(egui::DragValue::new(&mut d.interval).range(1..=100000).prefix("Dias por novo ramo "));
            ui.add(egui::Slider::new(&mut d.maximum_nodes,1..=32).text("Máximo de ramos"));
            ui.add(egui::Slider::new(&mut d.internode_length,0.3..=1.).text("Distância entre ramos (m)"));
            for (label,value,minimum) in [("Período (dias) ",&mut d.schedule.period,1),("Fase (dia) ",&mut d.schedule.phase,0),("Maturidade (dias) ",&mut d.schedule.maturity,0),("Flor aberta (dias) ",&mut d.schedule.flower_duration,0),("Fruto em crescimento (dias) ",&mut d.schedule.fruit_duration,0),("Fruto maduro preso (dias) ",&mut d.schedule.ripe_duration,0)] {
                ui.add(egui::DragValue::new(value).range(minimum..=100000).prefix(label));
            }
            if ui.button("Criar planta viva").clicked(){send(commands,Op::CreateLiving{definition:d.clone(),born:0});}
        });
        let Some(recipe)=service.engine.scene.botany.iter().find(|r|Some(r.prefix.as_str())==selected)else{return;};
        ui.collapsing("Estações e renovação foliar",|ui|{
            use crate::botany::seasons::{Action,Profile};
            let key=Some((recipe.prefix.clone(),service.engine.revision));
            let world=service.engine.scene.botany_calendar.clone().unwrap_or_default();
            if state.seasonal_key!=key {state.seasonal_key=key;state.seasonal_day=world.calendar.day;state.seasonal_json=serde_json::to_string_pretty(&recipe.settings.phenology.as_ref().map(|b|b.profile.clone()).unwrap_or_default()).unwrap_or_default();}
            ui.label(format!("Mundo: dia {:.2} · {}",world.calendar.day,["Primavera","Verão","Outono","Inverno"][world.calendar.season()]));
            ui.label("Idade da planta e calendário do mundo são independentes.");
            ui.horizontal(|ui|{ui.add(egui::DragValue::new(&mut state.seasonal_day).speed(1.).range(0. ..=crate::botany::growth::MAX_TIME as f64).prefix("Dia "));});
            ui.horizontal(|ui|{
                if ui.button("Prévia da data").clicked(){send(commands,Op::Seasons{action:Action::Preview{day:state.seasonal_day}});}
                if ui.button("Cancelar prévia").clicked(){send(commands,Op::CancelPreview);}
                if ui.add_enabled(state.seasonal_day>=world.calendar.day,egui::Button::new("Avançar mundo")).clicked(){send(commands,Op::Seasons{action:Action::Advance{day:state.seasonal_day}});}
            });
            ui.horizontal_wrapped(|ui|{for (name,preset) in [("Caducifólia","deciduous"),("Sempre-verde","evergreen"),("Flor contínua","continuous_flower"),("Desativar","none")] {if ui.button(name).clicked(){send(commands,Op::Seasons{action:Action::SetPreset{prefix:recipe.prefix.clone(),preset:preset.into()}});}}});
            ui.label("Perfil opcional: janelas0..1 no ano, paleta, longevidade, queda e chão. null desativa cada regra.");
            ui.add(egui::TextEdit::multiline(&mut state.seasonal_json).code_editor().desired_rows(10));
            match serde_json::from_str::<Profile>(&state.seasonal_json).map_err(|e|e.to_string()).and_then(|p|p.validate().map(|_|p).map_err(|e|e.to_string())) {
                Ok(profile)=>{if ui.button("Aplicar perfil").clicked(){send(commands,Op::Seasons{action:Action::SetProfile{prefix:recipe.prefix.clone(),profile:Some(profile)}});}},
                Err(e)=>{ui.colored_label(egui::Color32::LIGHT_RED,e);}
            }
            ui.collapsing("Calendário e vento",|ui|{let mut clock=world.calendar.clone();let mut changed=false;changed|=ui.add(egui::DragValue::new(&mut clock.offset_days).speed(1.).prefix("Deslocamento do ano ")).changed();for i in 1..4 {changed|=ui.add(egui::DragValue::new(&mut clock.starts[i]).speed(0.01).range(0. ..=1.).prefix(["", "Início verão ","Início outono ","Início inverno "][i])).changed();}changed|=ui.add(egui::DragValue::new(&mut clock.year_days).range(1. ..=1_000_000.).prefix("Dias por ano ")).changed();changed|=ui.add(egui::DragValue::new(&mut clock.seconds_per_day).range(1. ..=1_000_000.).prefix("Segundos por dia ")).changed();for i in 0..3 {changed|=ui.add(egui::DragValue::new(&mut clock.wind_m_s[i]).speed(0.1).prefix(["Vento X ","Vento Y ","Vento Z "][i])).changed();}if changed{send(commands,Op::Seasons{action:Action::SetCalendar{calendar:clock}});}});
            if recipe.settings.phenology.is_some()&&ui.button("Desprender25% agora").clicked(){send(commands,Op::Seasons{action:Action::Shed{prefix:recipe.prefix.clone(),fraction:0.25}});}
        });
        let key=Some((recipe.prefix.clone(),service.engine.revision));
        if state.prefix.as_deref()!=Some(recipe.prefix.as_str()) {
            state.species_profile=None;state.species_error.clear();
            state.path=format!("artifacts/botany-native/{}.ignis-botany",recipe.prefix);
            state.prefix=Some(recipe.prefix.clone());state.organ=None;
            state.world_wood=recipe.parts()[0].clone();state.world_foliage=recipe.parts()[1].clone();
        }
        if state.key!=key{state.draft=Some(recipe.clone());state.key=key;
            state.wood_details=recipe.wood_details.clone();
            state.surface=recipe.settings.surface.clone();
            state.moss_layer=recipe.settings.moss_layer.clone();
            state.world_environment=recipe.settings.moss_layer.as_ref().and_then(|m|m.world.as_ref()).map(|w|w.environment.clone()).unwrap_or_default();
            state.cable_network=recipe.settings.cable_network.clone();
            state.living_volume=recipe.living.as_ref().and_then(|p|p.definition.wood_volume.clone()).unwrap_or_default();
            state.living_stature=recipe.living.as_ref().and_then(|p|p.definition.stature.clone()).unwrap_or_default();
            state.living_continuous=recipe.living.as_ref().and_then(|p|p.definition.continuous.clone()).unwrap_or_default();
            if !recipe.source.organs.iter().any(|o|o.id==state.root_stem&&o.parent.is_none()){state.root_stem=recipe.source.organs.iter().find(|o|o.parent.is_none()).map(|o|o.id.clone()).unwrap_or_default();}
            let system=recipe.source.root_systems.iter().find(|r|r.stem==state.root_stem);state.roots_enabled=system.is_some();state.roots=system.map(|s|s.settings.clone()).unwrap_or_default();
        }
        ui.collapsing("Espécie e novos indivíduos",|ui| {
            ui.label("Um perfil de regras, indivíduos por semente. Tronco, galhos principais, raízes e folhas são gerados de novo.");
            if let Some(individual)=&recipe.individual {ui.label(format!("Espécie: {} · indivíduo: {}",individual.profile.id,individual.seed));}
            else {ui.label("Fonte autorada: a extração cria um perfil estatístico inicial, que precisa de revisão artística.");}
            if ui.button("Preparar perfil da espécie").clicked(){match crate::botany::species::infer(recipe){Ok(p)=>{state.species_json=serde_json::to_string_pretty(&p).unwrap_or_default();state.species_profile=Some(p);state.species_error.clear();state.species_seed=recipe.source.seed.wrapping_add(1);state.species_prefix=format!("i{}",state.species_seed);state.species_age=recipe.settings.age_years.unwrap_or(50.);},Err(e)=>state.species_error=e.message}}
            if !state.species_error.is_empty(){ui.label(&state.species_error);}
            ui.text_edit_singleline(&mut state.species_prefix);
            ui.add(egui::DragValue::new(&mut state.species_seed).prefix("Semente do indivíduo "));
            ui.add(egui::DragValue::new(&mut state.species_age).range(0.25..=2000.).prefix("Idade em anos "));
            for (axis,value) in ["X ","Y ","Z "].into_iter().zip(&mut state.species_position){ui.add(egui::DragValue::new(value).prefix(axis));}
            if let Some(profile)=&mut state.species_profile {
                ui.text_edit_singleline(&mut profile.id);ui.text_edit_singleline(&mut profile.name);
                for (name,r) in [("Porte",&mut profile.stature),("Diâmetro",&mut profile.diameter)] {
                    ui.horizontal(|ui|{ui.label(name);ui.add(egui::DragValue::new(&mut r.min).speed(0.01));ui.add(egui::DragValue::new(&mut r.max).speed(0.01));});
                }
                for rule in &mut profile.rules {
                    ui.collapsing(format!("{} · {:?}",rule.id,rule.parent),|ui| {
                        ui.horizontal(|ui|{ui.label("Quantidade por pai");ui.add(egui::DragValue::new(&mut rule.count.min));ui.add(egui::DragValue::new(&mut rule.count.max));});
                        for (name,r) in [("Comprimento (m)",&mut rule.length_m),("Inserção no pai",&mut rule.insertion),("Inclinação (rad)",&mut rule.inclination_radians),("Variação dimensional",&mut rule.size),("Nascimento (anos após o pai)",&mut rule.born_years)] {
                            ui.horizontal(|ui|{ui.label(name);ui.add(egui::DragValue::new(&mut r.min).speed(0.01));ui.add(egui::DragValue::new(&mut r.max).speed(0.01));});
                        }
                        for (name,v) in [("Curvatura ",&mut rule.curvature),("Torção ",&mut rule.torsion),("Tropismo vertical ",&mut rule.tropism),("Passo angular (rad) ",&mut rule.azimuth_step),("Variação angular ",&mut rule.azimuth_jitter),("Variação das inserções ",&mut rule.insertion_jitter)] {ui.add(egui::DragValue::new(v).speed(0.01).prefix(name));}
                        if rule.whorl.is_some() && profile.version >= 2 {
                            for (label,value,limit) in [
                                ("Variação do giro entre andares (rad)", &mut rule.whorl_step_jitter, std::f64::consts::TAU),
                                ("Dispersão vertical no andar", &mut rule.whorl_spread, 1. - rule.insertion_jitter.clamp(0.,1.)),
                            ] {
                                let mut v=value.unwrap_or_default();
                                if ui.add(egui::Slider::new(&mut v,0. ..=limit).text(label)).changed(){
                                    *value=(v>0.).then_some(v);
                                }
                            }
                        }
                    });
                }
                for (label,preview) in [("Prévia de novo indivíduo",true),("Gerar novo indivíduo",false)] {
                    if ui.button(label).clicked(){send(commands,Op::GenerateIndividual{profile:Box::new(profile.clone()),prefix:state.species_prefix.clone(),seed:state.species_seed,age_years:state.species_age,position:state.species_position,preview});}
                }
            }
            ui.collapsing("Configuração completa da espécie",|ui|{
                if ui.button("Atualizar texto com o perfil atual").clicked() && let Some(p)=&state.species_profile{state.species_json=serde_json::to_string_pretty(p).unwrap_or_default();}
                ui.add(egui::TextEdit::multiline(&mut state.species_json).code_editor().desired_rows(12));
                if ui.button("Usar esta configuração").clicked(){
                    let parsed=if state.species_json.len()>crate::botany::species::MAX_PROFILE_BYTES{Err("Perfil excede4MiB".to_string())}else{serde_json::from_str::<crate::botany::species::Profile>(&state.species_json).map_err(|e|e.to_string()).and_then(|p|p.validate().map(|_|p).map_err(|e|e.message))};
                    match parsed{Ok(p)=>{state.species_profile=Some(p);state.species_error.clear();},Err(e)=>state.species_error=e}
                }
            });
            if ui.button("Cancelar prévia de indivíduo").clicked(){send(commands,Op::CancelPreview);}
            if ui.button("Salvar perfil do exemplar selecionado").clicked(){send(commands,Op::SaveSpecies{prefix:recipe.prefix.clone(),path:format!("assets/botany/{}.ignis-species",recipe.prefix)});}
        });
        ui.collapsing("Rede contínua de cordões",|ui| {
            ui.label("Cordões da raiz à copa. Sem núcleo obrigatório; vãos do entrelaçamento. Bifurcações e reencontros conservam a divisão de área.");
            let mut enabled=state.cable_network.is_some();
            if ui.checkbox(&mut enabled,"Configurar rede estrutural").changed() {
                state.cable_network=enabled.then(||crate::botany::cable_network::Network{stem:state.root_stem.clone(),..Default::default()});
            }
            if let Some(cfg)=&mut state.cable_network {crate::botany::cable_network::editor(ui,cfg);}
            ui.label("Substitui feixes e cavidades escavadas dos suportes cobertos. Escultura incompatível é recusada.");
            if ui.button("Prévia da rede").clicked() {send(commands,Op::SetCableNetwork{prefix:recipe.prefix.clone(),settings:state.cable_network.clone(),preview:true,policy:ManualPolicy::Preserve});}
            if ui.button("Aplicar rede").clicked() {send(commands,Op::SetCableNetwork{prefix:recipe.prefix.clone(),settings:state.cable_network.clone(),preview:false,policy:ManualPolicy::Preserve});}
            if ui.button("Cancelar prévia da rede").clicked() {state.cable_network=recipe.settings.cable_network.clone();send(commands,Op::CancelPreview);}
            if ui.button("Inspecionar topologia e vãos").clicked() {send(commands,Op::InspectCableNetwork{prefix:recipe.prefix.clone(),include_graph:false});}
            ui.collapsing("Substituir rede e descartar escultura",|ui|{if ui.button("Aplicar rede descartando escultura").clicked(){send(commands,Op::SetCableNetwork{prefix:recipe.prefix.clone(),settings:state.cable_network.clone(),preview:false,policy:ManualPolicy::Discard});}});
        });
        ui.collapsing("Pacote automático · Horizon", |ui| {
            if let Some(pack)=service.engine.mesh_lods.botanical.iter().find(|p|p.prefix==recipe.prefix) {
                ui.label(format!("{} grupos de folhagem · {} vistas de imagem",pack.groups.len(),pack.impostor.as_ref().map_or(0,|i|u32::from(i.grid).pow(2))));
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(pack.preview.is_none(),"Automático").clicked(){send(commands,Op::PreviewRepresentation{prefix:recipe.prefix.clone(),level:None});}
                    for (level,label) in [(0,"Completa"),(1,"Geometria reduzida"),(2,"Cards"),(3,"Impostor"),(4,"Billboard")] {
                        if ui.add_enabled(level<3||pack.impostor.is_some(),egui::Button::new(label).selected(pack.preview==Some(level))).clicked(){send(commands,Op::PreviewRepresentation{prefix:recipe.prefix.clone(),level:Some(level)});}
                    }
                });
                let mut limits=pack.limits_px;let mut changed=false;
                for (label,value) in ["Geometria","Cards","Impostor","Billboard"].into_iter().zip(&mut limits){changed|=ui.add(egui::DragValue::new(value).speed(1.).prefix(format!("{label} abaixo de ")).suffix(" px")).changed();}
                if changed {send(commands,Op::SetRepresentationPolicy{prefix:recipe.prefix.clone(),maximum_diameter_px:limits});}
                for warning in &pack.warnings {ui.label(warning);}
                ui.label("O tamanho na tela escolhe o detalhe; a fonte e a física são preservadas.");
            }else{ui.label("Pacote ausente ou fonte alterada: usando geometria completa.");}
            if ui.button("Preparar / atualizar pacote").clicked(){send(commands,Op::PrepareRepresentations{prefix:recipe.prefix.clone()});}
        });
        ui.collapsing("LODs botânicos opcionais", |ui| {
            ui.label("Representações visuais derivadas; fonte e colisão preservadas.");
            for (i,tier) in state.lod_settings.tiers.iter_mut().enumerate() {
                ui.horizontal(|ui| {ui.label(format!("Nível {}",i+1));ui.add(egui::DragValue::new(&mut tier.distance_m).prefix("Distância m "));ui.add(egui::DragValue::new(&mut tier.cell_fraction).speed(0.001).prefix("Agrupamento "));ui.add(egui::DragValue::new(&mut tier.wood_sections).prefix("Trechos "));ui.add(egui::DragValue::new(&mut tier.min_wood_radius_fraction).speed(0.0001).prefix("Raio mínimo relativo "));});
            }
            ui.horizontal(|ui| {
                if state.lod_settings.tiers.len()<8 && ui.button("Adicionar nível").clicked(){let mut t=state.lod_settings.tiers.last().unwrap().clone();t.distance_m*=2.;t.cell_fraction=(t.cell_fraction*1.5).min(0.5);state.lod_settings.tiers.push(t);}
                if state.lod_settings.tiers.len()>1 && ui.button("Remover último nível").clicked(){state.lod_settings.tiers.pop();}
            });
            ui.checkbox(&mut state.lod_settings.regenerate_on_edit,"Regenerar ao confirmar crescimento ou edição");
            ui.add(egui::DragValue::new(&mut state.lod_settings.hysteresis).speed(0.01).range(0.0..=0.4).prefix("Margem de troca "));
            if ui.button("Gerar LODs e ativar").clicked(){send(commands,Op::CompileLods{prefix:recipe.prefix.clone(),settings:state.lod_settings.clone()});}
            if let Some(pack)=service.engine.botany_lods.packs.iter().find(|p|p.stored.prefix==recipe.prefix) {
                let mut enabled=pack.stored.settings.enabled;
                if ui.checkbox(&mut enabled,"Usar LODs por distância").changed(){send(commands,Op::SetLodsEnabled{prefix:recipe.prefix.clone(),enabled});}
                if !pack.matches(&service.engine.scene.meshes){ui.label("Fonte alterada: gere novamente. Renderizando a árvore completa.");}
                ui.horizontal(|ui| {
                    if ui.selectable_label(pack.preview_level.is_none(),"Auto").clicked(){send(commands,Op::PreviewLod{prefix:recipe.prefix.clone(),level:None});}
                    if ui.selectable_label(pack.preview_level==Some(0),"Completa").clicked(){send(commands,Op::PreviewLod{prefix:recipe.prefix.clone(),level:Some(0)});}
                    for i in 1..=pack.stored.levels.len(){if ui.selectable_label(pack.preview_level==Some(i),format!("LOD {i}")).clicked(){send(commands,Op::PreviewLod{prefix:recipe.prefix.clone(),level:Some(i)});}}
                });
                for (i,l) in pack.stored.levels.iter().enumerate(){let count:usize=l.geometry.iter().map(|g|g.triangles.len()).sum();ui.label(format!("LOD {}: {} triângulos · a partir de {} m",i+1,count,pack.stored.settings.tiers[i].distance_m));}
                if ui.button("Descartar LODs").clicked(){send(commands,Op::ClearLods{prefix:recipe.prefix.clone()});}
                if ui.button("Salvar LODs").clicked(){send(commands,Op::SaveLods{prefix:recipe.prefix.clone(),path:format!("{}.ignis-botany-lods",state.path.trim_end_matches(".ignis-botany"))});}
            }
            if ui.button("Carregar LODs").clicked(){send(commands,Op::LoadLods{prefix:recipe.prefix.clone(),path:format!("{}.ignis-botany-lods",state.path.trim_end_matches(".ignis-botany"))});}
        });
        if recipe.living.is_none() && ui.button("Adaptar fonte adulta ao desenvolvimento vivo").clicked() {send(commands,Op::AdoptLiving{prefix:recipe.prefix.clone(),timing:Default::default(),born:0});}
        ui.collapsing("Camada independente de musgo",|ui| {
            let mut enabled=state.moss_layer.is_some();if ui.checkbox(&mut enabled,"Cobrir a casca com uma camada própria").changed(){state.moss_layer=enabled.then(Default::default);}
            if let Some(layer)=&mut state.moss_layer {
                let mut percent=layer.coverage*100.;if ui.add(egui::Slider::new(&mut percent,0. ..=100.).text("Área da casca coberta (%)")).changed(){layer.coverage=percent/100.;}
                let mut mm=layer.thickness_m*1000.;if ui.add(egui::DragValue::new(&mut mm).range(5. ..=10000000.).speed(1.).prefix("Altura máxima do musgo (mm) ")).changed(){layer.thickness_m=mm/1000.;}
                ui.add(egui::Slider::new(&mut layer.fragmentation,0. ..=1.).text("Irregularidade das manchas"));
                ui.add(egui::DragValue::new(&mut layer.patch_size_m).range(0.01..=10000.).speed(0.01).prefix("Escala das manchas (m) "));
                ui.add(egui::DragValue::new(&mut layer.edge_width_m).range(0.001..=10000.).speed(0.001).prefix("Borda arredondada (m) "));
                let mut cushions=layer.relief.is_some();
                if ui.checkbox(&mut cushions,"Relevo em almofadas dentro das manchas").changed(){layer.relief=cushions.then(Default::default);}
                if let Some(relief)=&mut layer.relief {
                    ui.add(egui::DragValue::new(&mut relief.scale_m).range(0.005..=10000.).speed(0.005).prefix("Tamanho médio dos blobs (m) "));
                    ui.add(egui::Slider::new(&mut relief.strength,0. ..=1.).text("Variação de altura"));
                    ui.add(egui::Slider::new(&mut relief.size_variation,0. ..=0.8).text("Variação do tamanho dos blobs"));
                    ui.add(egui::Slider::new(&mut relief.height_variation,0. ..=0.8).text("Variação entre os topos"));
                    ui.add(egui::DragValue::new(&mut relief.fullness).range(0.25..=3.).speed(0.05).prefix("Volume arredondado "));
                    ui.add(egui::DragValue::new(&mut relief.mesh_edge_m).range(0.001..=10000.).speed(0.005).prefix("Passo da malha do relevo (m) "));
                }
                let mut habitat_enabled=layer.habitat.is_some();
                if ui.checkbox(&mut habitat_enabled,"Distribuição por ambiente acumulado").changed(){layer.habitat=habitat_enabled.then(Default::default);}
                let world_mode=layer.world.is_some();
                if let Some(h)=&mut layer.habitat { ui.collapsing("Habitat do musgo",|ui| {
                    if world_mode {
                        ui.label("Resposta do musgo; o ambiente físico é definido na preparação do mundo.");
                        ui.add(egui::Slider::new(&mut h.strength,0. ..=1.).text("Influência do ambiente"));
                        ui.add(egui::Slider::new(&mut h.retention,0. ..=1.).text("Retenção nas concavidades"));
                        ui.add(egui::DragValue::new(&mut h.retention_scale_m).range(0.001..=10000.).speed(0.01).prefix("Escala da retenção (m) "));
                        ui.add(egui::Slider::new(&mut h.shade_preference,0. ..=1.).text("Preferência por sombra"));
                        ui.add(egui::Slider::new(&mut h.moisture_requirement,0. ..=1.).text("Exigência de umidade"));
                        ui.add(egui::Slider::new(&mut h.minimum_light,0. ..=1.).text("Exigência de luz"));
                        ui.checkbox(&mut h.self_shading,"Sombra da própria árvore na preparação");
                        ui.add(egui::Slider::new(&mut h.foliage_opacity,0. ..=1.).text("Interceptação pela folhagem"));
                        return;
                    }
                    ui.add(egui::Slider::new(&mut h.strength,0. ..=1.).text("Influência do ambiente"));
                    ui.add(egui::Slider::new(&mut h.humidity,0. ..=1.).text("Umidade do ambiente"));
                    ui.add(egui::Slider::new(&mut h.rainfall,0. ..=1.).text("Chuva média"));
                    ui.add(egui::Slider::new(&mut h.sun_exposure,0. ..=1.).text("Insolação média"));
                    ui.label("Direção local para o sol médio (independente da luz do render)");
                    ui.horizontal(|ui|{for v in &mut h.sun_direction {ui.add(egui::DragValue::new(v).speed(0.05));}});
                    ui.label("Vertical local / direção para o céu");
                    ui.horizontal(|ui|{for v in &mut h.up {ui.add(egui::DragValue::new(v).speed(0.05));}});
                    ui.add(egui::DragValue::new(&mut h.ground_height_m).speed(0.05).prefix("Plano do solo local (m) "));
                    ui.add(egui::Slider::new(&mut h.base_moisture,0. ..=1.).text("Umidade junto ao solo"));
                    ui.add(egui::DragValue::new(&mut h.base_falloff_m).range(0.001..=10000.).speed(0.05).prefix("Alcance da umidade basal (m) "));
                    ui.add(egui::Slider::new(&mut h.wind_exposure,0. ..=1.).text("Exposição ao vento seco"));
                    ui.add(egui::Slider::new(&mut h.retention,0. ..=1.).text("Retenção nas concavidades"));
                    ui.add(egui::DragValue::new(&mut h.retention_scale_m).range(0.001..=10000.).speed(0.01).prefix("Escala da retenção (m) "));
                    ui.add(egui::Slider::new(&mut h.shade_preference,0. ..=1.).text("Preferência por sombra"));
                    ui.add(egui::Slider::new(&mut h.moisture_requirement,0. ..=1.).text("Exigência de umidade"));
                    ui.add(egui::Slider::new(&mut h.ambient_light,0. ..=1.).text("Luz difusa disponível"));
                    ui.add(egui::Slider::new(&mut h.minimum_light,0. ..=1.).text("Exigência de luz"));
                    ui.checkbox(&mut h.self_shading,"Considerar sombra da própria árvore na geração");
                    ui.add(egui::Slider::new(&mut h.foliage_opacity,0. ..=1.).text("Interceptação pela folhagem"));
                    ui.small("Perfil autoral persistente. Não acompanha mudanças instantâneas da luz. A cobertura percentual prioriza os locais favoráveis; 100% é uma cobertura artística completa.");
                }); }
                ui.add(egui::DragValue::new(&mut layer.seed).prefix("Semente "));
                let mut edge_percent=layer.edge_darkening*100.;if ui.add(egui::Slider::new(&mut edge_percent,0. ..=100.).text("Escurecer bordas (%)")).changed(){layer.edge_darkening=edge_percent/100.;}
                ui.checkbox(&mut layer.textured,"Mostrar a textura própria do musgo");
                if ui.button("Usar musgo florestal sem repetição").clicked(){
                    layer.material=crate::materials::library::Preset::Moss.recipe();
                    layer.material.mapping=crate::materials::recipe::Mapping::Triplanar;
                    layer.resolution=1024;
                }
                super::mesh_ui::stochastic_controls(ui,&mut layer.material);
                ui.add(egui::DragValue::new(&mut layer.material.seed).prefix("Semente da textura "));
                for value in &mut layer.material.tile_size{ui.add(egui::DragValue::new(value).range(0.001..=10000.).speed(0.01).prefix("Escala física da textura (m) "));}
                let mut precise=layer.material.normal_filter==crate::materials::recipe::NormalFilter::Pixel;
                if ui.checkbox(&mut precise,"Detalhe de luz mais preciso (custo maior)").changed(){layer.material.normal_filter=if precise{crate::materials::recipe::NormalFilter::Pixel}else{Default::default()};}
                ui.add(egui::Slider::new(&mut layer.material.height_m,0. ..=0.01).text("Height map fino (m)"));
                egui::ComboBox::from_id_salt("moss_layer_resolution").selected_text(format!("{} px",layer.resolution)).show_ui(ui,|ui|{for n in [128,256,512,1024]{ui.selectable_value(&mut layer.resolution,n,format!("{n} px"));}});
            }
            ui.small("Casca preservada por baixo. Sem textura, veja o volume neutro. Ativar migra o musgo legado para esta camada; os recursos legados continuam disponíveis.");
            if ui.button("Prévia da camada de musgo").clicked(){send(commands,Op::SetMossLayer{prefix:recipe.prefix.clone(),settings:state.moss_layer.clone(),preview:true,policy:ManualPolicy::Preserve});}
            if ui.button("Aplicar camada de musgo").clicked(){send(commands,Op::SetMossLayer{prefix:recipe.prefix.clone(),settings:state.moss_layer.clone(),preview:false,policy:ManualPolicy::Preserve});}
            if ui.button("Cancelar prévia da camada").clicked(){state.moss_layer=recipe.settings.moss_layer.clone();send(commands,Op::CancelPreview);}
            if ui.button("Inspecionar camada e área coberta").clicked(){send(commands,Op::InspectMossLayer{prefix:recipe.prefix.clone()});}
        });
        if recipe.settings.moss_layer.is_some() {ui.collapsing("Preparar musgo no mundo",|ui| {
            ui.label("Configure o ambiente em coordenadas do mundo depois de posicionar as árvores.");
            let e=&mut state.world_environment;
            ui.add(egui::Slider::new(&mut e.humidity,0. ..=1.).text("Umidade"));
            ui.add(egui::Slider::new(&mut e.rainfall,0. ..=1.).text("Chuva média"));
            ui.add(egui::Slider::new(&mut e.sun_exposure,0. ..=1.).text("Insolação média"));
            ui.label("Direção mundial para o sol médio");ui.horizontal(|ui|{for v in &mut e.sun_direction{ui.add(egui::DragValue::new(v).speed(0.05));}});
            ui.label("Vertical mundial");ui.horizontal(|ui|{for v in &mut e.up{ui.add(egui::DragValue::new(v).speed(0.05));}});
            ui.add(egui::DragValue::new(&mut e.ground_height_m).speed(0.05).prefix("Altura mundial do solo (m) "));
            ui.add(egui::Slider::new(&mut e.base_moisture,0. ..=1.).text("Umidade basal"));
            ui.add(egui::DragValue::new(&mut e.base_falloff_m).range(0.001..=10000.).speed(0.05).prefix("Alcance basal (m) "));
            ui.add(egui::Slider::new(&mut e.wind_exposure,0. ..=1.).text("Vento seco"));
            ui.add(egui::Slider::new(&mut e.ambient_light,0. ..=1.).text("Luz difusa"));
            if ui.button("Salvar ambiente para esta planta").clicked(){send(commands,Op::SetWorldMossEnvironment{prefixes:vec![recipe.prefix.clone()],environment:e.clone()});}
            if ui.button("Salvar ambiente para todas as plantas com musgo").clicked(){send(commands,Op::SetWorldMossEnvironment{prefixes:vec![],environment:e.clone()});}
            if let Some(world)=recipe.settings.moss_layer.as_ref().and_then(|m|m.world.as_ref()) {
                let stale=world.prepared.iter().filter(|p|p.stale).count();
                if world.prepared.is_empty(){ui.colored_label(egui::Color32::YELLOW,"Preparação pendente");}
                else if stale>0{ui.colored_label(egui::Color32::YELLOW,format!("{stale} cobertura(s) precisa(m) de atualização"));}
                else{ui.label(format!("{} cobertura(s) gravada(s)",world.prepared.len()));}
                ui.label("Instâncias desta fonte (meshes de madeira e folhagem movidos juntos)");
                ui.text_edit_singleline(&mut state.world_wood);ui.text_edit_singleline(&mut state.world_foliage);
                ui.checkbox(&mut state.world_environment_override,"Usar o ambiente acima apenas nesta instância");
                if ui.button("Preparar instância indicada").clicked(){send(commands,Op::PrepareWorldMoss{targets:vec![crate::botany::moss_world::Target{prefix:recipe.prefix.clone(),wood_instance:state.world_wood.clone(),foliage_instance:(!state.world_foliage.is_empty()).then(||state.world_foliage.clone()),environment:state.world_environment_override.then(||e.clone())}]});}
                if ui.button("Preparar vegetação do mundo").clicked(){send(commands,Op::PrepareWorldMoss{targets:vec![]});}
                if ui.button("Inspecionar preparação desta planta").clicked(){send(commands,Op::InspectWorldMoss{prefixes:vec![recipe.prefix.clone()],require_ready:false});}
                if ui.button("Validar preparação para exportar o mundo").clicked(){send(commands,Op::InspectWorldMoss{prefixes:vec![],require_ready:true});}
                if ui.button("Voltar ao musgo local").clicked(){send(commands,Op::ClearWorldMoss{prefixes:vec![recipe.prefix.clone()]});}
            }
            ui.small("Só prepara quando solicitado no editor. Não atualiza a cobertura durante o jogo.");
        });}
        ui.collapsing("Superfície viva · casca e envelhecimento",|ui| {
            if state.surface.is_none() && ui.button("Configurar a partir do material atual").clicked()
                && let Ok(asset)=service.engine.scene.meshes.asset(&recipe.parts()[0])
                && let Some(material)=&asset.material.procedural {
                        let mut base=material.recipe.clone();base.anatomy=None;base.mapping=Default::default();base.relief=crate::materials::recipe::Relief::Bump;base.tile_size=[2.,3.];
                        state.surface=Some(crate::botany::surface::Profile{moss:None,continuous_frames:false,material:base,evolution:Default::default(),blend_m:0.15,initial_radius_m:0.005,resolution:Some(1024),diagnostic:false,renewals:vec![]});
            }
            if let Some(surface)=&mut state.surface {
                ui.checkbox(&mut surface.diagnostic,"Grade métrica de inspeção");
                ui.checkbox(&mut surface.continuous_frames,"Orientação contínua dos veios");
                ui.collapsing("Musgo procedural",|ui| {
                    let mut enabled=surface.moss.is_some();if ui.checkbox(&mut enabled,"Adicionar musgo à casca").changed(){surface.moss=enabled.then(Default::default);}
                    if let Some(m)=&mut surface.moss {
                        let mut percent=m.coverage*100.;if ui.add(egui::Slider::new(&mut percent,0. ..=100.).text("Cobertura de musgo (%)")).changed(){m.coverage=percent/100.;}
                        ui.add(egui::Slider::new(&mut m.fragmentation,0. ..=1.).text("Fragmentação das manchas"));
                        ui.add(egui::Slider::new(&mut m.edge_softness,0.001..=0.3).text("Suavidade das bordas"));
                        for (label,value) in [("Tamanho das manchas (m)",&mut m.patch_size_m),("Escala dos tufos (m)",&mut m.relief_scale_m),("Escala fina (m)",&mut m.micro_scale_m)] {ui.horizontal(|ui|{ui.label(label);ui.add(egui::DragValue::new(value).range(0.001..=10000.).speed(0.01));});}
                        ui.horizontal(|ui|{ui.label("Espessura geométrica (m)");ui.add(egui::DragValue::new(&mut m.thickness_m).range(0. ..=10000.).speed(0.001));});
                        ui.add(egui::Slider::new(&mut m.micro_height_m,0. ..=0.25).text("Microrelevo (m)"));
                        ui.add(egui::Slider::new(&mut m.leaflet_contrast,0. ..=1.).text("Contraste das microfolhinhas"));
                        ui.collapsing("Grânulos · cor e height map",|ui| {
                            let mut enabled=m.granules.is_some();if ui.checkbox(&mut enabled,"Adicionar profundidade pontilhada").changed(){m.granules=enabled.then(Default::default);}
                            if let Some(g)=&mut m.granules {
                                ui.horizontal(|ui|{ui.label("Tamanho dos grânulos (m)");ui.add(egui::DragValue::new(&mut g.scale_m).range(0.001..=10000.).speed(0.001));});
                                ui.horizontal(|ui|{ui.label("Altura sombreada (m)");ui.add(egui::DragValue::new(&mut g.height_m).range(0. ..=0.25).speed(0.0001));});
                                ui.add(egui::Slider::new(&mut g.color_variation,0. ..=1.).text("Variação suave do verde"));
                                let mut percent=g.dark_fraction*100.;if ui.add(egui::Slider::new(&mut percent,0. ..=100.).text("Frequência de pontos escuros (%)")).changed(){g.dark_fraction=percent/100.;}
                                ui.add(egui::Slider::new(&mut g.dark_strength,0. ..=1.).text("Intensidade dos pontos escuros"));
                                ui.small("Só material: mantém tufos e relevo geométrico. Altura zero usa apenas cor; pontos finos suavizam à distância. A frequência conta células do padrão, não área exata de pixels.");
                            }
                        });
                        ui.add(egui::Slider::new(&mut m.roughness,0.2..=1.).text("Rugosidade do musgo"));
                        ui.horizontal(|ui|{ui.label("Semente do musgo");ui.add(egui::DragValue::new(&mut m.seed));});
                        for (label,color) in [("Musgo escuro",&mut m.dark),("Musgo claro",&mut m.light)] {ui.horizontal(|ui|{ui.label(label);for value in color {ui.add(egui::DragValue::new(value).range(0. ..=2.).speed(0.01));}});}
                        ui.small("As manchas usam noise 3D no espaço da árvore: a mesma máscara controla cor, relevo e distribuição dos tufos. 0% remove; 100% cobre toda a madeira.");
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Somente camada de superfície").clicked(){m.tufts=None;}
                            if ui.button("Tufos na árvore inteira · início esparso").clicked(){m.tufts=Some(crate::materials::moss::Tufts::whole_tree());}
                        });
                        ui.collapsing("Tufos e folhas em geometria",|ui| {
                            let mut enabled=m.tufts.is_some();if ui.checkbox(&mut enabled,"Adicionar tufos de detalhe").changed(){m.tufts=enabled.then(Default::default);}
                            if let Some(t)=&mut m.tufts {
                                for (label,value) in [("Tufos por m²",&mut t.density_per_m2),("Altura (m)",&mut t.height_m),("Abertura (m)",&mut t.spread_m),("Comprimento da folha (m)",&mut t.leaf_length_m),("Largura da folha (m)",&mut t.leaf_width_m)] {ui.horizontal(|ui|{ui.label(label);ui.add(egui::DragValue::new(value).speed(0.001));});}
                                ui.horizontal(|ui|{ui.label("Hastes por tufo");ui.add(egui::DragValue::new(&mut t.shoots).range(1..=u16::MAX));ui.label("Pares de folhas");ui.add(egui::DragValue::new(&mut t.leaf_pairs).range(1..=u16::MAX));});
                                ui.add(egui::Slider::new(&mut t.cushion_fraction,0. ..=1.).text("Volume compacto do tufo"));
                                ui.add(egui::Slider::new(&mut t.pendant,0. ..=1.).text("Pendência"));
                                let mut whole=t.region.is_none();if ui.checkbox(&mut whole,"Distribuir por toda a árvore (raízes, tronco e galhos)").changed(){t.region=if whole{None}else{Some([0.,1.,0.,0.35])};}
                                if let Some(r)=&mut t.region {ui.horizontal(|ui|{ui.label("Centro XYZ e raio (m)");for value in r {ui.add(egui::DragValue::new(value).speed(0.01));}});}
                                let (vertices,triangles)=t.mesh_cost();
                                ui.label(format!("Por tufo: {vertices} vértices / {triangles} triângulos"));
                                ui.small(format!("1.000 tufos acrescentariam {} vértices / {} triângulos. A quantidade efetiva depende da área, densidade e máscara.",vertices*1000,triangles*1000));
                                ui.small("A cobertura das manchas e a densidade geométrica são independentes. Sem LOD automático do musgo; excesso de geometria é recusado pelo orçamento da planta.");
                            }
                        });
                        if ui.button("Inspecionar cobertura do musgo").clicked(){send(commands,Op::InspectMoss{prefix:recipe.prefix.clone()});}
                        ui.small("Use Prévia/Aplicar abaixo. Relevo geométrico depende da resolução da fonte; cobertura intermediária é densidade, não área exata.");
                    }
                });
                let [width,length]=&mut surface.material.tile_size;
                for (label,value) in [("Largura da repetição (m)",width),("Comprimento da repetição (m)",length),("Fusão dos materiais (m)",&mut surface.blend_m),("Raio inicial de referência (m)",&mut surface.initial_radius_m),("Tempo da casca (anos)",&mut surface.evolution.maturity_years)] {
                    ui.horizontal(|ui|{ui.label(label);ui.add(egui::DragValue::new(value).range(0.001..=10000.).speed(0.01));});
                }
                let mut precise=surface.material.normal_filter==crate::materials::recipe::NormalFilter::Pixel;
                if ui.checkbox(&mut precise,"Detalhe de luz mais preciso (custo maior)").changed(){surface.material.normal_filter=if precise{crate::materials::recipe::NormalFilter::Pixel}else{Default::default()};}
                ui.add(egui::Slider::new(&mut surface.material.height_m,0. ..=0.25).text("Relevo máximo (m)"));
                ui.add(egui::Slider::new(&mut surface.evolution.young_height,0. ..=2.).text("Relevo jovem"));
                ui.add(egui::Slider::new(&mut surface.evolution.mature_height,0. ..=2.).text("Relevo maduro"));
                ui.add(egui::Slider::new(&mut surface.evolution.growth_response,0. ..=2.).text("Resposta ao crescimento radial"));
                ui.add(egui::Slider::new(&mut surface.evolution.wetness,0. ..=1.).text("Umidade autoral"));
                for (label,color) in [("Cor jovem (multiplicador linear)",&mut surface.evolution.young_color),("Cor madura (multiplicador linear)",&mut surface.evolution.mature_color)] {ui.horizontal(|ui|{ui.label(label);for value in color {ui.add(egui::DragValue::new(value).range(0. ..=2.).speed(0.01));}});}
                ui.add(egui::Slider::new(&mut surface.evolution.young_roughness,0.2..=1.).text("Rugosidade jovem"));
                ui.add(egui::Slider::new(&mut surface.evolution.mature_roughness,0.2..=1.).text("Rugosidade madura"));
                ui.horizontal(|ui|{ui.label("Seed do material");ui.add(egui::DragValue::new(&mut surface.material.seed));});
                ui.label(format!("{} renovações persistidas. A idade dos órgãos vem da fonte.",surface.renewals.len()));
                if ui.button("Renovar a casca do órgão selecionado").clicked() && let Some(organ)=&state.organ {
                        let year=crate::botany::surface_clocks::current_age(recipe);
                        send(commands,Op::RenewSurface{prefix:recipe.prefix.clone(),event:crate::botany::surface::Renewal{id:format!("surface-renewal-{}",surface.renewals.len()+1),organ:organ.clone(),year},policy:ManualPolicy::Preserve});
                }
                ui.horizontal(|ui| {
                    if ui.button("Prévia da superfície").clicked(){send(commands,Op::SetSurface{prefix:recipe.prefix.clone(),settings:Some(surface.clone()),preview:true,policy:ManualPolicy::Preserve});}
                    if ui.button("Aplicar superfície").clicked(){send(commands,Op::SetSurface{prefix:recipe.prefix.clone(),settings:Some(surface.clone()),preview:false,policy:ManualPolicy::Preserve});}
                });
                ui.small("Renovação explícita de todo o órgão; não simula câmbio, incêndio ou umidade ambiental.");
            } else {ui.small("A ferramenta usa um material procedural do gerador como campo local.");}
            if ui.button("Cancelar prévia da superfície").clicked(){state.surface=recipe.settings.surface.clone();send(commands,Op::CancelPreview);}
        });
        let (detail_action,loss)=crate::botany::wood_details::ui::editor(ui,recipe,&mut state.wood_details,&mut state.loss_branch);
        if let Some(action)=detail_action {use crate::botany::wood_surface::ui::Action;
            if matches!(action,Action::Cancel){state.wood_details=recipe.wood_details.clone();send(commands,Op::CancelPreview);}else{send(commands,Op::SetWoodDetails{prefix:recipe.prefix.clone(),details:state.wood_details.clone(),preview:matches!(action,Action::Preview),policy:ManualPolicy::Preserve});}
        }
        if let Some(cause)=loss {send(commands,Op::LoseBranch{prefix:recipe.prefix.clone(),organ:state.loss_branch.clone(),cause,policy:ManualPolicy::Preserve});}
        ui.collapsing("Sombras da planta",|ui|{
            let mut shadows=recipe.settings.shadows;
            let mut changed=ui.checkbox(&mut shadows.cast,"Projetar sombras").changed();
            changed|=ui.checkbox(&mut shadows.receive,"Receber sombras").changed();
            ui.label("Grama só recebe: desative Projetar e mantenha Receber.");
            if changed {send(commands,Op::SetShadows{prefix:recipe.prefix.clone(),shadows});}
        });
        if let Some(plant)=&recipe.living {
            ui.separator();ui.heading("Desenvolvimento vivo · experimental");
            ui.label(format!("Dia {} · {} ramos produzidos",plant.production.plant.time,plant.production.sites.len()));
            ui.label("Avanço explícito; não acompanha automaticamente o relógio de gameplay.");
            let born=plant.production.plant.born;
            let current_age=plant.production.plant.time.saturating_sub(born) as f64/365.;
            let preview_time=service.botany.preview.as_ref().filter(|r|r.prefix==recipe.prefix && service.botany.revision==Some(service.engine.revision)).and_then(|r|r.living.as_ref()).map(|p|p.production.plant.time);
            let observed=(recipe.prefix.clone(),born,plant.production.plant.time,preview_time);
            if state.living_observed.as_ref()!=Some(&observed) {
                state.living_age_years=preview_time.unwrap_or(plant.production.plant.time).saturating_sub(born) as f64/365.;
                if plant.definition.version>=2 {state.living_horizon_years=state.living_horizon_years.max(if (5..=8).contains(&plant.definition.version) {3000.}else{30.});}
                state.living_observed=Some(observed);
            }
            let maximum_age=(crate::botany::growth::MAX_TIME-born) as f64/365.;
            ui.label(format!("Idade salva: {current_age:.3} anos · 1 ano = 365 dias de jogo"));
            ui.label("Arraste nos dois sentidos; atualiza a prévia ao soltar.");
            state.living_horizon_years=state.living_horizon_years.max(current_age).min(maximum_age);
            ui.add(egui::DragValue::new(&mut state.living_horizon_years).speed(0.1).range(current_age..=maximum_age).prefix("Alcance do slider (anos) "));
            let response=ui.add(egui::Slider::new(&mut state.living_age_years,0. ..=state.living_horizon_years).step_by(1./365.).fixed_decimals(3).text("Prévia de idade (anos)"));
            if response.drag_stopped() || (response.changed()&&!response.dragged()) {
                let time=born.saturating_add((state.living_age_years*365.).round() as u64).clamp(born,crate::botany::growth::MAX_TIME);
                state.living_age_years=(time-born) as f64/365.;
                if time==plant.production.plant.time {send(commands,Op::CancelPreview);}else{send(commands,Op::PreviewLivingAge{prefix:recipe.prefix.clone(),time});}
            }
            if ui.button("+10 dias na prévia").clicked() {
                let time=born.saturating_add((state.living_age_years*365.).round() as u64).saturating_add(10).min(crate::botany::growth::MAX_TIME);
                send(commands,Op::PreviewLivingAge{prefix:recipe.prefix.clone(),time});
            }
            if let Some(time)=preview_time {
                ui.label(format!("PRÉVIA: {:.3} anos · a árvore salva permanece com {current_age:.3} anos",time.saturating_sub(born) as f64/365.));
                if recipe.wood_details.is_some(){ui.label("Inclui marcas e perdas registradas até a idade da prévia; outras podas/colheitas não são reproduzidas.");}else{ui.label("Comparação de crescimento sem podas, colheitas ou escultura. Não é reprodução do histórico.");}
                if ui.button("Voltar à árvore salva").clicked(){state.living_age_years=current_age;send(commands,Op::CancelPreview);}
                if time>plant.production.plant.time && ui.button("Confirmar avanço na árvore salva").clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::Advance{time}});}
                return;
            }
            if let Ok(fruits)=plant.production.attached(&plant.definition.schedule,crate::botany::growth::MAX_ATTACHED) {
                ui.label(format!("{} unidades reprodutivas ativas",fruits.len()));
                for (fruit,stage) in fruits {ui.horizontal(|ui|{
                    ui.label(format!("{} · safra {} · {:?}",fruit.site,fruit.cohort,stage));
                    if stage==crate::botany::lifecycle::Stage::RipeFruit && ui.button("Colher").clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::Harvest{fruit}});}
                });}
            }
            ui.collapsing("Poda persistente",|ui|{for site in plant.production.sites.keys().filter(|s|!plant.production.removed_sites.contains(*s)){
                if ui.button(format!("Podar {site}")).clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::Prune{site:site.clone()}});}
            }});
            if (6..=8).contains(&plant.definition.version) {ui.collapsing("Volumes reais do tronco",|ui|{
                let p=&mut state.living_volume;
                ui.checkbox(&mut p.continuous,"Cordões contínuos · afinar com o tronco");
                for (label,v) in [("Saliências / raio",&mut p.bulge_ratio),("Altura dos cordões / raio",&mut p.cord_height_ratio),("Profundidade dos vales / raio",&mut p.valley_depth_ratio)] {ui.add(egui::Slider::new(v,0. ..=0.45).text(label));}
                ui.add(egui::Slider::new(&mut p.bulge_count,0..=8).text("Saliências locais"));
                ui.add(egui::Slider::new(&mut p.cord_count,3..=9).text("Cordões"));
                ui.add(egui::Slider::new(&mut p.cord_width_ratio,0.15..=0.5).text("Largura / raio"));
                ui.add(egui::Slider::new(&mut p.valley_width_ratio,0.1..=0.45).text("Largura dos vales / raio"));
                ui.add(egui::Slider::new(&mut p.meander,0. ..=0.8).text("Desvio angular"));
                if !p.continuous {ui.add(egui::Slider::new(&mut p.extent,0.3..=0.7).text("Alcance no tronco"));}
                if ui.button("Aplicar volumes ao mesh").clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::SetWoodVolume{profile:p.clone()}});}
            });}
            if (2..=4).contains(&plant.definition.version) {ui.collapsing("Crescimento contínuo e nós foliares",|ui|{
                continuous_controls(ui,&mut state.living_continuous);
                if ui.button("Aplicar matemática contínua").clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::SetContinuous{profile:state.living_continuous.clone()}});}
            });}
            if (2..=3).contains(&plant.definition.version) {ui.collapsing("Porte e crescimento do tronco",|ui|{
                stature_controls(ui,&mut state.living_stature);
                if let Some(stature)=&plant.definition.stature {ui.label(format!("Diâmetro salvo de base: {:.3} m antes de escala manual",stature.diameter(plant.production.plant.time-born)));}
                if ui.button("Aplicar perfil de porte").clicked(){send(commands,Op::Living{prefix:recipe.prefix.clone(),action:crate::botany::growth::Action::SetStature{stature:state.living_stature.clone()}});}
            });}
            ui.text_edit_singleline(&mut state.path);
            if ui.button("Salvar fonte viva").clicked(){send(commands,Op::Save{prefix:recipe.prefix.clone(),path:state.path.clone()});}
            return;
        }
        let draft=state.draft.as_mut().unwrap();let mut changed=false;
        ui.separator();
        ui.label(format!("{} órgãos potenciais na fonte",recipe.source.organs.len()));
        if let Some(profile)=&recipe.source.development {
            let age=draft.settings.age_years.get_or_insert(profile.reference_age_years);
            let response=ui.add(egui::Slider::new(age,0.25..=200.).text("Idade da planta (anos)"));changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
            let response=ui.add(egui::Slider::new(&mut draft.settings.vigor,0.25..=2.).text("Vigor de desenvolvimento"));changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
            ui.label("Anos regulam tronco, copa e órgãos pelo perfil da fonte.");
        } else {ui.label("Fonte sem perfil de desenvolvimento cronológico.");}
        changed|=ui.add(egui::Slider::new(&mut draft.settings.scale,0.1..=5.).text("Escala")).changed();
        changed|=ui.add(egui::Slider::new(&mut draft.settings.crown_width,0.1..=5.).text("Largura da copa")).changed();
        changed|=ui.add(egui::DragValue::new(&mut draft.settings.radius).range(f64::MIN_POSITIVE..=f64::MAX).speed(0.02).prefix("Multiplicador de espessura dos eixos ")).changed();
        changed|=ui.add(egui::Slider::new(&mut draft.settings.leaf_length,0.1..=5.).text("Comprimento das folhas")).changed();
        changed|=ui.add(egui::Slider::new(&mut draft.settings.leaf_width,0.1..=5.).text("Largura das folhas")).changed();
        changed|=ui.add(egui::Slider::new(&mut draft.settings.leaf_density,0. ..=1.).text("Densidade de folhas")).changed();
        ui.label(format!("{} órgãos sem pai",draft.source.organs.iter().filter(|o|o.parent.is_none()).count()));
        if ui.checkbox(&mut draft.settings.require_single_root,"Exigir estrutura com um único órgão raiz").changed(){draft.version=draft.version.max(19);changed=true;}
        ui.collapsing("Resposta a forças externas", |ui| {
            let c = &mut draft.settings.contact;
            let mut edited = ui.checkbox(&mut c.solid_wood, "Madeira bloqueia a passagem").changed();
            if c.solid_wood {
                edited |= ui.add(egui::DragValue::new(&mut c.blocking_radius_m)
                    .range(0.0..=f32::MAX).speed(0.001).prefix("Raio mínimo (m) ")).changed();
            }
            for (value, label, max) in [
                (&mut c.wood_flex, "Flexibilidade da madeira", 2.0),
                (&mut c.foliage_flex, "Flexibilidade das folhas", 2.0),
                (&mut c.recovery, "Rapidez do retorno", 1.0),
            ] {
                let r=ui.add(egui::Slider::new(value,0.0..=max).text(label));
                edited |= r.drag_stopped() || (r.changed() && !r.dragged());
            }
            ui.label("Flexibilidade zero mantém o órgão imóvel ao toque. Um usa a resposta do material.");
            if ui.button("Restaurar resposta natural").clicked() {
                *c=Default::default();
                edited=true;
            }
            if edited {
                draft.version=draft.version.max(crate::botany::contact::RECIPE_VERSION);
                changed=true;
            }
        });
        if draft.source.organs.iter().any(|o| matches!(o.shape, crate::botany::Shape::Blade {
            outline: crate::botany::Outline::Needles { .. }, ..
        })) {
            ui.collapsing("Ramo de agulhas compartilhado", |ui| {
                let mut enabled = draft.settings.needle_model_m.is_some();
                if ui.checkbox(&mut enabled, "Compartilhar entre indivíduos").changed() {
                    draft.settings.needle_model_m = enabled.then_some([0.22, 0.075, 0.002]);
                    changed = true;
                }
                if let Some([shoot, blade, diameter]) = &mut draft.settings.needle_model_m {
                    for response in [
                        ui.add(egui::Slider::new(shoot, 0.03..=0.6).text("Ramo (m)")),
                        ui.add(egui::Slider::new(blade, 0.005..=0.2).text("Agulha (m)")),
                        ui.add(egui::Slider::new(diameter, 0.0004..=0.01).text("Diâmetro (m)")),
                    ] {
                        changed |= response.drag_stopped() || (response.changed() && !response.dragged());
                    }
                }
            });
        } else {
            ui.collapsing("Folha larga compartilhada", |ui| {
                let mut enabled = draft.settings.broadleaf.is_some();
                if ui.checkbox(&mut enabled, "Uma folha por espécie").changed() {
                    draft.settings.broadleaf = enabled.then(Default::default);
                    changed = true;
                }
                if let Some(m) = &mut draft.settings.broadleaf {
                    ui.horizontal_wrapped(|ui| {
                        for (shape, label) in crate::botany::broadleaf::Contour::OPTIONS {
                            changed |= ui.selectable_value(&mut m.contour, shape, label).changed();
                        }
                    });
                    for response in [
                        ui.add(egui::Slider::new(&mut m.width_ratio, 0.15..=0.9).text("Largura relativa")),
                        ui.add(egui::Slider::new(&mut m.vein_pairs, 4..=20).text("Pares de nervuras")),
                        ui.add(egui::Slider::new(&mut m.serration, 0.0..=0.14).text("Serrilhado")),
                        ui.add(egui::Slider::new(&mut m.thickness_mm, 0.03..=2.0).text("Espessura (mm)")),
                        ui.add(egui::Slider::new(&mut m.wax, 0.0..=1.0).text("Cera")),
                        ui.add(egui::Slider::new(&mut m.fuzz, 0.0..=1.0).text("Penugem óptica")),
                    ] {
                        changed |= response.drag_stopped() || (response.changed() && !response.dragged());
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            use crate::botany::cable_network::TrunkQuality::*;
            ui.label("Malha lenhosa");
            for (value, label) in [(None,"Original"),(Some(Economy),"Econômica"),(Some(Intermediate),"Intermediária"),(Some(Aaa),"AAA")] {
                changed |= ui.selectable_value(&mut draft.settings.wood_quality, value, label).changed();
            }
        });
        ui.collapsing("Resolução das lâminas", |ui| {
            let along=ui.add(egui::Slider::new(&mut draft.settings.blade_samples,4..=32).text("Amostras do contorno"));
            let across=ui.add(egui::Slider::new(&mut draft.settings.blade_columns,2..=64).text("Divisões transversais"));
            if along.drag_stopped() || (along.changed()&&!along.dragged()) || across.drag_stopped() || (across.changed()&&!across.dragged()) {
                draft.version=draft.version.max(if draft.settings.blade_columns>16 {18}else{17}); changed=true;
            }
        });
        if draft.source.organs.iter().any(|o|o.life.as_ref().is_some_and(|life|life.role==crate::botany::development::Role::Frond)) {
            let response=ui.add(egui::Slider::new(&mut draft.settings.frond_growth_variation,0. ..=1.).text("Variação de crescimento das frondes"));
            let growth_changed=response.drag_stopped()||(response.changed()&&!response.dragged());
            if growth_changed {draft.version=draft.version.max(9);changed=true;}
            ui.label("0: tamanhos de referência. 1: estágios jovens e desenvolvidos da fonte.");
        }
        ui.label("Folhas");changed|=ui.color_edit_button_rgb(&mut draft.settings.leaf_color).changed();
        if changed{send(commands,Op::Preview{recipe:Box::new(draft.clone()),policy:ManualPolicy::Preserve});}
        ui.horizontal_wrapped(|ui|{
            if ui.button("Aplicar").clicked(){send(commands,Op::Publish{recipe:Box::new(draft.clone()),policy:ManualPolicy::Preserve});}
            if ui.button("Cancelar prévia").clicked(){state.key=None;send(commands,Op::CancelPreview);}
            if ui.button("Salvar fonte").clicked(){send(commands,Op::Save{prefix:recipe.prefix.clone(),path:state.path.clone()});}
        });
        ui.collapsing("Regeneração com descarte",|ui|{
            ui.label("Descarta escultura e alterações manuais feitas na malha. Use apenas para substituir esses ajustes.");
            if ui.button("Descartar ajustes e regenerar").clicked(){send(commands,Op::Publish{recipe:Box::new(draft.clone()),policy:ManualPolicy::Discard});}
        });
        ui.collapsing("Sistema de raízes",|ui|{
            let previous=state.root_stem.clone();
            egui::ComboBox::from_id_salt("root_stem").selected_text(&state.root_stem).show_ui(ui,|ui|{for o in recipe.source.organs.iter().filter(|o|o.parent.is_none()&&matches!(o.shape,crate::botany::Shape::Axis{..})){ui.selectable_value(&mut state.root_stem,o.id.clone(),&o.id);}});
            if previous!=state.root_stem {let old=recipe.source.root_systems.iter().find(|r|r.stem==state.root_stem);state.roots_enabled=old.is_some();state.roots=old.map(|r|r.settings.clone()).unwrap_or_default();}
            let mut root_changed=ui.checkbox(&mut state.roots_enabled,"Raízes basais").changed();
            let root_sides=if state.roots.buttress.is_some(){recipe.settings.sides.max(12)}else{recipe.settings.sides};
            let max_count=((160-recipe.settings.sides as usize)/root_sides as usize).min(12) as u8;
            if state.roots_enabled {
                let kind=state.roots.kind;
                egui::ComboBox::from_id_salt("root_kind").selected_text(match kind{crate::botany::roots::Kind::Radial=>"Radiais / superficiais",crate::botany::roots::Kind::Taproot=>"Pivotante",crate::botany::roots::Kind::Fibrous=>"Fibrosas"}).show_ui(ui,|ui|{for (value,label) in [(crate::botany::roots::Kind::Radial,"Radiais / superficiais"),(crate::botany::roots::Kind::Taproot,"Pivotante"),(crate::botany::roots::Kind::Fibrous,"Fibrosas")]{ui.selectable_value(&mut state.roots.kind,value,label);}});
                if kind!=state.roots.kind {root_changed=true;match state.roots.kind{crate::botany::roots::Kind::Taproot=>{state.roots.buttress=None;state.roots.count=1;state.roots.depth=8.;state.roots.exposure=0.;},crate::botany::roots::Kind::Fibrous=>{state.roots.buttress=None;state.roots.count=10.min(max_count);state.roots.radius_ratio=0.10;state.roots.depth=5.;state.roots.exposure=0.;},crate::botany::roots::Kind::Radial=>{state.roots=Default::default();}}}
                state.roots.count=state.roots.count.min(max_count);
                let response=ui.add(egui::DragValue::new(&mut state.roots.seed).speed(1.).prefix("Semente das raízes "));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
                let response=ui.add(egui::Slider::new(&mut state.roots.count,1..=if state.roots.kind==crate::botany::roots::Kind::Taproot{1}else{max_count}).text("Raízes principais"));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
                let response=ui.add(egui::Slider::new(&mut state.roots.orders,0..=3).text("Ordens de ramificação"));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
                for (label,value,lo,hi) in [("Alcance / raio do tronco",&mut state.roots.spread,2.,40.),("Profundidade / raio do tronco",&mut state.roots.depth,0.1,40.),("Raio da raiz / tronco",&mut state.roots.radius_ratio,0.03,0.9),("Altura do colo / raio",&mut state.roots.neck_height,0.5,5.),("Exposição",&mut state.roots.exposure,0.,1.),("Comprimento por ordem",&mut state.roots.length_ratio,0.3,0.85),("Ângulo dos filhos (rad)",&mut state.roots.branch_angle,0.2,1.2),("Irregularidade",&mut state.roots.irregularity,0.,0.35),("Trecho distal ancorado",&mut state.roots.anchored_fraction,0.,1.)]{let response=ui.add(egui::Slider::new(value,lo..=hi).text(label));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());}
                if state.roots.kind==crate::botany::roots::Kind::Radial {
                    let mut enabled=state.roots.buttress.is_some();
                    if ui.checkbox(&mut enabled,"Paredes / contrafortes com crista").changed(){root_changed=true;state.roots.buttress=enabled.then(Default::default);}
                    if let Some(form)=&mut state.roots.buttress {
                        for (label,value,lo,hi) in [("Altura da parede / raio do tronco",&mut form.height,0.,8.),("Alcance da parede / raio",&mut form.reach,1.,30.),("Espessura da parede",&mut form.wall_width,0.08,1.),("Raio da crista",&mut form.crest_width,0.08,1.5),("Meandro da trajetória",&mut form.meander,0.,0.35),("Nervuras no tronco",&mut form.fluting,0.,2.)]{
                            let response=ui.add(egui::Slider::new(value,lo..=hi).text(label));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
                        }
                    }
                }
                ui.label("Solo: plano local da planta");for (label,value) in [("Altura",&mut state.roots.soil_height),("Inclinação X",&mut state.roots.soil_slope[0])]{let response=ui.add(egui::DragValue::new(value).speed(0.01).range(-1. ..=1.).prefix(label));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());}
                let response=ui.add(egui::DragValue::new(&mut state.roots.soil_slope[1]).speed(0.01).range(-1. ..=1.).prefix("Inclinação Z"));root_changed|=response.drag_stopped()||(response.changed()&&!response.dragged());
            }
            let settings=state.roots_enabled.then(||state.roots.clone());
            if root_changed{send(commands,Op::SetRoots{prefix:recipe.prefix.clone(),stem:state.root_stem.clone(),settings:settings.clone(),preview:true,policy:ManualPolicy::Preserve});}
            if ui.button("Aplicar raízes").clicked(){send(commands,Op::SetRoots{prefix:recipe.prefix.clone(),stem:state.root_stem.clone(),settings,preview:false,policy:ManualPolicy::Preserve});}
            ui.collapsing("Substituir raízes e descartar ajustes",|ui|{if ui.button("Aplicar raízes descartando escultura").clicked(){send(commands,Op::SetRoots{prefix:recipe.prefix.clone(),stem:state.root_stem.clone(),settings:state.roots_enabled.then(||state.roots.clone()),preview:false,policy:ManualPolicy::Discard});}});
            if ui.button("Cancelar prévia de raízes").clicked(){state.key=None;send(commands,Op::CancelPreview);}
        });
        ui.separator();ui.label("Órgão");ui.text_edit_singleline(&mut state.filter);
        egui::ComboBox::from_id_salt("botany_organ").selected_text(service.botany.organ.as_deref().unwrap_or("Selecione um órgão")).show_ui(ui,|ui|{
            for o in recipe.source.organs.iter().filter(|o|o.id.contains(&state.filter)).take(200){
                if ui.selectable_label(service.botany.organ.as_deref()==Some(&o.id),&o.id).clicked(){send(commands,Op::SelectOrgan{prefix:recipe.prefix.clone(),organ:Some(o.id.clone())});}
            }
        });
        if let Some(id)=&service.botany.organ {
            if state.organ.as_ref()!=Some(id)||state.organ_revision!=Some(service.engine.revision){state.organ=Some(id.clone());state.organ_revision=Some(service.engine.revision);state.edit=recipe.edits.get(id).cloned().unwrap_or_default();}
            if let Some(stage)=draft.source.organs.iter().find(|o|o.id==*id).and_then(|o|o.life.as_ref()).filter(|life|life.role==crate::botany::development::Role::Frond).map(|life|life.growth_stage) {
                let mut value=stage;
                let response=ui.add(egui::Slider::new(&mut value,0.1..=1.).text("Estágio desta fronde: jovem → desenvolvida"));
                if response.changed() {
                    let source=std::sync::Arc::make_mut(&mut draft.source);source.version=source.version.max(9);
                    source.organs.iter_mut().find(|o|o.id==*id).unwrap().life.as_mut().unwrap().growth_stage=value;
                    draft.version=draft.version.max(9);
                }
                if response.drag_stopped()||(response.changed()&&!response.dragged()) {
                    send(commands,Op::Preview{recipe:Box::new(draft.clone()),policy:ManualPolicy::Preserve});
                }
            }
            ui.add(egui::Slider::new(&mut state.edit.length,0.1..=5.).text("Comprimento do órgão"));
            ui.add(egui::Slider::new(&mut state.edit.width,0.1..=5.).text("Largura do órgão"));
            ui.add(egui::DragValue::new(&mut state.edit.radius).range(f64::MIN_POSITIVE..=f64::MAX).speed(0.02).prefix("Multiplicador de raio / espessura "));
            if let Some(parent)=recipe.source.organs.iter().find(|o|o.id==*id).and_then(|o|o.parent.as_ref()) {
                ui.label(format!("Suporte: {parent}"));
                ui.checkbox(&mut state.edit.snap_to_parent,"Ancorar base no suporte (deslocamento deve ser zero)");
            }
            if recipe.source.organs.iter().any(|o|o.id==*id && matches!(o.shape,crate::botany::Shape::Axis{..})) {
                ui.collapsing("Perfil longitudinal de raio",|ui|{
                    let mut enabled=!state.edit.radius_profile.is_empty();
                    if ui.checkbox(&mut enabled,"Usar raio por pontos de controle").changed(){state.edit.radius_profile=if enabled {vec![[0.,1.],[1.,1.]]}else{vec![]};}
                    let count=state.edit.radius_profile.len();let mut remove=None;
                    for (index,key) in state.edit.radius_profile.iter_mut().enumerate(){ui.horizontal(|ui|{
                        if index!=0 && index+1!=count {ui.add(egui::DragValue::new(&mut key[0]).speed(0.005).range(0. ..=1.).prefix("Posição "));}else{ui.label(format!("Posição {}",key[0]));}
                        ui.add(egui::DragValue::new(&mut key[1]).speed(0.02).range(f64::MIN_POSITIVE..=f64::MAX).prefix("Raio relativo "));
                        if index!=0 && index+1!=count && ui.button("Remover ponto").clicked(){remove=Some(index);}
                    });}
                    if let Some(index)=remove{state.edit.radius_profile.remove(index);}
                    if enabled && count<32 && ui.button("Inserir ponto no maior intervalo").clicked()
                        && let Some(index)=state.edit.radius_profile.windows(2).enumerate().max_by(|(_,a),(_,b)|(a[1][0]-a[0][0]).total_cmp(&(b[1][0]-b[0][0]))).map(|(i,_)|i){let a=state.edit.radius_profile[index];let b=state.edit.radius_profile[index+1];state.edit.radius_profile.insert(index+1,[(a[0]+b[0])*0.5,(a[1]+b[1])*0.5]);}
                    ui.label("Os pontos devem permanecer em ordem. Aplicar ajuste ao órgão publica o perfil.");
                });
            }
            if state.edit.snap_to_parent || !state.edit.radius_profile.is_empty(){ui.horizontal(|ui|{
                if ui.button("Prévia do encaixe / perfil").clicked(){let mut r=recipe.clone();r.version=r.version.max(19);r.edits.insert(id.clone(),state.edit.clone());send(commands,Op::Preview{recipe:Box::new(r),policy:ManualPolicy::Preserve});}
                if ui.button("Aplicar encaixe / perfil").clicked(){send(commands,Op::EditOrgan{prefix:recipe.prefix.clone(),organ:id.clone(),edit:state.edit.clone()});}
                if ui.button("Cancelar encaixe / perfil").clicked(){state.edit=recipe.edits.get(id).cloned().unwrap_or_default();send(commands,Op::CancelPreview);}
            });}
            if let Some(crate::botany::Shape::Axis{radius,tip_ratio,..})=recipe.source.organs.iter().find(|o|o.id==*id).map(|o|&o.shape)
                && let Some(action)=crate::botany::wood_surface::ui::editor(ui,&mut state.edit,*radius,*tip_ratio) {
                use crate::botany::wood_surface::ui::Action;
                if matches!(action,Action::Cancel){state.edit=recipe.edits.get(id).cloned().unwrap_or_default();send(commands,Op::CancelPreview);}else {
                    let mut r=recipe.clone();r.version=r.version.max(if let Some(p)=&state.edit.wood_bundle {p.required_version()}else if state.edit.junction_flow.is_some(){13}else{10});r.edits.insert(id.clone(),state.edit.clone());
                    send(commands,match action {Action::Preview=>Op::Preview{recipe:Box::new(r),policy:ManualPolicy::Preserve},Action::Apply=>Op::Publish{recipe:Box::new(r),policy:ManualPolicy::Preserve},Action::Cancel=>unreachable!()});
                }
            }
            if recipe.source.organs.iter().any(|o|o.id==*id && matches!(o.shape,crate::botany::Shape::Axis{..}))
                && let Some(action)=crate::botany::junction_quality::editor(ui,&mut state.edit) {
                    use crate::botany::wood_surface::ui::Action;
                    if matches!(action,Action::Cancel){state.edit=recipe.edits.get(id).cloned().unwrap_or_default();send(commands,Op::CancelPreview);}else{
                        let mut r=recipe.clone();r.version=r.version.max(if let Some(p)=&state.edit.wood_bundle {p.required_version()}else if state.edit.junction_flow.is_some(){13}else{11});r.edits.insert(id.clone(),state.edit.clone());
                        send(commands,match action{Action::Preview=>Op::Preview{recipe:Box::new(r),policy:ManualPolicy::Preserve},Action::Apply=>Op::Publish{recipe:Box::new(r),policy:ManualPolicy::Preserve},Action::Cancel=>unreachable!()});
                    }
            }
            if recipe.source.organs.iter().any(|o|o.id==*id && matches!(o.shape,crate::botany::Shape::Blade{..})) {
                ui.collapsing("Superfície da lâmina / espata",|ui|{
                    let mut enabled=state.edit.blade_surface.is_some();
                    if ui.checkbox(&mut enabled,"Relevo e assimetria").changed(){state.edit.blade_surface=enabled.then(Default::default);}
                    if let Some(s)=state.edit.blade_surface.as_mut(){
                        ui.add(egui::Slider::new(&mut s.asymmetry,-0.9..=0.9).text("Assimetria entre os lados"));
                        for (label,value) in [("Curvatura da borda (m)",&mut s.edge_curl),("Ondulação da borda (m)",&mut s.edge_wave),("Altura das nervuras (m)",&mut s.vein_height)] {ui.add(egui::DragValue::new(value).speed(0.00005).prefix(label));}
                        ui.add(egui::Slider::new(&mut s.wave_count,0..=32).text("Ondas"));
                        ui.add(egui::Slider::new(&mut s.veins,0..=32).text("Nervuras por lado"));
                        ui.add(egui::Slider::new(&mut s.vein_sweep,0. ..=1.).text("Abertura das nervuras"));
                    }
                    ui.horizontal(|ui|{
                        if ui.button("Prévia da superfície").clicked(){let mut r=recipe.clone();r.version=r.version.max(18);r.edits.insert(id.clone(),state.edit.clone());send(commands,Op::Preview{recipe:Box::new(r),policy:ManualPolicy::Preserve});}
                        if ui.button("Aplicar superfície").clicked(){send(commands,Op::EditOrgan{prefix:recipe.prefix.clone(),organ:id.clone(),edit:state.edit.clone()});}
                        if ui.button("Cancelar superfície").clicked(){state.edit=recipe.edits.get(id).cloned().unwrap_or_default();send(commands,Op::CancelPreview);}
                    });
                });
            }
            ui.collapsing("Curva de crescimento do galho",|ui|{
                ui.label("Curvatura na base / ponta (rad/m), nos dois eixos locais");
                for (label,values) in [("Base",&mut state.edit.deformation.base),("Ponta",&mut state.edit.deformation.tip)] {
                    ui.horizontal(|ui|{ui.label(label);for v in values{ui.add(egui::DragValue::new(v).speed(0.02).range(-10. ..=10.));}});
                }
                ui.add(egui::Slider::new(&mut state.edit.deformation.sag,-2. ..=2.).text("Pendência pelo comprimento"));
                ui.add(egui::Slider::new(&mut state.edit.deformation.tropism,-2. ..=2.).text("Crescer para cima / baixo"));
                ui.add(egui::Slider::new(&mut state.edit.deformation.twist,-3. ..=3.).text("Torção (rad/m)"));
                ui.add(egui::Slider::new(&mut state.edit.deformation.irregularity,0. ..=1.).text("Irregularidade 3D"));
                ui.add(egui::Slider::new(&mut state.edit.deformation.frequency,0.1..=8.).text("Frequência"));
                if ui.button("Prévia da curva").clicked(){let mut r=recipe.clone();r.edits.insert(id.clone(),state.edit.clone());send(commands,Op::Preview{recipe:Box::new(r),policy:ManualPolicy::Preserve});}
            });
            ui.label("Rotação (rad) / deslocamento (m)");
            ui.horizontal(|ui|{for x in &mut state.edit.rotation{ui.add(egui::DragValue::new(x).speed(0.02));}});
            ui.horizontal(|ui|{for x in &mut state.edit.offset{ui.add(egui::DragValue::new(x).speed(0.01));}});
            if ui.button("Aplicar ajuste ao órgão").clicked(){send(commands,Op::EditOrgan{prefix:recipe.prefix.clone(),organ:id.clone(),edit:state.edit.clone()});}
            if ui.button("Podar órgão na fonte").clicked(){let mut r=recipe.clone();r.pruned.insert(id.clone());send(commands,Op::Publish{recipe:Box::new(r),policy:ManualPolicy::Preserve});}
        }
        ui.collapsing("Deformação e crescimento",|ui|{
            ui.label("Ensaio da planta; contatos por seções e chão.");
            ui.add(egui::Slider::new(&mut state.physics.age,0. ..=20.).text("Fase de expansão do ensaio"));
            ui.add(egui::Slider::new(&mut state.physics.growth_rate,0. ..=2.).text("Expansão do ensaio / s"));
            ui.horizontal(|ui|{ui.label("Vento");for x in &mut state.physics.wind{ui.add(egui::DragValue::new(x).speed(0.1).range(-30. ..=30.));}});
            ui.checkbox(&mut state.physics.use_scene_wind,"Usar campo de vento da cena");
            ui.checkbox(&mut state.physics.self_contact,"Contato entre órgãos");ui.checkbox(&mut state.physics.leaf_contact,"Incluir lâminas no contato");
            let mut action=None;
            ui.horizontal_wrapped(|ui|{
                if ui.button("Iniciar ensaio").clicked(){action=Some(dynamics::Action::Start{settings:state.physics.clone()});}
                if ui.button("120 passos").clicked(){action=Some(dynamics::Action::Step{ticks:120});}
                if ui.button("Restaurar").clicked(){action=Some(dynamics::Action::Reset);}
            });
            if let Some(session)=&service.botany.physics && service.botany.revision==Some(service.engine.revision){
                ui.label(format!("Passo {} · massa {:.3} kg",session.tick,session.mass()));
                if ui.button(if session.playing{"Pausar ensaio"}else{"Animar com a cena"}).clicked(){action=Some(dynamics::Action::Play{playing:!session.playing});}
                if ui.button("Crescer até idade escolhida").clicked(){action=Some(dynamics::Action::Grow{age:state.physics.age});}
                if let Some(id)=&service.botany.organ && ui.button("Podar durante o ensaio").clicked(){action=Some(dynamics::Action::Prune{organ:id.clone()});}
            }
            if let Some(action)=action{send(commands,Op::Physics{prefix:recipe.prefix.clone(),action});}
        });
    });
}

#[cfg(test)]
mod living_slider_tests {
    use super::*;

    #[test]
    fn living_age_draft_tracks_plant_time_not_unrelated_revisions() {
        let root = tempfile::tempdir().unwrap();
        let mut scene = crate::model::RoomRecipe::default().generate().unwrap();
        scene.entities.clear();
        let mut service = Service::new(root.path(), scene).unwrap();
        service
            .execute(
                Command::Botany {
                    operation: Box::new(Op::CreateLiving {
                        definition: Default::default(),
                        born: 0,
                    }),
                }
                .into(),
            )
            .unwrap();
        service
            .execute(
                Command::Botany {
                    operation: Box::new(Op::Open {
                        open: true,
                        prefix: Some("living".into()),
                    }),
                }
                .into(),
            )
            .unwrap();
        let ctx = egui::Context::default();
        let mut state = State::default();
        let frame = |state: &mut State, service: &Service| {
            ctx.begin_pass(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 1200.),
                )),
                ..Default::default()
            });
            egui::CentralPanel::default()
                .show(&ctx, |ui| properties(ui, service, state, &mut Vec::new()));
            let _ = ctx.end_pass();
        };
        frame(&mut state, &service);
        state.living_age_years = 0.8;
        service.engine.revision += 1;
        frame(&mut state, &service);
        assert_eq!(state.living_age_years, 0.8);
        service
            .execute(
                Command::Botany {
                    operation: Box::new(Op::Living {
                        prefix: "living".into(),
                        action: crate::botany::growth::Action::Advance { time: 190 },
                    }),
                }
                .into(),
            )
            .unwrap();
        frame(&mut state, &service);
        assert_eq!(state.living_age_years, 190. / 365.);
        service.execute(Command::Undo.into()).unwrap();
        frame(&mut state, &service);
        assert_eq!(state.living_age_years, 0.);
    }
}
