//! The simulated stage: x, y and z, in micrometres, within fixed limits.
//!
//! A move glides in ticks of [`TICK`], every axis at the stage's `speed`, and updates `position`
//! at each tick, so clients watch it go. It takes the time a stage would, on tokio's clock:
//! tests pause that clock, and a move then takes no real time at all, the same way on every
//! run.
//!
//! A move ends where the stage is, as `cancelled`, when:
//!
//! - its invocation is cancelled (`DELETE /action_invocations/{id}`);
//! - `halt` is invoked;
//! - another move starts, which takes over from there.

use std::time::Duration;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use teta_wot::prelude::*;
use tokio::sync::watch;

/// How often a moving stage updates its position.
pub const TICK: Duration = Duration::from_millis(20);

/// Where the stage is, or where it is sent, in micrometres.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Position {
    /// Left to right.
    pub x: f64,
    /// Front to back.
    pub y: f64,
    /// Up and down: the focus.
    pub z: f64,
}

/// How far an axis goes, in micrometres, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Range {
    /// The lowest position.
    pub min: f64,
    /// The highest position.
    pub max: f64,
}

/// How far each axis goes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Limits {
    /// Left to right.
    pub x: Range,
    /// Front to back.
    pub y: Range,
    /// Up and down.
    pub z: Range,
}

/// A 100 × 75 mm stage with 10 mm of focus, centred on its home.
pub const LIMITS: Limits = Limits {
    x: Range {
        min: -50_000.0,
        max: 50_000.0,
    },
    y: Range {
        min: -37_500.0,
        max: 37_500.0,
    },
    z: Range {
        min: -5_000.0,
        max: 5_000.0,
    },
};

/// A motorised stage, simulated: x and y move the sample, z the focus.
#[derive(Thing)]
pub struct Stage {
    /// Where the stage is, in micrometres. It changes as the stage moves.
    #[property(readonly, default = Position::default())]
    position: Prop<Position>,
    /// Whether the stage is moving.
    #[property(readonly, default = false)]
    moving: Prop<bool>,
    /// How far each axis goes, in micrometres.
    #[property(readonly, default = LIMITS)]
    limits: Prop<Limits>,
    /// How fast each axis moves, in micrometres a second.
    #[property(default = 5_000.0, gt = 0, le = 100_000)]
    speed: Prop<f64>,
    /// The number of the latest move. A move ends when it changes: when `halt` is invoked, or
    /// another move starts.
    moves: watch::Sender<u64>,
}

#[thing_impl]
impl Stage {
    /// Move to a position, in micrometres.
    ///
    /// An axis left out stays where it is. A position past the limits is refused before the
    /// stage moves. The move ends where the stage is if it is cancelled or halted, or if
    /// another move starts.
    #[action(global_lock = false)]
    async fn move_to(
        &self,
        #[param(default)] x: Option<f64>,
        #[param(default)] y: Option<f64>,
        #[param(default)] z: Option<f64>,
    ) -> Result<Position, ActionError> {
        let here = self.position.get();
        let target = Position {
            x: x.unwrap_or(here.x),
            y: y.unwrap_or(here.y),
            z: z.unwrap_or(here.z),
        };
        self.travel(target).await
    }

    /// Move home, to 0 on every axis.
    #[action(global_lock = false)]
    async fn home(&self) -> Result<Position, ActionError> {
        self.travel(Position::default()).await
    }

    /// Stop where the stage is. The move in progress, if any, ends as cancelled.
    ///
    /// It is `halt`, not `stop`: teta-wot v0.2.0's `#[thing_impl]` can't make an action named
    /// `stop`, as its call to the method finds the Thing's lifecycle hook `stop` first.
    #[action(global_lock = false)]
    async fn halt(&self) -> Result<Position, ActionError> {
        self.moves.send_modify(|n| *n += 1);
        self.moving.set(false)?;
        Ok(self.position.get())
    }
}

impl Stage {
    /// Refuses a target past the limits, then moves there.
    async fn travel(&self, target: Position) -> Result<Position, ActionError> {
        refuse_past_limits(target, &LIMITS)?;
        let mine = {
            let mut number = 0;
            self.moves.send_modify(|n| {
                *n += 1;
                number = *n;
            });
            number
        };
        let mut moves = self.moves.subscribe();
        moves.mark_unchanged();
        self.moving.set(true)?;
        let result = self.glide(target, &mut moves).await;
        // A move that took over says when it stops; the stage is still moving until then.
        if *self.moves.borrow() == mine {
            self.moving.set(false)?;
        }
        result
    }

    /// Moves to `target` one tick at a time, until it is there or `moves` changes.
    async fn glide(
        &self,
        target: Position,
        moves: &mut watch::Receiver<u64>,
    ) -> Result<Position, ActionError> {
        let start = self.position.get();
        let ticks = ticks(start, target, self.speed.get());
        for tick in 1..=ticks {
            tokio::select! {
                slept = cancellable_sleep(TICK) => slept?,
                _ = moves.changed() => return Err(Cancelled.into()),
            }
            self.position
                .set(between(start, target, tick as f64 / ticks as f64))?;
        }
        self.position.set(target)?;
        Ok(target)
    }
}

/// How many ticks a move from `start` to `target` takes at `speed`, every axis at once.
pub fn ticks(start: Position, target: Position, speed: f64) -> u64 {
    let farthest = [target.x - start.x, target.y - start.y, target.z - start.z]
        .into_iter()
        .map(f64::abs)
        .fold(0.0, f64::max);
    (farthest / speed / TICK.as_secs_f64()).ceil() as u64
}

/// The position `fraction` of the way from `start` to `target`.
pub fn between(start: Position, target: Position, fraction: f64) -> Position {
    let along = |from: f64, to: f64| from + (to - from) * fraction;
    Position {
        x: along(start.x, target.x),
        y: along(start.y, target.y),
        z: along(start.z, target.z),
    }
}

/// Refuses a position that isn't a number on every axis, or is past an axis's limits.
pub fn refuse_past_limits(target: Position, limits: &Limits) -> Result<(), ActionError> {
    let axes = [
        ("x", target.x, limits.x),
        ("y", target.y, limits.y),
        ("z", target.z, limits.z),
    ];
    for (axis, value, range) in axes {
        if !(range.min..=range.max).contains(&value) {
            return Err(ActionError::handled(format!(
                "{axis} = {value} µm is past the stage's limits, {} to {} µm",
                range.min, range.max
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::time::Instant;

    fn at(x: f64, y: f64, z: f64) -> Position {
        Position { x, y, z }
    }

    #[test]
    fn a_move_takes_the_farthest_axis_time() {
        // 1 mm at 5 mm/s: 0.2 s, 10 ticks.
        assert_eq!(
            ticks(at(0.0, 0.0, 0.0), at(1000.0, -200.0, 50.0), 5000.0),
            10
        );
        assert_eq!(ticks(at(0.0, 0.0, 0.0), at(0.0, 0.0, 0.0), 5000.0), 0);
        assert_eq!(
            between(at(0.0, 10.0, 0.0), at(100.0, 0.0, 0.0), 0.25),
            at(25.0, 7.5, 0.0)
        );
    }

    #[test]
    fn the_limits_are_both_ends_included() {
        assert!(refuse_past_limits(at(50_000.0, -37_500.0, 5_000.0), &LIMITS).is_ok());
        let past = refuse_past_limits(at(0.0, 0.0, 5_000.5), &LIMITS).unwrap_err();
        assert!(past.is_handled());
        assert_eq!(
            past.to_string(),
            "z = 5000.5 µm is past the stage's limits, -5000 to 5000 µm"
        );
        assert!(refuse_past_limits(at(f64::NAN, 0.0, 0.0), &LIMITS).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_within_the_limits_takes_its_time_and_passes_on_the_way() {
        let stage = Stage::default();
        let target = at(1000.0, 0.0, -20.0);
        let mut seen = stage.position.subscribe();
        let watcher = tokio::spawn(async move {
            let mut path = Vec::new();
            while seen.changed().await.is_ok() {
                path.push(*seen.borrow_and_update());
                if path.last() == Some(&target) {
                    break;
                }
            }
            path
        });
        let started = Instant::now();
        let arrived = stage
            .move_to(Some(1000.0), None, Some(-20.0))
            .await
            .unwrap();
        assert_eq!(arrived, target);
        assert_eq!(stage.position.get(), target);
        assert!(!stage.moving.get());
        // 1 mm at 5 mm/s, on tokio's paused clock: ten ticks, each one seen.
        assert_eq!(started.elapsed(), Duration::from_millis(200));
        let path = watcher.await.unwrap();
        assert_eq!(path.len(), 10, "{path:?}");
        assert_eq!(path[0], at(100.0, 0.0, -2.0));
        assert!(path.windows(2).all(|w| w[0].x < w[1].x), "{path:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_past_the_limits_is_refused_and_the_stage_stays() {
        let stage = Stage::default();
        let started = Instant::now();
        let refused = stage.move_to(Some(60_000.0), None, None).await.unwrap_err();
        assert!(refused.is_handled(), "{refused}");
        assert_eq!(stage.position.get(), at(0.0, 0.0, 0.0));
        assert!(!stage.moving.get());
        assert_eq!(started.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn halt_ends_a_move_where_the_stage_is() {
        let stage = Arc::new(Stage::default());
        let moving = Arc::clone(&stage);
        let travel = tokio::spawn(async move { moving.move_to(Some(10_000.0), None, None).await });
        // 0.5 s into a 2 s move.
        tokio::time::sleep(Duration::from_millis(510)).await;
        assert!(stage.moving.get());
        let stopped = stage.halt().await.unwrap();
        let ended = travel.await.unwrap().unwrap_err();
        assert!(ended.is_cancelled(), "{ended}");
        assert_eq!(stopped, at(2_500.0, 0.0, 0.0));
        assert_eq!(stage.position.get(), stopped);
        assert!(!stage.moving.get());
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_move_takes_over_from_where_the_stage_is() {
        let stage = Arc::new(Stage::default());
        let first = Arc::clone(&stage);
        let first = tokio::spawn(async move { first.move_to(Some(10_000.0), None, None).await });
        tokio::time::sleep(Duration::from_millis(210)).await;
        let started = Instant::now();
        let second = stage.move_to(None, Some(1_000.0), None).await.unwrap();
        assert!(first.await.unwrap().unwrap_err().is_cancelled());
        // From x = 1 mm, where the first move was, to y = 1 mm: 0.2 s.
        assert_eq!(second, at(1_000.0, 1_000.0, 0.0));
        assert_eq!(started.elapsed(), Duration::from_millis(200));
        assert!(!stage.moving.get());
    }

    #[tokio::test(start_paused = true)]
    async fn home_is_zero_on_every_axis() {
        let stage = Stage::default();
        stage
            .move_to(Some(-300.0), Some(400.0), Some(5.0))
            .await
            .unwrap();
        assert_eq!(stage.home().await.unwrap(), at(0.0, 0.0, 0.0));
    }
}
