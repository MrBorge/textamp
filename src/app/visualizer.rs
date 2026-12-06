use std::time::Instant;

use realfft::RealFftPlanner;
use realfft::num_complex::Complex32;

use crate::audio::output::{VIZ_SAMPLES, VizHandle};

/// number of frequency bars rendered
pub const BARS: usize = 48;

const MIN_HZ: f32 = 40.0;
const MAX_HZ: f32 = 14_000.0;
/// how quickly a bar rises toward a louder reading, per update
const ATTACK: f32 = 0.6;
/// how fast a falling bar accelerates downward, in level-units/sec²; this is what
/// gives it weight instead of just easing back down
const GRAVITY: f32 = 3.0;
/// how much of a bar's height comes from blending with its neighbors, so adjacent
/// columns move together rather than jittering independently
const SMOOTH: f32 = 0.25;
/// how fast the peak-hold marker falls, in level-units/sec, independent of the
/// bar it's tracking
const PEAK_DECAY: f32 = 0.5;

/// turns the raw samples `viz` is fed into `BARS` bar heights that rise quickly and
/// fall under gravity, plus a slower peak-hold marker for each one
pub struct Visualizer {
    viz: VizHandle,
    fft: std::sync::Arc<dyn realfft::RealToComplex<f32>>,
    window: [f32; VIZ_SAMPLES],
    input: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    /// `[start, end)` spectrum bins each bar is drawn from
    bands: [(usize, usize); BARS],
    last_update: Instant,
    velocities: [f32; BARS],
    pub bars: [f32; BARS],
    pub peaks: [f32; BARS],
}

impl Visualizer {
    pub fn new(viz: VizHandle, rate: u32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(VIZ_SAMPLES);
        let input = fft.make_input_vec();
        let spectrum = fft.make_output_vec();
        let scratch = fft.make_scratch_vec();

        let window = std::array::from_fn(|i| {
            let x = std::f32::consts::TAU * i as f32 / (VIZ_SAMPLES - 1) as f32;
            0.5 - 0.5 * x.cos()
        });

        let bin_hz = rate as f32 / VIZ_SAMPLES as f32;
        let max_bin = fft.complex_len() - 1;
        let edge = |i: usize| {
            let t = i as f32 / BARS as f32;
            let hz = MIN_HZ * (MAX_HZ / MIN_HZ).powf(t);
            ((hz / bin_hz) as usize).clamp(1, max_bin)
        };
        let bands = std::array::from_fn(|i| (edge(i), edge(i + 1).max(edge(i) + 1)));

        Self {
            viz,
            fft,
            window,
            input,
            spectrum,
            scratch,
            bands,
            last_update: Instant::now(),
            velocities: [0.0; BARS],
            bars: [0.0; BARS],
            peaks: [0.0; BARS],
        }
    }

    /// reads the latest audio samples and advances `bars` and `peaks` by one frame
    pub fn update(&mut self) {
        let samples = self.viz.lock().unwrap().snapshot();
        for (dst, (s, w)) in self.input.iter_mut().zip(samples.iter().zip(&self.window)) {
            *dst = s * w;
        }
        if self
            .fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)
            .is_err()
        {
            return;
        }

        let now = Instant::now();
        let dt = now
            .duration_since(self.last_update)
            .as_secs_f32()
            .clamp(0.0, 0.1);
        self.last_update = now;

        for (i, &(start, end)) in self.bands.iter().enumerate() {
            let peak = self.spectrum[start..end]
                .iter()
                .map(|c| c.norm())
                .fold(0.0f32, f32::max);
            // rough perceptual scaling, tuned by eye rather than measured
            let target = (peak.ln_1p() / 5.0).clamp(0.0, 1.0);

            if target >= self.bars[i] {
                // rising: quick attack, and don't carry leftover fall speed into
                // the next drop
                self.bars[i] += (target - self.bars[i]) * ATTACK;
                self.velocities[i] = 0.0;
            } else {
                // falling: accelerate under gravity rather than easing down, but
                // never fall past where the signal actually is right now
                self.velocities[i] -= GRAVITY * dt;
                self.bars[i] = (self.bars[i] + self.velocities[i] * dt).max(target);
                if self.bars[i] <= target {
                    self.velocities[i] = 0.0;
                }
            }
        }

        // blend each bar a little with its neighbors
        let before = self.bars;
        for i in 0..BARS {
            let l = before[i.saturating_sub(1)];
            let r = before[(i + 1).min(BARS - 1)];
            self.bars[i] = before[i] * (1.0 - SMOOTH) + (l + r) * 0.5 * SMOOTH;
        }

        // peak-hold: each bar's own recent high, falling back on its own schedule
        for i in 0..BARS {
            self.peaks[i] = if self.bars[i] >= self.peaks[i] {
                self.bars[i]
            } else {
                (self.peaks[i] - PEAK_DECAY * dt).max(self.bars[i])
            };
        }
    }
}
