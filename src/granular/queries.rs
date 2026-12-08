//! Persistent workers for independent convex queries. Constraint solving stays serial.
use super::solver::Contact;
use anyhow::{Result, anyhow};
use glam::{Quat, Vec3};
use rapier3d::{
    na,
    parry::{query, shape::SharedShape},
};
use std::{
    ops::Range,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

#[derive(Default)]
struct Input {
    pairs: Vec<(usize, usize)>,
    origins: Vec<(Vec3, Quat)>,
    poses: Vec<na::Isometry3<f32>>,
    templates: Vec<u16>,
    margin: f32,
}

struct Job {
    input: Arc<Input>,
    range: Range<usize>,
    output: Vec<Contact>,
}

type Reply = (usize, Vec<Contact>, Result<()>);

pub(super) struct Pool {
    shapes: Arc<Vec<SharedShape>>,
    senders: Vec<mpsc::Sender<Job>>,
    threads: Vec<JoinHandle<()>>,
    receiver: mpsc::Receiver<Reply>,
    input: Input,
    outputs: Vec<Vec<Contact>>,
}

fn collect(
    input: &Input,
    shapes: &[SharedShape],
    range: Range<usize>,
    out: &mut Vec<Contact>,
) -> Result<()> {
    out.clear();
    for &(a, b) in &input.pairs[range] {
        if let Some(c) = query::contact(
            &input.poses[a],
            shapes[input.templates[a] as usize].as_ref(),
            &input.poses[b],
            shapes[input.templates[b] as usize].as_ref(),
            input.margin,
        )
        .map_err(|_| anyhow!("Unsupported stone contact"))?
        {
            let (ap, aq) = input.origins[a];
            let (bp, bq) = input.origins[b];
            let pa = Vec3::from(<[f32; 3]>::from(c.point1));
            let pb = Vec3::from(<[f32; 3]>::from(c.point2));
            out.push(Contact {
                a,
                b,
                local_a: aq.conjugate() * (pa - ap),
                local_b: bq.conjugate() * (pb - bp),
                normal: -Vec3::from(<[f32; 3]>::from(*c.normal1)),
            });
        }
    }
    Ok(())
}

impl Pool {
    pub(super) fn worker_limit(&self) -> usize {
        self.senders.len()
    }
    pub(super) fn shape(&self, template: u16) -> &SharedShape {
        &self.shapes[template as usize]
    }
    pub(super) fn new(shapes: Vec<SharedShape>) -> Result<Self> {
        let shapes = Arc::new(shapes);
        let count = thread::available_parallelism().map_or(1, |n| usize::from(n).min(4));
        let (result_tx, receiver) = mpsc::channel();
        let mut pool = Self {
            shapes: shapes.clone(),
            senders: vec![],
            threads: vec![],
            receiver,
            input: Input::default(),
            outputs: (0..count).map(|_| Vec::new()).collect(),
        };
        for index in 0..count {
            let (tx, rx) = mpsc::channel::<Job>();
            let shapes = shapes.clone();
            let result_tx = result_tx.clone();
            let handle = thread::Builder::new()
                .name(format!("stone-contact-{index}"))
                .spawn(move || {
                    while let Ok(mut job) = rx.recv() {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            collect(&job.input, &shapes, job.range.clone(), &mut job.output)
                        }))
                        .unwrap_or_else(|_| Err(anyhow!("Stone contact worker panicked")));
                        // Release shared input before acknowledging completion so the
                        // caller can reclaim and reuse its buffers without copying.
                        drop(job.input);
                        if result_tx.send((index, job.output, result)).is_err() {
                            break;
                        }
                    }
                })?;
            pool.senders.push(tx);
            pool.threads.push(handle);
        }
        Ok(pool)
    }

    pub(super) fn run(
        &mut self,
        pairs: &[(usize, usize)],
        origins: &[(Vec3, Quat)],
        templates: &[u16],
        margin: f32,
        requested_workers: usize,
        output: &mut Vec<Contact>,
    ) -> Result<usize> {
        self.input.pairs.clear();
        self.input.pairs.extend_from_slice(pairs);
        self.input.origins.clear();
        self.input.origins.extend_from_slice(origins);
        self.input.templates.clear();
        self.input.templates.extend_from_slice(templates);
        self.input.poses.clear();
        self.input
            .poses
            .extend(origins.iter().map(|&(p, q)| super::solver::isometry(p, q)));
        self.input.margin = margin;
        let workers = if pairs.len() < 512 {
            1
        } else {
            requested_workers.clamp(1, self.senders.len())
        };
        output.clear();
        if workers == 1 {
            collect(&self.input, &self.shapes, 0..pairs.len(), output)?;
            return Ok(1);
        }
        let input = Arc::new(std::mem::take(&mut self.input));
        let chunk = pairs.len().div_ceil(workers);
        for index in 0..workers {
            self.senders[index]
                .send(Job {
                    input: input.clone(),
                    range: index * chunk..((index + 1) * chunk).min(pairs.len()),
                    output: std::mem::take(&mut self.outputs[index]),
                })
                .map_err(|_| anyhow!("Stone contact worker unavailable"))?;
        }
        let mut failure = None;
        for _ in 0..workers {
            let (index, contacts, result) = self
                .receiver
                .recv()
                .map_err(|_| anyhow!("Stone contact workers disconnected"))?;
            self.outputs[index] = contacts;
            if let Err(e) = result {
                failure = Some(e);
            }
        }
        self.input =
            Arc::try_unwrap(input).map_err(|_| anyhow!("Stone query batch still borrowed"))?;
        if let Some(error) = failure {
            return Err(error);
        }
        // Worker completion order never changes author/constraint order.
        for contacts in self.outputs.iter().take(workers) {
            output.extend_from_slice(contacts);
        }
        Ok(workers)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.senders.clear();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
