//! How a scene is drawn: what is shown, at what size, and how it is lit.

/// Shading model of the lighting pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lighting {
    /// Physically based shading, environment light, ambient occlusion, soft
    /// shadows and AgX tone mapping.
    #[default]
    Realistic,
    /// Phong shading without shadows, like classic structure viewers.
    Classic,
    /// Banded toon shading with contour lines.
    Stylized,
}

impl Lighting {
    pub const ALL: [Lighting; 3] = [Lighting::Realistic, Lighting::Classic, Lighting::Stylized];

    pub fn label(self) -> &'static str {
        match self {
            Lighting::Realistic => "Realistic",
            Lighting::Classic => "Classic",
            Lighting::Stylized => "Stylized",
        }
    }

    fn index(self) -> f32 {
        match self {
            Lighting::Realistic => 0.0,
            Lighting::Classic => 1.0,
            Lighting::Stylized => 2.0,
        }
    }
}

/// Look of stylized lighting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Stylize {
    /// Banded toon shading with black contour lines.
    #[default]
    Toon,
    /// Soft colors lightened toward white, without shadows, and lines in a
    /// darker shade of each color.
    Pastel,
}

impl Stylize {
    pub const ALL: [Stylize; 2] = [Stylize::Toon, Stylize::Pastel];

    pub fn label(self) -> &'static str {
        match self {
            Stylize::Toon => "Toon",
            Stylize::Pastel => "Pastel",
        }
    }

    /// Name in project files and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Stylize::Toon => "toon",
            Stylize::Pastel => "pastel",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// How far pastel colors are lightened toward white by default.
pub const PASTEL: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSettings {
    pub lighting: Lighting,
    /// The look of stylized lighting.
    pub stylize: Stylize,
    /// How far pastel colors are lightened toward white, 0 to 1.
    pub pastel: f32,
    /// sRGB.
    pub background: [u8; 3],
    pub show_atoms: bool,
    pub show_bonds: bool,
    pub show_lines: bool,
    /// Triangle meshes: polyhedra and lattice planes.
    pub show_meshes: bool,
    pub show_arrows: bool,
    /// Multiplies every sphere's radius.
    pub atom_scale: f32,
    /// Draws every atom with this radius instead (stick styles), in Å.
    pub uniform_atom_radius: Option<f32>,
    /// In Å.
    pub bond_radius: f32,
    /// Bonds as lines of `line_width` pixels between atom centers
    /// (wireframe) instead of cylinders.
    pub bond_lines: bool,
    /// 0 (off) to 1.
    pub ambient_occlusion: f32,
    /// Reach of ambient occlusion in Å.
    pub occlusion_radius: f32,
    /// 0 (off) to 1.
    pub shadows: f32,
    /// Contour lines, 0 (off) to 1.
    pub outlines: f32,
    /// In physical pixels.
    pub line_width: f32,
    /// Temporal anti-aliasing and accumulation of still frames.
    pub antialiasing: bool,
    /// Scene light multiplier before tone mapping (realistic lighting).
    pub exposure: f32,
    /// Ring and tint of selected atoms, sRGB.
    pub highlight: [u8; 3],
    /// Width of the selection ring in physical pixels.
    pub highlight_width: f32,
    /// Font height of labels in physical pixels.
    pub label_size: f32,
    /// Text of labels at points (measured values), sRGB.
    pub point_label_color: [u8; 3],
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self::for_lighting(Lighting::Realistic)
    }
}

impl RenderSettings {
    /// Defaults with the shading options that suit `lighting`.
    pub fn for_lighting(lighting: Lighting) -> Self {
        let base = Self {
            lighting,
            stylize: Stylize::Toon,
            pastel: PASTEL,
            background: [255, 255, 255],
            show_atoms: true,
            show_bonds: true,
            show_lines: true,
            show_meshes: true,
            show_arrows: true,
            atom_scale: 1.0,
            uniform_atom_radius: None,
            bond_radius: 0.12,
            bond_lines: false,
            ambient_occlusion: 1.0,
            occlusion_radius: 2.0,
            shadows: 0.75,
            outlines: 0.25,
            line_width: 1.5,
            antialiasing: true,
            exposure: 1.0,
            highlight: [63, 208, 201],
            highlight_width: 2.0,
            label_size: 15.0,
            point_label_color: [255, 159, 69],
        };
        base.with_lighting(lighting)
    }

    /// Switches the lighting model and its matching shading options, keeping
    /// everything else.
    pub fn with_lighting(self, lighting: Lighting) -> Self {
        let (ambient_occlusion, shadows, outlines) = match lighting {
            Lighting::Realistic => (1.0, 0.75, 0.25),
            Lighting::Classic => (0.0, 0.0, 0.0),
            Lighting::Stylized => (0.6, 0.0, 1.0),
        };
        Self { lighting, ambient_occlusion, shadows, outlines, ..self }
    }

    /// Stylized lighting in its pastel look.
    pub fn is_pastel(&self) -> bool {
        self.lighting == Lighting::Stylized && self.stylize == Stylize::Pastel
    }

    /// The lighting pass's model: 3 for pastel.
    pub(crate) fn lighting_index(&self) -> f32 {
        if self.is_pastel() { 3.0 } else { self.lighting.index() }
    }

    /// Ambient occlusion as drawn: pastel has none.
    pub(crate) fn drawn_occlusion(&self) -> f32 {
        if self.is_pastel() { 0.0 } else { self.ambient_occlusion }
    }

    /// Shadows as drawn: pastel has none.
    pub(crate) fn drawn_shadows(&self) -> f32 {
        if self.is_pastel() { 0.0 } else { self.shadows }
    }
}
