//! QR code for the pairing link, as SVG for the window.

use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};

pub fn svg(data: &str) -> String {
    match QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(240, 240)
            .quiet_zone(true)
            .dark_color(svg::Color("#000000"))
            .light_color(svg::Color("#ffffff"))
            .build(),
        Err(e) => {
            tracing::error!("cannot build pairing QR: {e}");
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn renders_svg() {
        let s = super::svg("beepbridge://pair?v=1&a=192.168.1.20&p=47120&c=482913&n=PC");
        assert!(s.starts_with("<?xml") || s.starts_with("<svg"));
        assert!(s.contains("</svg>"));
    }
}
