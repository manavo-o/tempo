pub use tempo_review::theme::{Palette, Theme};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_surfaces_are_opaque() {
        assert_eq!(Palette::CONTRAST.window_glass().a, 1.0);
        assert_eq!(Palette::CONTRAST.surface_glass().a, 1.0);
        assert_eq!(Palette::CONTRAST.card_bg().a, 1.0);
        assert_eq!(Palette::DARK.surface_rgb(), (0x2c, 0x2c, 0x2e));
    }
}
