use ignis::{
    engine::{Command, Request},
    model::RoomRecipe,
    service::Service,
};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

fn main() -> anyhow::Result<()> {
    if std::env::args().any(|arg| arg == "--stone-world") {
        return ignis::granular::run();
    }
    if std::env::args().nth(1).as_deref() == Some("characters") {
        return ignis::network::characters::run(std::env::args().skip(2));
    }
    if std::env::args().nth(1).as_deref() == Some("account-key") {
        let path = std::env::args_os()
            .nth(2)
            .ok_or_else(|| anyhow::anyhow!("Usage: ignis account-key PRIVATE_KEY_PATH"))?;
        println!(
            "{}",
            ignis::network::accounts::create_key(std::path::Path::new(&path))?
        );
        return Ok(());
    }
    let mut root = default_root()?;
    if std::env::args().nth(1).as_deref() == Some("benchmark") {
        return ignis::performance::cli::benchmark(std::env::args().skip(2), root);
    }
    if std::env::args().nth(1).as_deref() == Some("loadtest") {
        return ignis::network::loadtest::run(std::env::args().skip(2));
    }
    if let Some(command @ ("predict" | "calibrate")) = std::env::args().nth(1).as_deref() {
        return ignis::performance::cli::predict(command == "calibrate", std::env::args().skip(2), root);
    }
    let mut scene = None;
    let mut mesh_lods = None;
    let mut mcp = false;
    let mut window = false;
    let mut editor = false;
    let mut server = None;
    let mut connect = None;
    let mut command = None;
    let mut continuous = false;
    let mut machine_controls = None;
    let mut planet_runtime = None;
    let mut overworld = None;
    let mut planet_view_distance = None;
    let mut first_person = None;
    let mut third_person = None;
    let mut project = None;
    let mut play = false;
    let mut live_controls = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                root = PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--root requires a directory"))?,
                )
            }
            "--scene" => {
                scene = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--scene requires a relative path"))?,
                )
            }
            "--mcp" => mcp = true,
            "--project" => {
                let path = PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--project requires a project directory"))?,
                );
                root = path.clone();
                project = Some(path);
            }
            "--play" => play = true,
            "--live-controls" => {
                live_controls = true;
                window = true;
            }
            "--mesh-lods" => {
                mesh_lods = Some(args.next().ok_or_else(|| {
                    anyhow::anyhow!("--mesh-lods requires a relative .ignis-lod path")
                })?)
            }
            "--connect" => {
                connect = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--connect requires IP:port"))?,
                );
            }
            "--server" => {
                server = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--server requires IP:port"))?,
                )
            }
            "--window" => window = true,
            "--continuous" => continuous = true,
            "--machine-controls" => {
                machine_controls = Some(args.next().ok_or_else(|| {
                    anyhow::anyhow!("--machine-controls requires a profile path")
                })?);
                continuous = true;
                window = true;
            }
            "--overworld" => {
                overworld = Some(args.next().ok_or_else(|| anyhow::anyhow!(
                    "--overworld requires a root-relative .ignis-world document"
                ))?);
            }
            "--planet-runtime" => {
                planet_runtime = Some(args.next().ok_or_else(|| {
                    anyhow::anyhow!(
                        "--planet-runtime requires a project-relative configuration path"
                    )
                })?)
            }
            "--planet-view-distance" => {
                planet_view_distance = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--planet-view-distance requires metres"))?
                        .parse::<f64>()?,
                );
            }
            "--first-person" => {
                first_person = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--first-person requires a player ID"))?,
                )
            }
            "--third-person" => {
                third_person = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--third-person requires a player ID"))?,
                );
            }
            "--editor" => {
                editor = true;
                window = true;
            }
            "--command" => {
                command = Some(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--command requires a JSON request"))?,
                )
            }
            "--help" | "-h" => {
                println!("--live-controls opens a companion window for live gameplay settings. F6 toggles it.");
                println!("--machine-controls PROFILE.json: play a local tracked assembly with keyboard and orbit camera.");
                println!(
                    "ignis [--root DIRECTORY] [--scene RELATIVE_JSON] [--window | --editor] [--mcp]\nignis [--root DIRECTORY] [--scene RELATIVE_JSON] --command '{{\"command\":{{\"op\":\"inspect\"}}}}'\n\n--connect IP:port: join using IGNIS_SERVER_CERTIFICATE (Base64 DER), IGNIS_ACCOUNT_KEY and IGNIS_CHARACTER.\n--server IP:port: authoritative headless QUIC host; requires IGNIS_CHARACTER_STORE or IGNIS_ROSTER. Optional IGNIS_WORLD_SAVE and IGNIS_WORLD_ID enable persistent hosting.\nignis characters IP:port list | create NAME | retire ID: manage characters using IGNIS_ACCOUNT_KEY and IGNIS_SERVER_CERTIFICATE.\nignis account-key PATH: create a private key and print the public key. Clients use IGNIS_ACCOUNT_KEY and IGNIS_CHARACTER.\n--mcp: newline-delimited MCP stdio. Combine with --window to see the same world.\n--editor: native editor with menus, workspaces and dockable areas.\n--mesh-lods PATH: load and enable a compiled .ignis-lod package before the first frame.\n--continuous: unbounded offline runtime without recording input history.\n--overworld CONFIG: open a procedural .ignis-world without a scene file.\n--planet-runtime CONFIG: offline single-player transported surface runtime (requires --continuous).\n--planet-view-distance METRES: surface-to-globe session camera (requires planet runtime).\n--project DIRECTORY: open a project (its ignis.project.json entry scene) as the editor would; sets --root.\n--play: start the simulation instead of waiting paused.\n--first-person PLAYER: session camera at the player eyes; click to look, Esc releases mouse.\n--third-person PLAYER: orbital player camera with physical obstruction handling.\nNative planet: wheel zooms the active view, G toggles globe, F returns to the player.\nNative: F toggles player view; Tab first/third; wheel zooms third; C execution mode at paused tick0.\nDefault: native playable window, paused. WASD/arrows move; P play/pause; R reset; Esc close.\nAll game controls use the same command API exposed by MCP.\n\nignis benchmark --help: measure a scene on this machine (versioned report under artifacts/benchmarks/).\nignis predict --help: predict a benchmarked scene on consoles, PC GPUs, Steam Deck and Macs.\nignis loadtest --help: many windowless multiplayer clients in one process against a host.\nFile paths are confined to --root. Closing stdin does not close an open window."
                );
                return Ok(());
            }
            _ => anyhow::bail!("Unknown argument: {arg}"),
        }
    }
    anyhow::ensure!(
        command.is_none() || (!mcp && !window && server.is_none()),
        "--command cannot be combined with --mcp or --window"
    );
    anyhow::ensure!(
        machine_controls.is_none()
            || (!mcp
                && !editor
                && server.is_none()
                && planet_runtime.is_none()
                && first_person.is_none()
                && third_person.is_none()
                && scene.is_some()),
        "Machine controls require a standalone local --scene"
    );
    anyhow::ensure!(
        !live_controls || (!editor && server.is_none() && machine_controls.is_none()),
        "--live-controls requires the local gameplay window"
    );
    if connect.is_some() {
        anyhow::ensure!(
            server.is_none()
                && !editor
                && !play
                && !continuous
                && !live_controls
                && planet_runtime.is_none()
                && planet_view_distance.is_none()
                && first_person.is_none()
                && third_person.is_none()
                && machine_controls.is_none()
                && command.is_none()
                && scene.is_none()
                && project.is_none()
                && mesh_lods.is_none(),
            "--connect requires a standalone remote client"
        );
    }
    anyhow::ensure!(
        overworld.is_none() || (scene.is_none() && project.is_none() && planet_runtime.is_none()
            && !editor && server.is_none() && connect.is_none() && machine_controls.is_none()),
        "--overworld starts a local procedural world independently of project scenes"
    );
    let mut service = Service::new(&root, RoomRecipe::default().generate()?)?;
    if editor && let Some(path) = ignis::project_browser::default_file() {
        if let Err(error) = service.execute(
            Command::UseProjectLibrary {
                path: path.to_string_lossy().into_owned(),
            }
            .into(),
        ) {
            service.project_library.warning =
                Some(format!("Biblioteca não carregada: {}", error.message));
        } else if let Err(error) = service.execute(
            Command::DiscoverProjects {
                paths: ignis::project_browser::discovery_locations(),
            }
            .into(),
        ) {
            service.project_library.warning = Some(format!(
                "Não foi possível procurar projetos: {}",
                error.message
            ));
        }
    }
    // A project opens as the editor would open it: its entry scene and
    // everything that scene declares (a planet runtime, its world).
    if let Some(path) = project {
        anyhow::ensure!(scene.is_none(), "--project opens its entry scene; leave out --scene");
        service.execute(
            Command::OpenProject {
                path: path.to_string_lossy().into_owned(),
                discard_changes: true,
            }
            .into(),
        )?;
    }
    if let Some(path) = scene {
        service.execute(Command::LoadScene { path }.into())?;
    }
    // Load compiled representations before creating any visible render surface.
    // Dense scenes must not submit their full source during startup negotiation.
    if let Some(path) = mesh_lods {
        service.execute(Command::LoadMeshLods { path }.into())?;
        service.execute(
            Command::SetMeshLodSettings {
                settings: ignis::mesh_lods::Settings {
                    enabled: true,
                    ..Default::default()
                },
            }
            .into(),
        )?;
    }
    if continuous {
        service.execute(
            Command::SetExecutionMode {
                mode: ignis::engine::ExecutionMode::Continuous,
            }
            .into(),
        )?;
    }
    if let Some(path) = overworld {
        service.execute(Command::LoadOverworld { path }.into())?;
    }
    if let Some(path) = planet_runtime {
        anyhow::ensure!(
            !editor && server.is_none(),
            "Planet runtime currently requires offline gameplay"
        );
        service.execute(Command::LoadPlanetRuntime { path }.into())?;
    }
    anyhow::ensure!(
        first_person.is_none() || third_person.is_none(),
        "Choose either --first-person or --third-person"
    );
    let perspective = if third_person.is_some() {
        ignis::player_view::Mode::ThirdPerson
    } else {
        ignis::player_view::Mode::FirstPerson
    };
    if let Some(actor) = first_person.or(third_person) {
        anyhow::ensure!(
            !editor && server.is_none(),
            "Player views require local gameplay, not editor/server"
        );
        let e = service
            .engine
            .scene
            .entities
            .iter()
            .find(|e| e.id == actor)
            .ok_or_else(|| anyhow::anyhow!("Player not found"))?;
        let c = &service.engine.scene.camera;
        let view = ignis::player_view::Config {
            actor,
            yaw_degrees: (c.target[0] - c.position[0])
                .atan2(c.position[2] - c.target[2])
                .to_degrees(),
            pitch_degrees: 0.,
            eye_height: (e.transform.size[1] * 0.9).min(1.65),
            fov_degrees: 75.,
            mode: perspective,
            third_person: Default::default(),
        };
        service.execute(Command::SetPlayerView { view: Some(view) }.into())?;
    }
    if let Some(distance_meters) = planet_view_distance {
        let mut view = service.engine.planet_view_settings()?;
        view.distance_meters = distance_meters;
        service.execute(Command::SetPlanetView { view: Some(view) }.into())?;
    }
    if let Some(address) = connect {
        let certificate_der = std::env::var("IGNIS_SERVER_CERTIFICATE")
            .map_err(|_| anyhow::anyhow!("Set IGNIS_SERVER_CERTIFICATE from the trusted host"))?;
        service.execute(
            Command::ConnectMultiplayer {
                address,
                certificate_der,
                conditions: None,
            }
            .into(),
        )?;
    }
    if let Some(address) = &server {
        anyhow::ensure!(!window, "--server runs headless; use MCP to inspect it");
        service.execute(
            Command::StartMultiplayerHost {
                address: address.clone(),
                capacity: ignis::targeting::MAX_PLAYERS,
                relevance: Some(Default::default()),
            }
            .into(),
        )?;
    }
    if play {
        service.execute(Command::Play.into())?;
    }
    if let Some(command) = command {
        let reply = service.execute(serde_json::from_str::<Request>(&command)?)?;
        println!("{}", serde_json::to_string_pretty(&reply.data)?);
        return Ok(());
    }
    if !mcp && server.is_none() {
        window = true;
    }
    let service = Arc::new(Mutex::new(service));
    if window {
        service.lock().unwrap().window_used = true;
        if mcp {
            let shared = service.clone();
            mcp_thread(move || {
                if let Err(e) =
                    ignis::mcp::serve(std::io::stdin().lock(), std::io::stdout().lock(), shared)
                {
                    eprintln!("MCP transport: {e}");
                }
            });
        }
        if editor {
            ignis::editor_window::run(service)?;
        } else if let Some(profile) = machine_controls {
            ignis::window::run_machine(service, &profile)?;
        } else if live_controls {
            ignis::window::run_with_controls(service)?;
        } else {
            ignis::window::run(service)?;
        }
    } else {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = service.clone();
        let finished = stop.clone();
        let clock = std::thread::spawn(move || {
            let mut last = Instant::now();
            let mut accumulator = 0.;
            while !finished.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(4));
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f32().min(0.1);
                last = now;
                let mut s = shared.lock().unwrap();
                if !s.engine.playing {
                    let _ = s.poll_network();
                }
                if s.engine.playing && !s.window_used {
                    accumulator += elapsed;
                    while accumulator >= ignis::model::FIXED_DT {
                        if s.advance(1).is_err() {
                            s.engine.playing = false;
                            break;
                        }
                        accumulator -= ignis::model::FIXED_DT;
                    }
                } else {
                    accumulator = 0.;
                }
            }
        });
        let result = if server.is_some() && !mcp {
            let mut announced = false;
            loop {
                std::thread::sleep(Duration::from_millis(50));
                let mut s = service.lock().unwrap();
                let state = s.execute(Command::InspectMultiplayerHost.into())?.data;
                let status = state["transport"]["state"].as_str().unwrap_or("");
                if status == "failed" {
                    break Err(anyhow::anyhow!(
                        "QUIC host: {}",
                        state["transport"]["error"]
                    ));
                }
                if status == "listening" && !announced {
                    eprintln!("{}", serde_json::to_string(&state["transport"])?);
                    announced = true;
                }
                if s.engine.exit_requested {
                    break Ok(());
                }
            }
        } else {
            // MCP runs on its own thread so this main thread can host a native
            // window later (winit requires the main thread on macOS).
            let done = Arc::new(AtomicBool::new(false));
            let transport = {
                let shared = service.clone();
                let done = done.clone();
                mcp_thread(move || {
                    let result = ignis::mcp::serve(
                        std::io::stdin().lock(),
                        std::io::stdout().lock(),
                        shared,
                    );
                    done.store(true, Ordering::Relaxed);
                    result
                })
            };
            loop {
                std::thread::sleep(Duration::from_millis(30));
                let request = service.lock().unwrap().window_request.take();
                if let Some(editor) = request {
                    service.lock().unwrap().window_used = true;
                    let shown = if editor {
                        ignis::editor_window::run(service.clone())
                    } else {
                        ignis::window::run(service.clone())
                    };
                    if let Err(e) = shown {
                        eprintln!("Native window: {e}");
                    }
                }
                if done.load(Ordering::Relaxed) {
                    break;
                }
            }
            transport
                .join()
                .map_err(|_| anyhow::anyhow!("MCP transport thread panicked"))?
                .map_err(anyhow::Error::from)
        };
        stop.store(true, Ordering::Relaxed);
        let _ = clock.join();
        service.lock().unwrap().execute(Command::StopMultiplayerHost.into())?;
        result?;
    }
    Ok(())
}

/// The MCP transport runs commands (benchmarks, captures, scene loads) on
/// its own thread; give it the main thread's room instead of the 2 MiB
/// default, which unoptimized builds overflow.
fn mcp_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    std::thread::Builder::new()
        .name("mcp".into())
        .stack_size(64 << 20)
        .spawn(work)
        .expect("MCP thread")
}

fn default_root() -> std::io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    // The local .app lives in artifacts/. Keep launch-from-Finder scoped to this project.
    if executable
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n == "MacOS")
        && let Some(project) = executable.ancestors().nth(5)
        && project.join("Cargo.toml").is_file()
    {
        return Ok(project.to_path_buf());
    }
    std::env::current_dir()
}
