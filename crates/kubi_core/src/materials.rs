//! Data-driven voxel material registry (`assets/materials.ron`).

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VoxelId(pub u16);

impl VoxelId {
    pub const AIR: Self = Self(0);
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Opacity {
    Empty,
    Opaque,
    Translucent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialDef {
    pub id: VoxelId,
    pub name: String,
    pub opacity: Opacity,
    pub albedo: [f32; 4],
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: [f32; 3],
    pub density: f32,
    pub hardness: f32,
    pub blast_resistance: f32,
    pub structural_strength: f32,
    pub sound_group: String,
}

impl MaterialDef {
    /// Air and non-solid fluids (e.g. Water with `hardness == 0.0`) are non-solid;
    /// Opaque blocks, Glass, and Ice are solid for player collision & raycasting.
    #[inline]
    pub fn is_solid(&self) -> bool {
        match self.opacity {
            Opacity::Empty => false,
            Opacity::Opaque => true,
            Opacity::Translucent => self.hardness > 0.0,
        }
    }

    #[inline]
    pub fn is_targetable(&self) -> bool {
        self.is_solid()
    }
}

pub const BUILTIN_MATERIALS_RON: &str = include_str!("../../../assets/materials.ron");

#[derive(Debug)]
pub enum MaterialRegistryError {
    Io(std::io::Error),
    Ron(ron::error::SpannedError),
    MissingAir,
    InvalidAirOpacity,
    DuplicateId(VoxelId),
    DuplicateName(String),
}

impl fmt::Display for MaterialRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "materials file IO error: {e}"),
            Self::Ron(e) => write!(f, "materials RON parse error: {e}"),
            Self::MissingAir => write!(f, "material registry is missing the AIR (id 0) entry"),
            Self::InvalidAirOpacity => write!(f, "AIR (id 0) must have opacity Empty"),
            Self::DuplicateId(id) => write!(f, "duplicate material id: {}", id.0),
            Self::DuplicateName(name) => write!(f, "duplicate material name: {name}"),
        }
    }
}

impl std::error::Error for MaterialRegistryError {}

pub struct MaterialRegistry {
    defs: Vec<MaterialDef>,
    by_id: Vec<Option<MaterialDef>>,
    by_name: HashMap<String, VoxelId>,
}

impl MaterialRegistry {
    pub fn from_defs(mut defs: Vec<MaterialDef>) -> Result<Self, MaterialRegistryError> {
        defs.sort_by_key(|d| d.id.0);
        let max_id = defs.iter().map(|d| d.id.0).max().unwrap_or(0) as usize;
        let mut by_id: Vec<Option<MaterialDef>> = vec![None; max_id + 1];
        let mut by_name = HashMap::new();
        for def in &defs {
            let slot = &mut by_id[def.id.0 as usize];
            if slot.is_some() {
                return Err(MaterialRegistryError::DuplicateId(def.id));
            }
            *slot = Some(def.clone());
            if by_name.insert(def.name.clone(), def.id).is_some() {
                return Err(MaterialRegistryError::DuplicateName(def.name.clone()));
            }
        }
        let air = by_id[VoxelId::AIR.0 as usize]
            .as_ref()
            .ok_or(MaterialRegistryError::MissingAir)?;
        if air.opacity != Opacity::Empty {
            return Err(MaterialRegistryError::InvalidAirOpacity);
        }
        Ok(Self {
            defs,
            by_id,
            by_name,
        })
    }

    pub fn from_ron_str(src: &str) -> Result<Self, MaterialRegistryError> {
        let defs: Vec<MaterialDef> = ron::from_str(src).map_err(MaterialRegistryError::Ron)?;
        Self::from_defs(defs)
    }

    pub fn load_from_path(path: impl AsRef<Path>) -> Result<Self, MaterialRegistryError> {
        let src = std::fs::read_to_string(path).map_err(MaterialRegistryError::Io)?;
        Self::from_ron_str(&src)
    }

    pub fn load_default() -> Result<Self, MaterialRegistryError> {
        if Path::new("assets/materials.ron").exists() {
            Self::load_from_path("assets/materials.ron")
        } else {
            // cargo test sets CWD to the crate dir; fall back to the embedded copy.
            Self::from_ron_str(BUILTIN_MATERIALS_RON)
        }
    }

    #[inline]
    pub fn get(&self, id: VoxelId) -> &MaterialDef {
        if let Some(def) = self.by_id.get(id.0 as usize).and_then(|slot| slot.as_ref()) {
            return def;
        }
        // AIR is validated present with the lowest id, so defs[0] is always AIR.
        &self.defs[0]
    }

    #[inline]
    pub fn try_get(&self, id: VoxelId) -> Option<&MaterialDef> {
        self.by_id.get(id.0 as usize).and_then(|slot| slot.as_ref())
    }

    #[inline]
    pub fn id_by_name(&self, name: &str) -> Option<VoxelId> {
        self.by_name.get(name).copied()
    }

    #[inline]
    pub fn iter(&self) -> &[MaterialDef] {
        &self.defs
    }

    /// Deterministic 64-bit FNV-1a hash over the canonical postcard encoding.
    pub fn manifest_hash(&self) -> u64 {
        let bytes = postcard::to_allocvec(&self.defs).expect("MaterialDef serialization");
        let mut hash: u64 = 0xcbf29ce484222325;
        for b in bytes {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_default_materials_match_spec() {
        let reg = MaterialRegistry::load_default().expect("load_default");
        assert!(!reg.get(reg.id_by_name("water").unwrap()).is_solid());
        for name in ["glass", "ice", "stone"] {
            assert!(reg.get(reg.id_by_name(name).unwrap()).is_solid(), "{name}");
        }
        assert_eq!(
            reg.get(reg.id_by_name("bedrock").unwrap()).structural_strength,
            0.0
        );
        // O(1) out-of-range lookup falls back to AIR.
        assert_eq!(reg.get(VoxelId(9999)).name, "air");
    }

    #[test]
    fn manifest_hash_is_deterministic() {
        let a = MaterialRegistry::load_default().unwrap().manifest_hash();
        let b = MaterialRegistry::load_default().unwrap().manifest_hash();
        assert_eq!(a, b);
    }

    #[test]
    fn registry_rejects_invalid_manifests() {
        let good: Vec<MaterialDef> = MaterialRegistry::load_default().unwrap().iter().to_vec();

        let mut dup_id = good.clone();
        let mut cloned = good[2].clone();
        cloned.name = "stone_dup".into();
        dup_id.push(cloned);
        assert!(matches!(
            MaterialRegistry::from_defs(dup_id),
            Err(MaterialRegistryError::DuplicateId(_))
        ));

        let mut dup_name = good.clone();
        let mut cloned = good[2].clone();
        cloned.id = VoxelId(200);
        dup_name.push(cloned);
        assert!(matches!(
            MaterialRegistry::from_defs(dup_name),
            Err(MaterialRegistryError::DuplicateName(_))
        ));

        let missing_air: Vec<MaterialDef> = good
            .iter()
            .filter(|d| d.id != VoxelId::AIR)
            .cloned()
            .collect();
        assert!(matches!(
            MaterialRegistry::from_defs(missing_air),
            Err(MaterialRegistryError::MissingAir)
        ));

        let mut bad_air = good;
        bad_air[0].opacity = Opacity::Opaque;
        assert!(matches!(
            MaterialRegistry::from_defs(bad_air),
            Err(MaterialRegistryError::InvalidAirOpacity)
        ));
    }
}
