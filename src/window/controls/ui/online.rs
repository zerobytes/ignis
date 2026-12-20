use super::*;
use crate::{
    network::lobby::{Action, View},
    service::RoomOperation as Op,
};

#[derive(Default)]
pub(super) struct Online {
    name: String,
    capacity: usize,
    port: u16,
    visible_lan: bool,
    advertise: String,
    password: String,
    invitation: String,
    character: String,
}
impl Online {
    pub(super) fn show(&mut self, ui: &mut Ui, service: &Service, commands: &mut Vec<Command>) {
        let mut send = |operation| commands.push(Command::MultiplayerRoom { operation });
        ui.add_space(12.);
        if !service.room_active() {
            if service.network_active() {
                ui.label("Encerre a sessão atual primeiro.");
                return;
            }
            let count = service
                .room_players()
                .len()
                .min(crate::network::lobby::MAX_MEMBERS);
            ui.heading("Jogar com amigos");
            hint(
                ui,
                "Cada sala salva o progresso neste computador. Use o mesmo nome para continuar.",
            );
            ui.label("Senha opcional para hospedar ou entrar");
            ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .char_limit(128),
            );
            card(ui, |ui| {
                ui.strong("Hospedar uma sala");
                ui.checkbox(&mut self.visible_lan, "Divulgar convite na rede local");
                if self.visible_lan {
                    hint(
                        ui,
                        "Qualquer pessoa na rede poderá entrar se você não definir uma senha.",
                    );
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .hint_text("Nome da sala")
                        .char_limit(64),
                );
                if count < 2 {
                    ui.colored_label(
                        AMBER,
                        "Para jogar em dupla, a cena precisa de dois Players.",
                    );
                }
                if service.engine.planet_active() {
                    ui.colored_label(AMBER, "O modo planetário funciona apenas offline.");
                }
                self.capacity = if self.capacity == 0 {
                    count
                } else {
                    self.capacity.min(count)
                };
                if count > 0 {
                    ui.add(egui::Slider::new(&mut self.capacity, 1..=count).text("Jogadores"));
                }
                ui.collapsing("Endereço de rede",|ui|{
                    ui.add(egui::TextEdit::singleline(&mut self.advertise).hint_text("IPv4 automático da rede local"));
                    ui.horizontal(|ui|{ui.label("Porta UDP");ui.add(egui::DragValue::new(&mut self.port));});
                    hint(ui,"Porta 0 seleciona uma porta livre. Pela internet, informe o IP público e encaminhe a porta UDP.");
                });
                if ui
                    .add_enabled(
                        !service.engine.planet_active()
                            && count > 0
                            && !self.name.trim().is_empty(),
                        Button::new("Hospedar"),
                    )
                    .clicked()
                {
                    send(Op::Host {
                        visible_lan: self.visible_lan,
                        name: self.name.trim().into(),
                        capacity: self.capacity,
                        port: self.port,
                        advertise: self.advertise.clone(),
                        password: std::mem::take(&mut self.password),
                    });
                }
            });
            card(ui, |ui| {
                ui.strong("Entrar por convite");
                ui.add(
                    egui::TextEdit::singleline(&mut self.invitation)
                        .hint_text("Cole o convite ignis1…")
                        .char_limit(32768),
                );
                if ui
                    .add_enabled(!self.invitation.is_empty(), Button::new("Entrar"))
                    .clicked()
                {
                    send(Op::Join {
                        invite: self.invitation.clone(),
                        password: std::mem::take(&mut self.password),
                    });
                }
            });
            let info = service.room_info();
            if info["scanning"] == true {
                ui.spinner();
            } else if ui.button("Buscar salas na rede local").clicked() {
                send(Op::Discover);
            }
            if let Some(rooms) = info["rooms"].as_array() {
                for r in rooms {
                    if ui
                        .button(format!(
                            "{} · {}",
                            r["name"].as_str().unwrap_or_default(),
                            r["address"].as_str().unwrap_or_default()
                        ))
                        .clicked()
                    {
                        send(Op::Join {
                            invite: r["invite"].as_str().unwrap_or_default().into(),
                            password: std::mem::take(&mut self.password),
                        });
                    }
                }
            }
            return;
        }
        let info = service.room_info();
        if let Some(e) = info["error"].as_str() {
            ui.colored_label(AMBER, e);
        }
        if let Some(code) = info["invite"].as_str() {
            if ui.button("Copiar convite").clicked() {
                ui.ctx().copy_text(code.into());
            }
            hint(
                ui,
                if info["visible_lan"] == true {
                    "Convite visível na rede local."
                } else {
                    "Envie apenas a pessoas de confiança. Compartilhe a senha separadamente."
                },
            );
        }
        if let Ok(view) = serde_json::from_value::<View>(info["lobby"].clone()) {
            let me = info["session"].as_u64();
            let leader = me == view.leader;
            ui.heading(format!(
                "{}   {}/{}",
                view.name,
                view.members.len(),
                view.capacity
            ));
            ui.label(format!(
                "{} ms  ·  {} pacotes perdidos",
                info["ping_ms"], info["lost_packets"]
            ));
            if view.started {
                ui.colored_label(GREEN, "Partida em andamento");
            }
            for m in &view.members {
                let mine = Some(m.session) == me;
                card(ui, |ui| {
                    ui.strong(format!(
                        "{}{}{}",
                        m.player,
                        if mine { " (você)" } else { "" },
                        if Some(m.session) == view.leader {
                            " · líder"
                        } else {
                            ""
                        }
                    ));
                    if !m.connected {
                        ui.label("Desconectado");
                    } else if !view.started && mine {
                        let mut ready = m.ready;
                        if ui.checkbox(&mut ready, "Estou pronto").changed() {
                            send(Op::Lobby {
                                command: Action::Ready { ready },
                            });
                        }
                    } else if !view.started {
                        ui.label(if m.ready { "Pronto" } else { "Aguardando" });
                    }
                    if leader && !mine {
                        if ui
                            .add_enabled(m.connected, Button::new("Passar liderança"))
                            .clicked()
                        {
                            send(Op::Lobby {
                                command: Action::Transfer { session: m.session },
                            });
                        }
                        if ui.button("Expulsar").clicked() {
                            send(Op::Lobby {
                                command: Action::Kick { session: m.session },
                            });
                        }
                    }
                });
            }
            if leader
                && !view.started
                && ui
                    .add_enabled(
                        view.members.iter().all(|m| m.ready && m.connected),
                        Button::new("Iniciar partida"),
                    )
                    .clicked()
            {
                send(Op::Lobby {
                    command: Action::Start,
                });
            }
        } else if info["busy"] == true || info["connecting"] == true {
            if info["error"].is_null() {
                ui.spinner();
                ui.label("Conectando…");
            }
        } else {
            ui.heading("Seu personagem");
            if let Some(list) = info["characters"].as_array() {
                for c in list {
                    if ui
                        .button(format!(
                            "Jogar com {}",
                            c["name"].as_str().unwrap_or_default()
                        ))
                        .clicked()
                    {
                        send(Op::Select {
                            id: c["id"].as_str().unwrap_or_default().into(),
                        });
                    }
                }
                if list.is_empty() {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.character)
                            .hint_text("Nome do personagem"),
                    );
                    if ui.button("Criar personagem").clicked() {
                        send(Op::Create {
                            name: self.character.trim().into(),
                        });
                    }
                }
            }
            if ui.button("Atualizar").clicked() {
                send(Op::Refresh);
            }
        }
        ui.separator();
        if ui
            .button(if info["host"] == true {
                "Salvar e encerrar para todos"
            } else {
                "Sair da sala"
            })
            .clicked()
        {
            send(Op::Leave);
            self.invitation.clear();
        }
    }
}
