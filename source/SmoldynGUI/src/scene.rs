//! What the view draws: the parts of a simulation that are read once at load
//! ([`Scene`]), and the molecules, which are read at each update
//! ([`Molecules`]).

/// Smoldyn's graphics level, from the configuration file's `graphics` statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// "none": Smoldyn would not draw; the GUI draws as for "opengl".
    None,
    /// "opengl": molecules are dots whose display size is in pixels.
    OpenGl,
    /// "opengl_good": molecules are spheres whose display size is a radius in
    /// system units.
    Good,
    /// "opengl_better": as "opengl_good", with lighting.
    Better,
}

impl Method {
    pub fn from_name(name: &str) -> Method {
        match name {
            "opengl" => Method::OpenGl,
            "opengl_good" => Method::Good,
            "opengl_better" => Method::Better,
            _ => Method::None,
        }
    }

    /// Whether molecules are spheres sized in system units, rather than dots
    /// sized in pixels.
    pub fn spheres(self) -> bool { matches!(self, Method::Good | Method::Better) }
}

/// Molecule states, in Smoldyn's order (`enum MolecState`).
pub const STATES: [&str; 6] = ["solution", "front", "back", "up", "down", "bsoln"];

/// How molecules of one species in one state are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoleculeStyle {
    /// Display size; 0 means not drawn.
    pub size: f32,
    /// Red, green, blue, from 0 to 1.
    pub color: [f32; 3],
}

/// Panel shapes, in Smoldyn's order (`enum PanelShape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Rect,
    Tri,
    Sphere,
    Cylinder,
    Hemisphere,
    Disk,
}

impl Shape {
    pub const ALL: [Shape; 6] = [Shape::Rect, Shape::Tri, Shape::Sphere, Shape::Cylinder, Shape::Hemisphere, Shape::Disk];
}

/// One surface panel. The meanings of the points and front values depend on
/// the shape and dimension; see "Properties of panels" in the Smoldyn code
/// documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub shape: Shape,
    /// The defining points, each padded with zeros to 3 values.
    pub points: Vec<[f64; 3]>,
    pub front: [f64; 3],
}

/// Bit flags of Smoldyn's surface drawing modes (`enum DrawMode`).
pub mod draw {
    pub const VERTICES: u8 = 1;
    pub const EDGES: u8 = 2;
    pub const FACES: u8 = 4;
}

/// How one face of a surface is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceStyle {
    /// Bit flags from [`draw`]; 0 means not drawn.
    pub mode: u8,
    /// Red, green, blue, alpha, from 0 to 1.
    pub color: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub name: String,
    pub front: FaceStyle,
    pub back: FaceStyle,
    /// Edge thickness and vertex size, in pixels.
    pub thickness: f32,
    pub panels: Vec<Panel>,
}

/// How the filaments of one type are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct FilamentStyle {
    pub name: String,
    /// Bit flags from [`draw`]; 0 means not drawn.
    pub mode: u8,
    /// Line width and point size in pixels; for faces in 3D, the radius of
    /// the tube in system units.
    pub thickness: f32,
    /// Red, green, blue, alpha, from 0 to 1.
    pub color: [f32; 4],
}

/// One filament at one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Filament {
    /// Index into [`Scene::filament_types`].
    pub kind: usize,
    /// The nodes from the minus end to the plus end, padded with zeros to 3 values.
    pub nodes: Vec<[f32; 3]>,
}

/// The parts of a simulation that the view draws and that don't change while
/// it runs.
#[derive(Clone, PartialEq)]
pub struct Scene {
    /// Number of spatial dimensions, 1 to 3.
    pub dim: usize,
    /// Low and high corners of the system, padded with zeros to 3 values.
    pub low: [f64; 3],
    pub high: [f64; 3],
    pub method: Method,
    /// Red, green, blue, alpha, from 0 to 1.
    pub background: [f32; 4],
    pub frame_thickness: f32,
    pub frame_color: [f32; 4],
    /// Species names; species index `i` (from 1) is `species[i - 1]`.
    pub species: Vec<String>,
    /// Styles for each species and state: `styles[i - 1][state]`.
    pub styles: Vec<[MoleculeStyle; 6]>,
    pub surfaces: Vec<Surface>,
    /// Filament types, whose filaments are in [`Molecules::filaments`].
    pub filament_types: Vec<FilamentStyle>,
}

impl Scene {
    /// The style of species index `species` (from 1) in `state`, if it exists.
    pub fn style(&self, species: u32, state: u8) -> Option<MoleculeStyle> {
        self.styles.get((species as usize).checked_sub(1)?)?.get(state as usize).copied()
    }

    /// Total number of surface panels.
    pub fn panel_count(&self) -> usize { self.surfaces.iter().map(|s| s.panels.len()).sum() }
}

impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Scene {{ dim: {}, {} species, {} surfaces, {} panels }}", self.dim, self.species.len(), self.surfaces.len(), self.panel_count())
    }
}

/// The molecules, and the filaments, at one moment.
#[derive(Clone, Default, PartialEq)]
pub struct Molecules {
    /// Number of spatial dimensions, so the number of positions per molecule.
    pub dim: usize,
    /// Species index of each molecule, from 1.
    pub species: Vec<u32>,
    /// State of each molecule, as an index into [`STATES`].
    pub states: Vec<u8>,
    /// Positions, `dim` values per molecule.
    pub positions: Vec<f32>,
    /// The filaments, which move and grow like molecules.
    pub filaments: Vec<Filament>,
}

impl Molecules {
    pub fn len(&self) -> usize { self.species.len() }

    pub fn is_empty(&self) -> bool { self.species.is_empty() }

    /// Position of molecule `m`, padded with zeros to 3 values.
    pub fn position(&self, m: usize) -> [f32; 3] {
        let mut p = [0.0; 3];
        p[..self.dim].copy_from_slice(&self.positions[m * self.dim..(m + 1) * self.dim]);
        p
    }

    /// The state that most molecules of each species are in, for species
    /// indices 1 to `n`; 0 (solution) for species with no molecules.
    pub fn usual_states(&self, n: usize) -> Vec<u8> {
        let mut counts = vec![[0usize; 6]; n];
        for (&s, &state) in self.species.iter().zip(&self.states) {
            if let Some(c) = (s as usize).checked_sub(1).and_then(|i| counts.get_mut(i)) {
                c[(state as usize).min(5)] += 1;
            }
        }
        counts.iter().map(|c| (0..6).max_by_key(|&k| (c[k], std::cmp::Reverse(k))).unwrap_or(0) as u8).collect()
    }

    /// Number of molecules of each species, for species indices 1 to `n`.
    pub fn counts(&self, n: usize) -> Vec<i64> {
        let mut counts = vec![0; n];
        for &s in &self.species {
            if let Some(c) = (s as usize).checked_sub(1).and_then(|i| counts.get_mut(i)) {
                *c += 1;
            }
        }
        counts
    }
}

impl std::fmt::Debug for Molecules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Molecules {{ {} in {}D, {} filaments }}", self.len(), self.dim, self.filaments.len())
    }
}

#[cfg(test)]
mod tests {
    use super::Molecules;

    #[test]
    fn usual_states_follow_the_molecules() {
        let m = Molecules { dim: 1, species: vec![1, 1, 2, 2, 2, 1], states: vec![0, 1, 1, 1, 0, 1], positions: vec![0.0; 6], filaments: Vec::new() };
        assert_eq!(m.usual_states(3), vec![1, 1, 0]);
        assert_eq!(m.counts(3), vec![3, 3, 0]);
    }
}
