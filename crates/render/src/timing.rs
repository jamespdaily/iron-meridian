//! How long the GPU spends on each pass, measured with timestamp queries.

use anyhow::Result;
use ash::vk;

/// Passes a frame can time; later ones go unmeasured.
const MAX_PASSES: u32 = 32;

/// One frame in flight's queries.
pub struct Timer {
    /// `None` when the queue cannot write timestamps.
    pool: Option<vk::QueryPool>,
    names: Vec<&'static str>,
}

/// One pass and its milliseconds.
pub type PassTime = (&'static str, f32);

impl Timer {
    pub fn new(device: &ash::Device, supported: bool) -> Result<Timer> {
        let info = vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(MAX_PASSES * 2);
        // SAFETY: valid create info on a live device.
        let pool = supported.then(|| unsafe { device.create_query_pool(&info, None) }).transpose()?;
        Ok(Timer { pool, names: Vec::new() })
    }

    /// The times from this timer's last frame, which must have finished on the
    /// GPU. `period` is nanoseconds per tick. Passes sharing a name are summed.
    pub fn read(&self, device: &ash::Device, period: f32) -> Result<Vec<PassTime>> {
        let (Some(pool), false) = (self.pool, self.names.is_empty()) else { return Ok(Vec::new()) };
        let mut ticks = vec![0u64; self.names.len() * 2];
        // SAFETY: these queries were written by a submission that has completed.
        unsafe { device.get_query_pool_results(pool, 0, &mut ticks, vk::QueryResultFlags::TYPE_64)? };
        Ok(sum_by_name(&self.names, &ticks, period))
    }

    /// Starts a frame. Call outside any pass, before the first `begin`.
    pub fn reset(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        self.names.clear();
        if let Some(pool) = self.pool {
            // SAFETY: the command buffer is recording and the pool's last use has finished.
            unsafe { device.cmd_reset_query_pool(cmd, pool, 0, MAX_PASSES * 2) };
        }
    }

    pub fn begin(&mut self, device: &ash::Device, cmd: vk::CommandBuffer, name: &'static str) {
        if (self.names.len() as u32) < MAX_PASSES {
            self.names.push(name);
            self.stamp(device, cmd, self.names.len() as u32 * 2 - 2);
        }
    }

    /// Ends the pass `begin` started last.
    pub fn end(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        self.stamp(device, cmd, self.names.len() as u32 * 2 - 1);
    }

    fn stamp(&self, device: &ash::Device, cmd: vk::CommandBuffer, query: u32) {
        if let Some(pool) = self.pool {
            // SAFETY: the query was reset this frame and is written once.
            unsafe { device.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, pool, query) };
        }
    }

    pub fn destroy(self, device: &ash::Device) {
        if let Some(pool) = self.pool {
            // SAFETY: the caller guarantees the GPU is no longer using it.
            unsafe { device.destroy_query_pool(pool, None) };
        }
    }
}

fn sum_by_name(names: &[&'static str], ticks: &[u64], period: f32) -> Vec<PassTime> {
    let mut times: Vec<PassTime> = Vec::new();
    for (name, t) in names.iter().zip(ticks.chunks(2)) {
        let ms = t[1].saturating_sub(t[0]) as f32 * period / 1e6;
        match times.iter_mut().find(|(n, _)| n == name) {
            Some((_, total)) => *total += ms,
            None => times.push((name, ms)),
        }
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_with_one_name_add_up_in_order() {
        let times = sum_by_name(&["shadows", "bloom", "bloom"], &[0, 1000, 1000, 3000, 3000, 4000], 1000.0);
        assert_eq!(times, [("shadows", 1.0), ("bloom", 3.0)]);
    }
}
