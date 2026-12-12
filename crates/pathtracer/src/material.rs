//! Materials: a finish and a roughness per kind of object, and per element
//! for atoms.

/// How a surface reflects light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Finish {
    /// Diffuse only, like chalk or paper.
    Matte,
    /// Diffuse under a clear coat, like plastic or paint.
    #[default]
    Glossy,
    /// A conductor tinted by the object's color.
    Metal,
    /// A clear dielectric tinted by the object's color.
    Glass,
}

impl Finish {
    pub const ALL: [Self; 4] = [Self::Matte, Self::Glossy, Self::Metal, Self::Glass];

    pub fn label(self) -> &'static str {
        match self {
            Self::Matte => "Matte",
            Self::Glossy => "Glossy",
            Self::Metal => "Metal",
            Self::Glass => "Glass",
        }
    }

    /// The name projects and the command line use.
    pub fn key(self) -> &'static str {
        match self {
            Self::Matte => "matte",
            Self::Glossy => "glossy",
            Self::Metal => "metal",
            Self::Glass => "glass",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key().eq_ignore_ascii_case(key))
    }

    fn index(self) -> u32 {
        match self {
            Self::Matte => 0,
            Self::Glossy => 1,
            Self::Metal => 2,
            Self::Glass => 3,
        }
    }
}

/// A finish and how rough it is, 0 (polished) to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub finish: Finish,
    pub roughness: f32,
}

impl Material {
    pub const fn new(finish: Finish, roughness: f32) -> Self {
        Self { finish, roughness }
    }

    pub(crate) fn gpu(self) -> GpuMaterial {
        GpuMaterial {
            finish: self.finish.index(),
            roughness: self.roughness.clamp(0.0, 1.0),
            ior: 1.5,
            pad: 0.0,
        }
    }
}

/// The objects that take a material of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Atoms,
    Bonds,
    /// Polyhedra and lattice planes.
    Polyhedra,
    Isosurfaces,
    Arrows,
}

impl ObjectKind {
    pub const ALL: [Self; 5] =
        [Self::Atoms, Self::Bonds, Self::Polyhedra, Self::Isosurfaces, Self::Arrows];

    pub fn label(self) -> &'static str {
        match self {
            Self::Atoms => "Atoms",
            Self::Bonds => "Bonds",
            Self::Polyhedra => "Polyhedra",
            Self::Isosurfaces => "Isosurfaces",
            Self::Arrows => "Arrows",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Atoms => "atoms",
            Self::Bonds => "bonds",
            Self::Polyhedra => "polyhedra",
            Self::Isosurfaces => "isosurfaces",
            Self::Arrows => "arrows",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key().eq_ignore_ascii_case(key))
    }

    /// Its slot in the material table.
    pub(crate) fn slot(self) -> u32 {
        self as u32
    }
}

/// The materials of a scene: one per kind of object, then those atoms of
/// some elements take instead (slots from [`Materials::FIRST_ELEMENT`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Materials {
    pub kinds: [Material; 5],
    /// Materials of atoms by element symbol, overriding `Atoms`.
    pub elements: Vec<(String, Material)>,
}

impl Default for Materials {
    fn default() -> Self {
        // Close to the raster view's look: its atoms, bonds and arrows are
        // glossy with these roughnesses.
        Self {
            kinds: [
                Material::new(Finish::Glossy, 0.32),
                Material::new(Finish::Glossy, 0.4),
                Material::new(Finish::Glossy, 0.5),
                Material::new(Finish::Glossy, 0.35),
                Material::new(Finish::Glossy, 0.35),
            ],
            elements: Vec::new(),
        }
    }
}

impl Materials {
    /// The slot of the first element's material.
    pub const FIRST_ELEMENT: u32 = 5;

    pub fn get(&self, kind: ObjectKind) -> Material {
        self.kinds[kind as usize]
    }

    pub fn set(&mut self, kind: ObjectKind, material: Material) {
        self.kinds[kind as usize] = material;
    }

    /// The slot atoms of `element` take: their own, or that of all atoms.
    pub fn atom_slot(&self, element: &str) -> u32 {
        self.elements
            .iter()
            .position(|(symbol, _)| symbol.eq_ignore_ascii_case(element))
            .map_or(ObjectKind::Atoms.slot(), |i| Self::FIRST_ELEMENT + i as u32)
    }

    pub(crate) fn table(&self) -> Vec<GpuMaterial> {
        self.kinds.iter().chain(self.elements.iter().map(|(_, m)| m)).map(|m| m.gpu()).collect()
    }
}

/// A material as the shaders read it: 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuMaterial {
    pub finish: u32,
    pub roughness: f32,
    pub ior: f32,
    pad: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_take_slots_after_the_kinds() {
        let mut materials = Materials::default();
        materials.elements.push(("Ti".into(), Material::new(Finish::Metal, 0.2)));
        materials.elements.push(("O".into(), Material::new(Finish::Glass, 0.0)));
        assert_eq!(materials.atom_slot("Sr"), 0);
        assert_eq!(materials.atom_slot("ti"), 5);
        assert_eq!(materials.atom_slot("O"), 6);
        let table = materials.table();
        assert_eq!(table.len(), 7);
        assert_eq!(table[6].finish, 3);
        assert_eq!(Finish::from_key("Metal"), Some(Finish::Metal));
        assert_eq!(ObjectKind::from_key("isosurfaces"), Some(ObjectKind::Isosurfaces));
    }
}
