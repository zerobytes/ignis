//! Director commands share one session with the editor. Only finished output
//! is published, and the live simulation is never stepped or rewound.
use super::*;
use crate::director::{Operation as Op, Sequence};
use std::process::{Command as Process, Stdio};

fn encoder() -> PathBuf {
    if let Some(path) = std::env::var_os("IGNIS_FFMPEG") {
        return path.into();
    }
    if let Some(home) = std::env::var_os("HOME") {
        let path = PathBuf::from(home).join(".local/share/ignis/bin/ffmpeg");
        if path.is_file() {
            return path;
        }
    }
    "ffmpeg".into()
}

fn sequence_path(path: &str) -> Result<()> {
    if !path.ends_with(".ignis-director") {
        return Err(invalid("Use .ignis-director for sequence files"));
    }
    Ok(())
}

impl Service {
    pub(crate) fn film_available(&self) -> bool {
        !self.engine.playing && !self.network_active() && !self.engine.planet_view_active()
    }

    pub(crate) fn film_camera(&self) -> crate::model::Camera {
        self.director
            .stage
            .clone()
            .or_else(|| {
                if self.engine.planet_active() {
                    self.engine.player_camera()
                } else {
                    self.editor.current().camera.clone()
                }
            })
            .unwrap_or_else(|| self.engine.scene.camera.clone())
    }

    pub(crate) fn film_preview(&self) -> bool {
        self.director.preview && self.director.sequence.is_some() && self.film_available()
    }

    pub(crate) fn film_frame(&self, frame: &mut RenderFrame, index: u32) {
        let s = self.director.sequence.as_ref().unwrap();
        let camera = s.active(index).at(index);
        frame.meshes.dynamic_material_assets.clear();
        self.engine.update_view_frame(
            frame,
            &self.engine.scene.meshes,
            Some((&camera, s.wind_offset(index))),
        );
        frame.light = s.light.at(index, &frame.light);
    }

    // A sequence can be reused across scene tabs. Check the current residence
    // again on playback and export, including sequences from local undo history.
    fn check_shots(&self, seq: &Sequence, frames: std::ops::Range<u32>) -> Result<()> {
        if let Some(world) = &self.engine.simulation.planet {
            let base = self.engine.surface_light();
            for i in frames {
                world
                    .validate_shot(&seq.active(i).at(i), &seq.light.at(i, &base))
                    .map_err(|e| invalid(format!("Director frame {i}: {e}")))?;
            }
        }
        Ok(())
    }

    fn film_sample(&self, index: u32) -> Result<Value> {
        let s = self.director.sequence()?;
        if index >= s.frames {
            return Err(invalid("Frame outside sequence"));
        }
        self.check_shots(s, index..index + 1)?;
        let rig = s.active(index);
        let seconds = index as f64 / s.fps as f64;
        let wind_seconds = self
            .engine
            .wind_source()
            .map(|w| w.time + s.wind_offset(index));
        Ok(
            json!({"frame":index,"seconds":seconds, "wind_seconds":wind_seconds,"camera_id":rig.id,
            "camera":rig.at(index),"light":s.light.at(index,&self.engine.surface_light()),
            "world_tick":self.engine.simulation.tick,"director_revision":self.director.revision}),
        )
    }

    pub(super) fn director_command(&mut self, op: &Op, expected: Option<u64>) -> Result<Reply> {
        if expected.is_some_and(|v| v != self.director.revision) {
            return Err(invalid(
                "Director revision changed. Inspect the sequence before editing",
            ));
        }
        if !self.film_available()
            && !matches!(
                op,
                Op::Inspect
                    | Op::Open { open: false }
                    | Op::Save { .. }
                    | Op::Play { playing: false }
            )
        {
            return Err(invalid(
                "Pause the offline scene and leave orbital view before filming",
            ));
        }
        let mut data = json!({});
        let mut saved = None;
        let mut reset = false;
        let next = match op {
            Op::Inspect => {
                let d = &self.director;
                data = json!({"sequence":d.sequence,"saved":d.saved,"undo":d.undo.len(),"redo":d.redo.len(),
                   "scene":self.scene_path,"world_tick":self.engine.simulation.tick,"scene_revision":self.engine.revision,
                   "available":self.film_available(),"planet_surface":self.engine.planet_active() && !self.engine.planet_view_active(),
                   "stage_camera":self.film_camera(),"clip":self.engine.surface_clip(),
                   "sample":self.film_sample(d.cursor()).ok()});
                None
            }
            Op::Open { open } => {
                self.director.open = *open;
                if !open {
                    self.director.frame = self.director.cursor();
                    self.director.preview = false;
                    self.director.play = None;
                }
                None
            }
            Op::Stage { camera } => {
                if let Some(c) = camera {
                    c.validate()?;
                    if let Some(world) = &self.engine.simulation.planet {
                        world.validate_shot(c, &self.engine.surface_light())?;
                    }
                }
                self.director.stage = camera.clone();
                data["stage_camera"] = json!(self.film_camera());
                None
            }
            Op::New => {
                reset = true;
                Some(Sequence::new(&self.film_camera()))
            }
            Op::Replace { sequence } => Some((**sequence).clone()),
            Op::Cut { frame, camera } => {
                let mut s = self.director.sequence()?.clone();
                s.cut(*frame, camera.clone());
                Some(s)
            }
            Op::PutCamera { camera } => {
                let mut s = self.director.sequence()?.clone();
                if let Some(r) = s.cameras.iter_mut().find(|c| c.id == camera.id) {
                    *r = camera.clone();
                } else {
                    s.cameras.push(camera.clone());
                }
                Some(s)
            }
            Op::Compose {
                frame,
                width,
                height,
                points,
                occlusion,
            } => {
                use crate::mesh_screen::{Projection, ProjectionStatus, Visibility};
                if !(1..=1024).contains(&points.len())
                    || points.iter().flatten().any(|x| !x.is_finite())
                {
                    return Err(invalid("Provide 1–1024 finite world points"));
                }
                data = self.film_sample(*frame)?;
                let mut view = crate::network::presentation::empty(
                    self.engine.scene.camera.clone(),
                    self.engine.scene.light.clone(),
                );
                self.film_frame(&mut view, *frame);
                let projection = Projection::with_clip(&view.camera, *width, *height, view.clip)?;
                let mut visibility = Visibility::default();
                if *occlusion {
                    if view
                        .meshes
                        .triangle_count()
                        .saturating_add(view.boxes.len().saturating_mul(12))
                        > 2_000_000
                    {
                        return Err(invalid(
                            "Geometry ray checks exceed 2M triangles. Use projection only or capture the shot",
                        ));
                    }
                    visibility.prepare_frame(&view)?;
                }
                data["points"]=Value::Array(points.iter().map(|point|{
                    let (status,pixel)=projection.project_classified((*point).into());
                    let clear=(*occlusion && status==ProjectionStatus::InViewport)
                        .then(||visibility.visible(&projection,(*point).into()));
                    json!({"point":point,"status":status,"pixel":pixel,"clear_geometry_ray":clear})
                }).collect());
                None
            }
            Op::Sample { frame } => {
                data = self.film_sample(*frame)?;
                None
            }
            Op::Seek { frame, preview } => {
                data = self.film_sample(*frame)?;
                self.director.frame = *frame;
                self.director.preview = *preview;
                self.director.open |= preview;
                self.director.play = None;
                None
            }
            Op::Play { playing } => {
                let seq = self.director.sequence()?;
                if *playing {
                    self.check_shots(seq, 0..seq.frames)?;
                }
                self.director.frame = self.director.cursor();
                self.director.play = playing.then(std::time::Instant::now);
                self.director.preview |= playing;
                self.director.open |= playing;
                None
            }
            Op::Undo | Op::Redo => {
                let candidate = if matches!(op, Op::Undo) {
                    self.director.undo.back()
                } else {
                    self.director.redo.last()
                };
                if let Some(seq) = candidate {
                    self.check_shots(seq, 0..seq.frames)?;
                }
                let d = &mut self.director;
                if matches!(op, Op::Undo) {
                    let previous = d
                        .undo
                        .pop_back()
                        .ok_or_else(|| invalid("No Director edit to undo"))?;
                    d.redo.push(d.sequence.replace(previous).unwrap());
                } else {
                    let next = d
                        .redo
                        .pop()
                        .ok_or_else(|| invalid("No Director edit to redo"))?;
                    d.undo.push_back(d.sequence.replace(next).unwrap());
                }
                d.play = None;
                d.changed();
                None
            }
            Op::Load { path } => {
                sequence_path(path)?;
                saved = Some(path.clone());
                reset = true;
                Some(self.read(path)?)
            }
            Op::Save { path } => {
                sequence_path(path)?;
                let bytes = document_bytes(self.director.sequence()?)?;
                data = json!({"path":self.write(path,&bytes)?,"bytes":bytes.len()});
                self.director.saved = Some(path.clone());
                None
            }
            Op::Capture {
                frame,
                path,
                width,
                height,
            } => {
                if !path.ends_with(".png") {
                    return Err(invalid("Use a .png capture path"));
                }
                self.validate_capture(path, *width, *height)?;
                let sample = self.film_sample(*frame)?;
                let mut view = crate::network::presentation::empty(
                    self.engine.scene.camera.clone(),
                    self.engine.scene.light.clone(),
                );
                self.film_frame(&mut view, *frame);
                self.capture_device()?.begin_film_frame();
                let mut reply = self.capture_frame(&view, path, *width, *height)?;
                reply.data["director"] = sample;
                return Ok(reply);
            }
            Op::Export {
                path,
                width,
                height,
                start,
                end,
            } => {
                let frames = self.director.sequence()?.frames;
                data = self.export_film(
                    path,
                    *width,
                    *height,
                    start.unwrap_or(0)..end.unwrap_or(frames),
                )?;
                None
            }
        };
        if let Some(next) = next {
            if serde_json::to_vec(&next).map_err(io_error)?.len() > 1024 * 1024 {
                return Err(invalid("Director sequence exceeds 1 MiB"));
            }
            next.validate(&self.engine.surface_light())?;
            self.check_shots(&next, 0..next.frames)?;
            let d = &mut self.director;
            d.frame = d.cursor();
            if let Some(previous) = d.sequence.replace(next) {
                if d.undo.len() >= 32 {
                    d.undo.pop_front();
                }
                d.undo.push_back(previous);
            }
            d.redo.clear();
            d.play = None;
            d.changed();
            if reset {
                d.frame = 0;
                d.preview = false;
            }
            d.saved = saved;
        }
        if !matches!(
            op,
            Op::Compose { .. } | Op::Sample { .. } | Op::Inspect | Op::Export { .. }
        ) {
            self.session_revision = self.session_revision.wrapping_add(1);
        }
        let d = &self.director;
        data["director_revision"] = json!(d.revision);
        data["open"] = json!(d.open);
        data["cursor"] = json!(d.cursor());
        data["preview"] = json!(self.film_preview());
        data["playing"] = json!(d.play.is_some());
        Ok(Reply { data, png: None })
    }

    fn export_film(
        &mut self,
        path: &str,
        width: u32,
        height: u32,
        range: std::ops::Range<u32>,
    ) -> Result<Value> {
        self.validate_capture(path, width, height)?;
        let s = self.director.sequence()?;
        if range.is_empty() || range.end > s.frames {
            return Err(invalid(
                "Export needs a nonempty frame range inside the sequence",
            ));
        }
        self.check_shots(s, range.clone())?;
        let fps = s.fps;
        let mp4 = path.ends_with(".mp4");
        if !mp4 && Path::new(path).extension().is_some() {
            return Err(invalid(
                "Use .mp4 or a new extensionless directory for a PNG sequence",
            ));
        }
        if mp4 && (!width.is_multiple_of(2) || !height.is_multiple_of(2)) {
            return Err(invalid("H.264 export requires even dimensions"));
        }
        let dest = self.resolve(path)?;
        if dest.exists() {
            return Err(invalid(
                "Choose a new output path. Director preserves existing exports",
            ));
        }
        let parent = dest
            .parent()
            .ok_or_else(|| invalid("Invalid export directory"))?;
        std::fs::create_dir_all(parent).map_err(io_error)?;
        self.resolve(path)?;
        let mut metadata = json!({"path":path,"width":width,"height":height,"fps":fps,"start":range.start,"end":range.end,
            "frames":range.len(),"animate_wind":s.animate_wind,"planet_surface":self.engine.planet_active(),"world_tick":self.engine.simulation.tick,"scene":self.scene_path,
            "scene_revision":self.engine.revision,"build":env!("IGNIS_BUILD_ID"),"format":if mp4{"h264"}else{"png"}});
        let mut view = crate::network::presentation::empty(
            self.engine.scene.camera.clone(),
            self.engine.scene.light.clone(),
        );
        let mut render = |index| -> Result<Vec<u8>> {
            self.film_frame(&mut view, index);
            let renderer = self.capture_device()?;
            renderer.begin_film_frame();
            renderer.capture(&view, width, height).map_err(|e| Error {
                code: "capture_failed",
                message: format!("Director frame {index}: {e}"),
            })
        };
        if mp4 {
            let tmp = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
            let mut log = tempfile::tempfile().map_err(io_error)?;
            let mut child = Process::new(encoder())
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-nostdin",
                    "-f",
                    "image2pipe",
                    "-framerate",
                    &fps.to_string(),
                    "-c:v",
                    "png",
                    "-i",
                    "pipe:0",
                    "-an",
                    "-c:v",
                    "libx264",
                    "-crf",
                    "17",
                    "-pix_fmt",
                    "yuv420p",
                    "-movflags",
                    "+faststart",
                    "-f",
                    "mp4",
                    "-y",
                ])
                .arg(tmp.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(log.try_clone().map_err(io_error)?)
                .spawn()
                .map_err(|e| {
                    io_error(format!(
                        "Set IGNIS_FFMPEG to FFmpeg with libx264 or export PNGs: {e}"
                    ))
                })?;
            let result = (|| -> Result<()> {
                let mut pipe = child.stdin.take().unwrap();
                for index in range {
                    pipe.write_all(&render(index)?).map_err(io_error)?;
                }
                Ok(())
            })();
            let status = child.wait().map_err(io_error)?;
            if !status.success() {
                use std::io::Seek;
                log.rewind().map_err(io_error)?;
                let mut message = String::new();
                log.take(2048)
                    .read_to_string(&mut message)
                    .map_err(io_error)?;
                if !message.is_empty() {
                    return Err(io_error(message));
                }
            }
            result?;
            if !status.success() {
                return Err(io_error(format!("FFmpeg exited with {status}")));
            }
            tmp.as_file().sync_all().map_err(io_error)?;
            metadata["bytes"] = json!(tmp.as_file().metadata().map_err(io_error)?.len());
            tmp.persist_noclobber(dest).map_err(io_error)?;
        } else {
            let tmp = tempfile::tempdir_in(parent).map_err(io_error)?;
            for index in range {
                std::fs::write(tmp.path().join(format!("{index:06}.png")), render(index)?)
                    .map_err(io_error)?;
            }
            let manifest = json!({"export":metadata,"sequence":self.director.sequence()?});
            std::fs::write(tmp.path().join("manifest.json"), document_bytes(&manifest)?)
                .map_err(io_error)?;
            std::fs::rename(tmp.path(), dest).map_err(io_error)?;
        }
        Ok(metadata)
    }
}
