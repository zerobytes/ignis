//! Opt-in pass-boundary measurements for headless diagnostics.
use anyhow::Result;

/// Timestamp queries: two per timed pass.
const QUERIES: u32 = 256;

pub(crate) struct Timing {
    pub capture_draw_cpu_ms: Option<f64>,
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    labels: Vec<&'static str>,
}
impl Timing {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            capture_draw_cpu_ms: None,
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("diagnostic render timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: QUERIES,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render timestamp resolve"),
                size: QUERIES as u64 * 8,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("render timestamp readback"),
                size: QUERIES as u64 * 8,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            labels: Vec::with_capacity(64),
        }
    }
    pub fn reset(&mut self) {
        self.labels.clear();
    }
    pub fn pass(&mut self, label: &'static str) -> wgpu::RenderPassTimestampWrites<'_> {
        let index = (self.labels.len() * 2) as u32;
        assert!(index < QUERIES, "more timed passes than timestamp queries");
        self.labels.push(label);
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: Some(index + 1),
        }
    }
    pub fn compute(&mut self, label: &'static str) -> wgpu::ComputePassTimestampWrites<'_> {
        let t = self.pass(label);
        wgpu::ComputePassTimestampWrites {
            query_set: t.query_set,
            beginning_of_pass_write_index: t.beginning_of_pass_write_index,
            end_of_pass_write_index: t.end_of_pass_write_index,
        }
    }
    pub fn resolve(&self, encoder: &mut wgpu::CommandEncoder) {
        let count = (self.labels.len() * 2) as u32;
        if count > 0 {
            encoder.resolve_query_set(&self.queries, 0..count, &self.resolve, 0);
            encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.readback, 0, count as u64 * 8);
        }
    }
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<serde_json::Value> {
        let measured = self.read_passes(device, queue)?;
        let sum: f64 = measured.iter().map(|(_, ms)| ms).sum();
        let passes: Vec<_> = measured
            .iter()
            .map(|(label, ms)| serde_json::json!({"pass":label,"ms":ms}))
            .collect();
        Ok(
            serde_json::json!({"passes":passes,"sum_ms":sum,"timestamp_period_ns":queue.get_timestamp_period(),
            "capture_draw_cpu_ms":self.capture_draw_cpu_ms}),
        )
    }
    /// Milliseconds of each timed pass of the last draw, in encoding order.
    pub fn read_passes(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<(&'static str, f64)>> {
        if self.labels.is_empty() {
            return Ok(Vec::new());
        }
        // Fence pass completion before resolving Metal stage-boundary counters.
        // Resolving in the same submission can observe a preceding sample.
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        let mut encoder = device.create_command_encoder(&Default::default());
        self.resolve(&mut encoder);
        queue.submit([encoder.finish()]);
        let bytes = (self.labels.len() * 16) as u64;
        let slice = self.readback.slice(0..bytes);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })?;
        rx.recv_timeout(std::time::Duration::from_secs(30))??;
        let mapped = slice.get_mapped_range();
        let values: Vec<u64> = mapped
            .chunks_exact(8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let period = queue.get_timestamp_period() as f64;
        // Passes of one submission run in order, but a GPU may start the
        // next pass (or sample its start) before the previous one ends: on
        // Apple GPUs every start sample can land near the frame's start. Each
        // pass is charged only from the later of its start and the previous
        // pass's end, so the times add up to the frame's GPU time.
        let mut previous_end = 0u64;
        let passes = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let (begin, end) = (values[2 * i], values[2 * i + 1]);
                let start = if i == 0 { begin } else { begin.max(previous_end) };
                previous_end = previous_end.max(end);
                (*label, end.saturating_sub(start) as f64 * period / 1e6)
            })
            .collect();
        drop(mapped);
        self.readback.unmap();
        Ok(passes)
    }
}
