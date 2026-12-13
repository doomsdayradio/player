use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::sync::Arc;

pub const FFT_SIZE: usize = 2048;
pub const BANDS: usize = 48;

pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    window: [f32; FFT_SIZE],
    band_ranges: [(usize, usize); BANDS],
    sample_rate: Option<u32>,
    targets: [f32; BANDS],
    pub levels: [f32; BANDS],
}

impl Spectrum {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            buffer: vec![Complex::default(); FFT_SIZE],
            scratch,
            window: std::array::from_fn(|index| {
                0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / FFT_SIZE as f32).cos()
            }),
            band_ranges: [(0, 0); BANDS],
            sample_rate: None,
            targets: [0.0; BANDS],
            levels: [0.0; BANDS],
        }
    }

    pub fn analyze(&mut self, samples: &[f32], sample_rate: u32) {
        if samples.len() != FFT_SIZE || sample_rate == 0 {
            self.targets.fill(0.0);
        } else {
            if self.sample_rate != Some(sample_rate) {
                self.band_ranges = Self::band_ranges(sample_rate);
                self.sample_rate = Some(sample_rate);
            }
            for ((value, sample), window) in self.buffer.iter_mut().zip(samples).zip(&self.window) {
                *value = Complex::new(sample * window, 0.0);
            }
            self.fft
                .process_with_scratch(&mut self.buffer, &mut self.scratch);
            for ((start, end), target) in self.band_ranges.iter().zip(&mut self.targets) {
                let magnitude = self.buffer[*start..*end]
                    .iter()
                    .map(|value| value.norm_sqr())
                    .fold(0.0_f32, f32::max)
                    .sqrt()
                    * 4.0
                    / FFT_SIZE as f32;
                let decibels = 20.0 * magnitude.max(1e-6).log10();
                *target = ((decibels + 60.0) / 60.0).clamp(0.0, 1.0);
            }
        }
    }

    pub fn advance(&mut self, audible: bool, elapsed: f32) {
        let attack = 1.0 - (-24.0 * elapsed).exp();
        let release = 1.0 - (-6.0 * elapsed).exp();
        for (level, target) in self.levels.iter_mut().zip(self.targets) {
            let target = if audible { target } else { 0.0 };
            let blend = if target > *level { attack } else { release };
            *level += (target - *level) * blend;
        }
    }

    fn band_ranges(sample_rate: u32) -> [(usize, usize); BANDS] {
        let upper = 16_000.0_f32.min(sample_rate as f32 / 2.0);
        std::array::from_fn(|band| {
            let lower_hz = 40.0 * (upper / 40.0).powf(band as f32 / BANDS as f32);
            let upper_hz = 40.0 * (upper / 40.0).powf((band + 1) as f32 / BANDS as f32);
            let start = ((lower_hz * FFT_SIZE as f32 / sample_rate as f32) as usize).max(1);
            let end = ((upper_hz * FFT_SIZE as f32 / sample_rate as f32).ceil() as usize)
                .max(start + 1)
                .min(FFT_SIZE / 2);
            (start, end)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_has_no_spectrum() {
        let mut spectrum = Spectrum::new();
        spectrum.analyze(&[0.0; FFT_SIZE], 44_100);
        spectrum.advance(true, 1.0);
        assert!(spectrum.levels.iter().all(|level| *level == 0.0));
    }

    #[test]
    fn locates_a_one_kilohertz_tone() {
        let samples: Vec<_> = (0..FFT_SIZE)
            .map(|index| (std::f32::consts::TAU * 1_000.0 * index as f32 / 44_100.0).sin() * 0.5)
            .collect();
        let mut spectrum = Spectrum::new();
        spectrum.analyze(&samples, 44_100);
        spectrum.advance(true, 1.0);
        let strongest = spectrum
            .levels
            .iter()
            .enumerate()
            .max_by(|left, right| left.1.total_cmp(right.1))
            .unwrap()
            .0;
        let expected =
            ((1_000.0_f32 / 40.0).ln() / (16_000.0_f32 / 40.0).ln() * BANDS as f32) as usize;
        assert!(strongest.abs_diff(expected) <= 1);
        assert!(spectrum.levels[strongest] > 0.8);
    }

    #[test]
    fn mute_decays_to_silence() {
        let mut spectrum = Spectrum::new();
        spectrum.levels.fill(1.0);
        spectrum.advance(false, 2.0);
        assert!(spectrum.levels.iter().all(|level| *level < 0.001));
    }

    #[test]
    fn cached_analysis_preserves_animation_and_recovers_after_mute() {
        let samples: Vec<_> = (0..FFT_SIZE)
            .map(|index| (std::f32::consts::TAU * 1_000.0 * index as f32 / 44_100.0).sin())
            .collect();
        let mut spectrum = Spectrum::new();
        let mut reference = Spectrum::new();
        spectrum.analyze(&samples, 44_100);
        for audible in [true, true, false, false, true] {
            reference.analyze(&samples, 44_100);
            reference.advance(audible, 0.033);
            spectrum.advance(audible, 0.033);
            assert_eq!(spectrum.levels, reference.levels);
        }
        assert!(spectrum.levels.iter().any(|level| *level > 0.5));
    }

    #[test]
    fn new_sample_rates_refresh_cached_band_ranges() {
        let mut reused = Spectrum::new();
        for sample_rate in [44_100, 48_000, 22_050] {
            let samples: Vec<_> = (0..FFT_SIZE)
                .map(|index| {
                    (std::f32::consts::TAU * 1_000.0 * index as f32 / sample_rate as f32).sin()
                })
                .collect();
            let mut fresh = Spectrum::new();
            fresh.analyze(&samples, sample_rate);
            reused.analyze(&samples, sample_rate);
            assert_eq!(reused.targets, fresh.targets);
        }
    }
}
