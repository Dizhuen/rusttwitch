use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintStop {
    pub at: f32,
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintShadow {
    pub x_offset: f32,
    pub y_offset: f32,
    pub radius: f32,
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PaintTextStyle {
    pub font_weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub letter_spacing_px: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PaintFunction {
    LinearGradient {
        angle_deg: f32,
        repeat: bool,
        stops: Vec<PaintStop>,
    },
    RadialGradient {
        shape: String,
        repeat: bool,
        stops: Vec<PaintStop>,
    },
    Url {
        image_url: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SevenTvPaint {
    pub id: String,
    pub name: String,
    pub function: PaintFunction,
    pub shadows: Vec<PaintShadow>,
    pub text_style: Option<PaintTextStyle>,
}
