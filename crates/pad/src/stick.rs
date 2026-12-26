use bevy::math::Vec2;

/// How a raw stick position becomes the one a game reads. The dead zone and the edge are round, so no direction is favoured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickShape {
    /// Push below which the stick counts as resting.
    pub dead: f32,
    /// Push at which the stick counts as all the way over (worn sticks do not reach 1).
    pub full: f32,
    /// 0 is straight; larger values give finer control near the middle.
    pub curve: f32,
}

impl Default for StickShape {
    fn default() -> Self {
        StickShape { dead: 0.15, full: 0.95, curve: 0.7 }
    }
}

impl StickShape {
    /// The shaped position, 0 to 1 long, in the direction of `raw`.
    pub fn apply(&self, raw: Vec2) -> Vec2 {
        let length = raw.length();
        if length <= self.dead {
            return Vec2::ZERO;
        }
        let push = ((length - self.dead) / (self.full - self.dead).max(0.01)).min(1.0);
        raw / length * push.powf(1.0 + self.curve.max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dead_zone_is_still_and_the_edge_is_one() {
        let shape = StickShape::default();
        assert_eq!(shape.apply(Vec2::new(0.1, 0.1)), Vec2::ZERO);
        assert!((shape.apply(Vec2::new(0.0, 0.96)).length() - 1.0).abs() < 1e-6);
        assert!((shape.apply(Vec2::new(1.0, 1.0)).length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_curve_keeps_the_direction_and_softens_the_middle() {
        let raw = Vec2::new(0.3, 0.4);
        let straight = StickShape { curve: 0.0, ..Default::default() }.apply(raw);
        let soft = StickShape::default().apply(raw);
        assert!(soft.length() < straight.length());
        assert!(soft.normalize().distance(raw.normalize()) < 1e-6);
    }
}
