use crate::config::MouseButton;

#[derive(Debug, Clone, Copy)]
pub struct ScreenSize {
    pub width: i32,
    pub height: i32,
}

impl Default for ScreenSize {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClickRequest {
    pub x: i32,
    pub y: i32,
    pub button: MouseButton,
    pub screen: ScreenSize,
}
