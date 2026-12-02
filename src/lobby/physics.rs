#[derive(Debug)]
pub struct Physics {
    pub position: [f64; 3],
    pub grounded: bool,
}
impl Physics {
    pub fn new() -> Self {
        Self {
            position: [8.5, 65.0, 8.5],
            grounded: true,
        }
    }
    pub fn move_to(&mut self, requested: [f64; 3]) -> Option<[f64; 3]> {
        let [x, y, z] = requested;
        if !requested.iter().all(|v| v.is_finite())
            || x.abs() > 1000.0
            || z.abs() > 1000.0
            || !(-64.0..320.0).contains(&y)
        {
            *self = Self::new();
            return Some(self.position);
        }
        let above_floor = (-32.0..48.0).contains(&x) && (-32.0..48.0).contains(&z);
        if y < 0.0 {
            *self = Self::new();
            return Some(self.position);
        }
        let floor_collision = above_floor && y < 65.0 && self.position[1] >= 65.0;
        self.position = [x, if floor_collision { 65.0 } else { y }, z];
        self.grounded = above_floor && (self.position[1] - 65.0).abs() < 0.001;
        floor_collision.then_some(self.position)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn walking_and_jump() {
        let mut p = Physics::new();
        assert_eq!(p.move_to([20.0, 65.0, 8.0]), None);
        assert!(p.grounded);
        assert_eq!(p.move_to([20.0, 66.2, 8.0]), None);
        assert!(!p.grounded);
        assert_eq!(p.move_to([20.0, 64.9, 8.0]), Some([20.0, 65.0, 8.0]));
    }
    #[test]
    fn edge_and_void() {
        let mut p = Physics::new();
        assert_eq!(p.move_to([49.0, 60.0, 8.0]), None);
        assert_eq!(p.move_to([49.0, -1.0, 8.0]), Some([8.5, 65.0, 8.5]));
    }
}
