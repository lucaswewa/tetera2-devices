//! The simulated camera: a 16-bit monochrome sensor looking at a fixed field of beads.
//!
//! A frame is the field's light over the exposure, in electrons, with shot and read noise, times
//! the gain, plus an offset. The noise comes from the `seed`: the n-th frame snapped after the
//! seed is set is the same on every run, and the noise of each pixel depends only on the seed, the
//! frame's number and where the pixel is on the sensor, so a region of interest is the same
//! pixels as that part of the full frame. The arithmetic is IEEE's basic operations only, which
//! give the same results on every machine.

use std::sync::Mutex;
use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use teta_wot::ValidationError;
use teta_wot::blob::Png;
use teta_wot::prelude::*;

use crate::png;

/// The size and depth of a sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Sensor {
    /// Its width, in pixels.
    pub width: u32,
    /// Its height, in pixels.
    pub height: u32,
    /// The bits of each pixel.
    pub bits: u32,
}

/// The simulated camera's sensor.
pub const SENSOR: Sensor = Sensor {
    width: 640,
    height: 480,
    bits: 16,
};

/// A region of interest: the part of the sensor read out, in pixels from its top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Roi {
    /// The left edge.
    pub x: u32,
    /// The top edge.
    pub y: u32,
    /// The width, at least 1.
    pub width: u32,
    /// The height, at least 1.
    pub height: u32,
}

/// The whole sensor.
pub const FULL_FRAME: Roi = Roi {
    x: 0,
    y: 0,
    width: SENSOR.width,
    height: SENSOR.height,
};

impl Roi {
    /// Why the region isn't on the sensor, if it isn't.
    pub fn off_sensor(&self) -> Option<String> {
        let fits = |start: u32, length: u32, size: u32| {
            length >= 1 && start.checked_add(length).is_some_and(|end| end <= size)
        };
        let on = fits(self.x, self.width, SENSOR.width) && fits(self.y, self.height, SENSOR.height);
        (!on).then(|| {
            format!(
                "the region {}×{} at ({}, {}) isn't on the {}×{} sensor, or is empty",
                self.width, self.height, self.x, self.y, SENSOR.width, SENSOR.height
            )
        })
    }
}

/// A camera, simulated: exposure, gain, a region of interest and seeded noise.
#[derive(Thing)]
pub struct Camera {
    /// The sensor's size, and the bits of each pixel.
    #[property(readonly, default = SENSOR)]
    sensor: Prop<Sensor>,
    /// The exposure time, in milliseconds.
    #[property(default = 10.0, gt = 0, le = 10_000, unit = "ms")]
    exposure: Prop<f64>,
    /// The gain, in counts an electron.
    #[property(default = 1.0, ge = 1, le = 16)]
    gain: Prop<f64>,
    /// The frames snapped since the seed was set. The next frame's noise is the same as on any
    /// other run with this seed and this number.
    #[property(readonly, default = 0)]
    frames: Prop<u64>,
    #[thing(init = Mutex::new(FULL_FRAME))]
    roi: Mutex<Roi>,
    /// Held while a frame takes its number, so a new seed starts the count again.
    #[thing(init = Mutex::new(1))]
    seed: Mutex<u32>,
}

#[thing_impl]
impl Camera {
    /// The region of interest: the part of the sensor that `snap` reads out.
    #[property(default = FULL_FRAME)]
    async fn roi(&self) -> Roi {
        *lock(&self.roi)
    }

    #[setter(roi)]
    async fn set_roi(&self, value: Roi) -> Result<(), PropertyError> {
        if let Some(problem) = value.off_sensor() {
            let input = serde_json::to_value(value).map_err(PropertyError::failed)?;
            return Err(ValidationError::value_error(vec!["body".into()], &problem, input).into());
        }
        *lock(&self.roi) = value;
        Ok(())
    }

    /// The seed of the frames' noise. Setting it, even to the same value, starts the frames
    /// again from the first.
    #[property(default = 1)]
    async fn seed(&self) -> u32 {
        *lock(&self.seed)
    }

    #[setter(seed)]
    async fn set_seed(&self, value: u32) -> Result<(), PropertyError> {
        let mut seed = lock(&self.seed);
        *seed = value;
        self.frames.set(0)
    }

    /// Snap a frame: expose for `exposure`, then read out the region of interest, as a 16-bit
    /// greyscale PNG.
    #[action(global_lock = false)]
    async fn snap(&self) -> Result<Blob<Png>, ActionError> {
        let (exposure, gain, roi) = (self.exposure.get(), self.gain.get(), *lock(&self.roi));
        cancellable_sleep(Duration::from_secs_f64(exposure / 1000.0)).await?;
        let (seed, frame) = {
            let seed = lock(&self.seed);
            let frame = self.frames.get();
            self.frames.set(frame + 1)?;
            (*seed, frame)
        };
        let shot = Shot {
            exposure,
            gain,
            roi,
            seed,
            frame,
        };
        let png =
            tokio::task::spawn_blocking(move || png::gray16(roi.width, roi.height, &render(&shot)))
                .await?;
        Ok(Blob::from_bytes(png))
    }
}

/// Locks a mutex, through a panic in another holder: what it guards is a plain value.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Everything a frame depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    /// The exposure, in milliseconds.
    pub exposure: f64,
    /// The gain, in counts an electron.
    pub gain: f64,
    /// The part of the sensor read out.
    pub roi: Roi,
    /// The noise's seed.
    pub seed: u32,
    /// The frame's number since the seed was set.
    pub frame: u64,
}

/// What a dark pixel reads, in counts.
const OFFSET: f64 = 100.0;
/// The read noise, in electrons.
const READ_NOISE: f64 = 3.0;
/// The beads' grid, in pixels.
const PITCH: u32 = 32;
/// The beads' radius, in pixels.
const RADIUS: f64 = 5.0;

/// The frame's pixels, row by row from the region's top left.
pub fn render(shot: &Shot) -> Vec<u16> {
    let Roi {
        x,
        y,
        width,
        height,
    } = shot.roi;
    let mut pixels = Vec::with_capacity(width as usize * height as usize);
    for row in y..y + height {
        for column in x..x + width {
            let electrons = flux(column, row) * shot.exposure;
            let place = u64::from(row) * u64::from(SENSOR.width) + u64::from(column);
            let mut noise = SplitMix64(key(&[u64::from(shot.seed), shot.frame, place]));
            // Shot noise and read noise, as one normal: their variances add.
            let sigma = (electrons + READ_NOISE * READ_NOISE).sqrt();
            let counts = OFFSET + shot.gain * (electrons + sigma * noise.normal());
            pixels.push(counts.round().clamp(0.0, f64::from(u16::MAX)) as u16);
        }
    }
    pixels
}

/// The light on a pixel, in electrons a millisecond: a gradient from left to right, so a region
/// shows where it is, and a grid of beads of ten brightnesses.
pub fn flux(column: u32, row: u32) -> f64 {
    let background = 2.0 + 2.0 * f64::from(column) / f64::from(SENSOR.width);
    let centre = f64::from(PITCH / 2);
    let dx = f64::from(column % PITCH) - centre;
    let dy = f64::from(row % PITCH) - centre;
    let r2 = (dx * dx + dy * dy) / (RADIUS * RADIUS);
    if r2 >= 1.0 {
        return background;
    }
    let brightness = 20.0 + 4.0 * f64::from((column / PITCH * 7 + row / PITCH * 13) % 10);
    let falloff = 1.0 - r2;
    background + brightness * falloff * falloff
}

/// SplitMix64's increment.
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// SplitMix64's finaliser: a bijection that scatters its input's bits.
fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// One number from several, each part changing every bit of it.
fn key(parts: &[u64]) -> u64 {
    parts
        .iter()
        .fold(0, |key, &part| mix(key ^ mix(part.wrapping_add(GAMMA))))
}

/// SplitMix64: a small generator, the same sequence for one seed on every run.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GAMMA);
        mix(self.0)
    }

    /// Uniform in [0, 1), from the top 53 bits.
    fn uniform(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Nearly a standard normal: twelve uniforms less six. It needs no logarithm or cosine, whose
    /// last bits differ between maths libraries.
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.uniform()).sum::<f64>() - 6.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::png::read;
    use tokio::time::Instant;

    fn shot(seed: u32, frame: u64, roi: Roi) -> Shot {
        Shot {
            exposure: 10.0,
            gain: 1.0,
            roi,
            seed,
            frame,
        }
    }

    async fn snapped(camera: &Camera) -> (u32, u32, Vec<u16>) {
        let blob = camera.snap().await.unwrap();
        assert_eq!(blob.media_type(), "image/png");
        read::gray16(&blob.bytes().await.unwrap())
    }

    #[test]
    fn frames_are_identical_for_one_seed_and_differ_for_another() {
        let first = render(&shot(7, 0, FULL_FRAME));
        assert_eq!(first.len(), 640 * 480);
        assert_eq!(render(&shot(7, 0, FULL_FRAME)), first);
        assert_ne!(render(&shot(7, 1, FULL_FRAME)), first, "the next frame");
        assert_ne!(render(&shot(8, 0, FULL_FRAME)), first, "another seed");
    }

    #[test]
    fn a_frame_is_the_same_pixels_on_every_machine() {
        // Four pixels of seed 1's first frame, at the edge of the first bead, where the model
        // gives 213, 248, 261 and 248 counts before noise: the pattern and the noise, pinned. A
        // change here changes every frame a test has recorded.
        let corner = Roi {
            x: 14,
            y: 14,
            width: 4,
            height: 1,
        };
        assert_eq!(render(&shot(1, 0, corner)), [228, 259, 256, 246]);
    }

    #[test]
    fn a_region_is_that_part_of_the_full_frame() {
        let full = render(&shot(3, 5, FULL_FRAME));
        let roi = Roi {
            x: 100,
            y: 60,
            width: 50,
            height: 40,
        };
        let part = render(&shot(3, 5, roi));
        let cropped: Vec<u16> = (60..100)
            .flat_map(|row| full[row * 640 + 100..row * 640 + 150].iter().copied())
            .collect();
        assert_eq!(part, cropped);
    }

    #[test]
    fn a_bead_is_brighter_than_the_background_and_exposure_and_gain_scale_it() {
        let bead = Roi {
            x: 16,
            y: 16,
            width: 1,
            height: 1,
        };
        let between = Roi { x: 0, y: 0, ..bead };
        let counts = |exposure: f64, gain: f64, roi: Roi| {
            let shot = Shot {
                exposure,
                gain,
                ..shot(1, 0, roi)
            };
            f64::from(render(&shot)[0]) - OFFSET
        };
        // 22 e-/ms for 10 ms at the bead, 2 e-/ms at the edge: noise is a few per cent of that.
        let bright = counts(10.0, 1.0, bead);
        assert!((200.0..240.0).contains(&bright), "{bright}");
        assert!(counts(10.0, 1.0, between) < 40.0);
        assert!((400.0..480.0).contains(&counts(20.0, 1.0, bead)));
        assert!((800.0..960.0).contains(&counts(10.0, 4.0, bead)));
        assert_eq!(
            counts(10_000.0, 16.0, bead),
            f64::from(u16::MAX) - OFFSET,
            "saturated"
        );
    }

    #[test]
    fn a_region_off_the_sensor_is_refused() {
        assert_eq!(FULL_FRAME.off_sensor(), None);
        for roi in [
            Roi {
                width: 0,
                ..FULL_FRAME
            },
            Roi { x: 1, ..FULL_FRAME },
            Roi {
                y: 480,
                height: 1,
                ..FULL_FRAME
            },
            Roi {
                x: u32::MAX,
                width: 2,
                ..FULL_FRAME
            },
        ] {
            assert!(roi.off_sensor().is_some(), "{roi:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn snap_exposes_then_reads_out_the_region_numbering_its_frames() {
        let camera = Camera::default();
        let roi = Roi {
            x: 10,
            y: 20,
            width: 30,
            height: 40,
        };
        camera.set_roi(roi).await.unwrap();
        camera.exposure.set(250.0).unwrap();
        let started = Instant::now();
        let (width, height, first) = snapped(&camera).await;
        assert_eq!(started.elapsed(), Duration::from_millis(250));
        assert_eq!((width, height), (30, 40));
        assert_eq!(camera.frames.get(), 1);
        let shot = Shot {
            exposure: 250.0,
            ..shot(1, 0, roi)
        };
        assert_eq!(first, render(&shot));

        let (_, _, second) = snapped(&camera).await;
        assert_ne!(second, first);
        // The same seed again starts again from the first frame.
        camera.set_seed(1).await.unwrap();
        assert_eq!(camera.frames.get(), 0);
        assert_eq!(snapped(&camera).await.2, first);
    }

    #[tokio::test]
    async fn a_region_off_the_sensor_is_refused_and_the_region_stays() {
        let camera = Camera::default();
        let refused = camera
            .set_roi(Roi {
                x: 600,
                width: 100,
                ..FULL_FRAME
            })
            .await
            .unwrap_err();
        assert!(matches!(refused, PropertyError::Invalid(_)), "{refused}");
        assert_eq!(camera.roi().await, FULL_FRAME);
    }
}
