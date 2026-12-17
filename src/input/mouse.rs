use crate::config::MouseButton;

/// Global desktop layout info for mapping absolute pointer coordinates.
/// `origin_x/origin_y` are the min bounds across displays (can be non-zero in multi-monitor setups).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenLayout {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
}

impl Default for ScreenLayout {
    fn default() -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            width: 1920,
            height: 1080,
        }
    }
}

impl ScreenLayout {
    /// Convert global desktop coordinates to device-absolute coordinates (0..width/height).
    pub fn to_device_coords(self, x: i32, y: i32) -> (i32, i32) {
        (x - self.origin_x, y - self.origin_y)
    }

    pub fn clamp_device_coords(self, x: i32, y: i32) -> (i32, i32) {
        let max_x = (self.width - 1).max(0);
        let max_y = (self.height - 1).max(0);
        (x.clamp(0, max_x), y.clamp(0, max_y))
    }
}

#[cfg(test)]
mod tests {
    use super::ScreenLayout;

    #[test]
    fn maps_origin_at_zero() {
        let l = ScreenLayout {
            origin_x: 0,
            origin_y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(l.to_device_coords(500, 300), (500, 300));
    }

    #[test]
    fn maps_with_positive_origin() {
        let l = ScreenLayout {
            origin_x: 1920,
            origin_y: 0,
            width: 3840,
            height: 1080,
        };
        assert_eq!(l.to_device_coords(2000, 100), (80, 100));
    }

    #[test]
    fn maps_with_negative_origin() {
        let l = ScreenLayout {
            origin_x: -1920,
            origin_y: -100,
            width: 3840,
            height: 1180,
        };
        assert_eq!(l.to_device_coords(-100, 50), (1820, 150));
    }
}

#[derive(Debug, Clone)]
pub struct ClickRequest {
    pub x: i32,
    pub y: i32,
    pub button: MouseButton,
    pub layout: ScreenLayout,
}
