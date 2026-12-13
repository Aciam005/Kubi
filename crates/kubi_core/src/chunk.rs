//! Palette-compressed voxel chunks, tombstone-aware `ChunkData`, and the
//! versioned LZ4 wire codec.

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::coords::{local_index, CHUNK_SIZE_USIZE, CHUNK_VOLUME};
use crate::materials::VoxelId;

fn alloc_box_u8(fill: u8) -> Box<[u8; CHUNK_VOLUME]> {
    // Heap-direct: `Box::new([fill; N])` would stage 32 KB on the stack first.
    vec![fill; CHUNK_VOLUME]
        .into_boxed_slice()
        .try_into()
        .expect("CHUNK_VOLUME match")
}

fn alloc_box_voxels(fill: VoxelId) -> Box<[VoxelId; CHUNK_VOLUME]> {
    vec![fill; CHUNK_VOLUME]
        .into_boxed_slice()
        .try_into()
        .expect("CHUNK_VOLUME match")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChunkVoxels {
    Uniform(VoxelId),
    Palette8 {
        palette: Vec<VoxelId>,
        indices: Box<[u8; CHUNK_VOLUME]>,
    },
    Direct16(Box<[VoxelId; CHUNK_VOLUME]>),
}

impl ChunkVoxels {
    pub fn new_uniform(id: VoxelId) -> Self {
        Self::Uniform(id)
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32, z: u32) -> VoxelId {
        self.get_by_index(local_index(x, y, z))
    }

    #[inline]
    pub fn get_by_index(&self, idx: usize) -> VoxelId {
        debug_assert!(idx < CHUNK_VOLUME);
        match self {
            Self::Uniform(id) => *id,
            Self::Palette8 { palette, indices } => palette[indices[idx] as usize],
            Self::Direct16(arr) => arr[idx],
        }
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, z: u32, id: VoxelId) -> bool {
        self.set_by_index(local_index(x, y, z), id)
    }

    /// Sets one voxel, returning `true` when the stored value changed.
    /// `Uniform` promotes to `Palette8`; a full 256-entry palette promotes
    /// to `Direct16`.
    pub fn set_by_index(&mut self, idx: usize, id: VoxelId) -> bool {
        debug_assert!(idx < CHUNK_VOLUME);
        match self {
            Self::Uniform(old) => {
                if *old == id {
                    return false;
                }
                let mut indices = alloc_box_u8(0);
                indices[idx] = 1;
                *self = Self::Palette8 {
                    palette: vec![*old, id],
                    indices,
                };
                true
            }
            Self::Palette8 { palette, indices } => {
                let cur = palette[indices[idx] as usize];
                if cur == id {
                    return false;
                }
                if let Some(p) = palette.iter().position(|&v| v == id) {
                    indices[idx] = p as u8;
                    return true;
                }
                if palette.len() < 256 {
                    palette.push(id);
                    indices[idx] = (palette.len() - 1) as u8;
                    return true;
                }
                // Palette is full: promote to Direct16.
                let mut direct = alloc_box_voxels(VoxelId::AIR);
                for i in 0..CHUNK_VOLUME {
                    direct[i] = palette[indices[i] as usize];
                }
                direct[idx] = id;
                *self = Self::Direct16(direct);
                true
            }
            Self::Direct16(arr) => {
                if arr[idx] == id {
                    return false;
                }
                arr[idx] = id;
                true
            }
        }
    }

    /// Fast worldgen helper: writes one full Y column through the contiguous
    /// `local_index(x, 0, z) .. +32` index range.
    pub fn fill_y_column(&mut self, x: u32, z: u32, slice_y0_to_31: &[VoxelId; CHUNK_SIZE_USIZE]) {
        let base = local_index(x, 0, z);
        for (y, &id) in slice_y0_to_31.iter().enumerate() {
            self.set_by_index(base + y, id);
        }
    }

    /// Re collapses the storage to its smallest variant without changing any
    /// voxel value.
    pub fn compact(&mut self) {
        match self {
            Self::Uniform(_) => {}
            Self::Palette8 { palette, indices } => {
                let mut used = [false; 256];
                for i in 0..CHUNK_VOLUME {
                    used[indices[i] as usize] = true;
                }
                let mut new_palette: Vec<VoxelId> = Vec::with_capacity(palette.len());
                let mut old_to_new = [0u8; 256];
                for (slot, &id) in palette.iter().enumerate() {
                    if !used[slot] {
                        continue;
                    }
                    match new_palette.iter().position(|&v| v == id) {
                        Some(p) => old_to_new[slot] = p as u8,
                        None => {
                            old_to_new[slot] = new_palette.len() as u8;
                            new_palette.push(id);
                        }
                    }
                }
                if new_palette.len() == 1 {
                    *self = Self::Uniform(new_palette[0]);
                } else if new_palette.len() < palette.len() {
                    for i in 0..CHUNK_VOLUME {
                        indices[i] = old_to_new[indices[i] as usize];
                    }
                    *palette = new_palette;
                }
            }
            Self::Direct16(arr) => {
                let mut new_palette: Vec<VoxelId> = Vec::new();
                let mut map: HashMap<VoxelId, u8> = HashMap::new();
                for &id in arr.iter() {
                    if map.contains_key(&id) {
                        continue;
                    }
                    if new_palette.len() == 256 {
                        return; // More than 256 distinct voxels: keep Direct16.
                    }
                    map.insert(id, new_palette.len() as u8);
                    new_palette.push(id);
                }
                if new_palette.len() == 1 {
                    *self = Self::Uniform(new_palette[0]);
                } else if new_palette.len() <= 256 {
                    let mut indices = alloc_box_u8(0);
                    for i in 0..CHUNK_VOLUME {
                        indices[i] = map[&arr[i]];
                    }
                    *self = Self::Palette8 {
                        palette: new_palette,
                        indices,
                    };
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkData {
    pub voxels: ChunkVoxels,
    pub modified: bool,
}

impl ChunkData {
    pub fn new_generated(voxels: ChunkVoxels) -> Self {
        Self {
            voxels,
            modified: false,
        }
    }

    pub fn set_voxel(&mut self, x: u32, y: u32, z: u32, id: VoxelId) -> bool {
        if self.voxels.set(x, y, z, id) {
            self.modified = true;
            true
        } else {
            false
        }
    }

    /// Compacts the voxel storage. `modified` is preserved on purpose: a
    /// chunk mined down to all-air persists as a tombstone.
    pub fn compact(&mut self) {
        self.voxels.compact();
    }
}

pub const CHUNK_CODEC_V1: u8 = 1;

/// A chunk wire DTO never exceeds ~98 KB postcard; the cap keeps a corrupt LZ4
/// size header from triggering a multi-GiB allocation.
const MAX_DECOMPRESSED_BYTES: usize = 256 * 1024;

#[derive(Debug)]
pub enum ChunkCodecError {
    EmptyInput,
    UnsupportedVersion(u8),
    Decompress(lz4_flex::block::DecompressError),
    Postcard(postcard::Error),
    InvalidPayload,
}

impl fmt::Display for ChunkCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "empty chunk payload"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported chunk codec version {v}"),
            Self::Decompress(e) => write!(f, "chunk LZ4 decompress error: {e}"),
            Self::Postcard(e) => write!(f, "chunk postcard decode error: {e}"),
            Self::InvalidPayload => write!(f, "chunk payload failed validation"),
        }
    }
}

impl std::error::Error for ChunkCodecError {}

/// `serde` stops at `[T; 32]`, so the wire form uses `Vec`s and length checks.
#[derive(Serialize, Deserialize)]
enum ChunkVoxelsWire {
    Uniform {
        id: VoxelId,
    },
    Palette8 {
        palette: Vec<VoxelId>,
        indices: Vec<u8>,
    },
    Direct16 {
        voxels: Vec<VoxelId>,
    },
}

pub struct ChunkCodec;

impl ChunkCodec {
    /// Encodes as `[CHUNK_CODEC_V1] ++ lz4(postcard(wire))`.
    pub fn encode(voxels: &ChunkVoxels) -> Result<Vec<u8>, ChunkCodecError> {
        let wire = match voxels {
            ChunkVoxels::Uniform(id) => ChunkVoxelsWire::Uniform { id: *id },
            ChunkVoxels::Palette8 { palette, indices } => ChunkVoxelsWire::Palette8 {
                palette: palette.clone(),
                indices: indices.as_ref().to_vec(),
            },
            ChunkVoxels::Direct16(arr) => ChunkVoxelsWire::Direct16 {
                voxels: arr.as_ref().to_vec(),
            },
        };
        let postcard_bytes = postcard::to_allocvec(&wire).map_err(ChunkCodecError::Postcard)?;
        let mut out = Vec::with_capacity(64);
        out.push(CHUNK_CODEC_V1);
        out.extend_from_slice(&lz4_flex::compress_prepend_size(&postcard_bytes));
        Ok(out)
    }

    /// Decodes `[CHUNK_CODEC_V1] ++ lz4(postcard(wire))`, validating every
    /// length and palette bound so corrupt data errors instead of panicking.
    pub fn decode(bytes: &[u8]) -> Result<ChunkVoxels, ChunkCodecError> {
        let (&version, payload) = bytes.split_first().ok_or(ChunkCodecError::EmptyInput)?;
        if version != CHUNK_CODEC_V1 {
            return Err(ChunkCodecError::UnsupportedVersion(version));
        }
        if payload.len() < 4 || u32::from_le_bytes(payload[..4].try_into().expect("4 bytes")) as usize
            > MAX_DECOMPRESSED_BYTES
        {
            return Err(ChunkCodecError::InvalidPayload);
        }
        let postcard_bytes =
            lz4_flex::decompress_size_prepended(payload).map_err(ChunkCodecError::Decompress)?;
        let wire: ChunkVoxelsWire =
            postcard::from_bytes(&postcard_bytes).map_err(ChunkCodecError::Postcard)?;
        match wire {
            ChunkVoxelsWire::Uniform { id } => Ok(ChunkVoxels::Uniform(id)),
            ChunkVoxelsWire::Palette8 { palette, indices } => {
                if palette.is_empty() || palette.len() > 256 || indices.len() != CHUNK_VOLUME {
                    return Err(ChunkCodecError::InvalidPayload);
                }
                if indices.iter().any(|&i| i as usize >= palette.len()) {
                    return Err(ChunkCodecError::InvalidPayload);
                }
                let indices: Box<[u8; CHUNK_VOLUME]> = indices
                    .into_boxed_slice()
                    .try_into()
                    .map_err(|_| ChunkCodecError::InvalidPayload)?;
                Ok(ChunkVoxels::Palette8 { palette, indices })
            }
            ChunkVoxelsWire::Direct16 { voxels } => {
                if voxels.len() != CHUNK_VOLUME {
                    return Err(ChunkCodecError::InvalidPayload);
                }
                let arr: Box<[VoxelId; CHUNK_VOLUME]> = voxels
                    .into_boxed_slice()
                    .try_into()
                    .map_err(|_| ChunkCodecError::InvalidPayload)?;
                Ok(ChunkVoxels::Direct16(arr))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_to_palette_to_direct16_and_back() {
        let mut chunk = ChunkData::new_generated(ChunkVoxels::new_uniform(VoxelId::AIR));

        // Same-id set on Uniform is a no-op.
        assert!(!chunk.set_voxel(0, 0, 0, VoxelId::AIR));
        assert_eq!(chunk.voxels, ChunkVoxels::Uniform(VoxelId::AIR));

        // First distinct id promotes Uniform -> Palette8 { [AIR, id] }.
        assert!(chunk.set_voxel(0, 0, 0, VoxelId(1)));
        match &chunk.voxels {
            ChunkVoxels::Palette8 { palette, indices } => {
                assert_eq!(palette.as_slice(), &[VoxelId::AIR, VoxelId(1)]);
                assert_eq!(indices[local_index(0, 0, 0)], 1);
            }
            other => panic!("expected Palette8, got {other:?}"),
        }

        // Reusing an existing palette entry must not grow the palette.
        assert!(chunk.set_voxel(1, 0, 0, VoxelId(1)));
        match &chunk.voxels {
            ChunkVoxels::Palette8 { palette, .. } => assert_eq!(palette.len(), 2),
            other => panic!("expected Palette8, got {other:?}"),
        }

        // Fill the palette to exactly 256 entries (AIR + ids 1..=255).
        for i in 2..=255u16 {
            assert!(chunk.voxels.set_by_index(i as usize, VoxelId(i)));
        }
        match &chunk.voxels {
            ChunkVoxels::Palette8 { palette, .. } => assert_eq!(palette.len(), 256),
            other => panic!("expected Palette8, got {other:?}"),
        }

        // The 257th distinct id promotes to Direct16.
        assert!(chunk.voxels.set_by_index(256, VoxelId(256)));
        assert!(matches!(chunk.voxels, ChunkVoxels::Direct16(_)));
        assert_eq!(chunk.voxels.get_by_index(0), VoxelId(1));
        assert_eq!(chunk.voxels.get_by_index(256), VoxelId(256));
        assert_eq!(chunk.voxels.get_by_index(257), VoxelId::AIR);

        // Mine every voxel back to AIR, then compact to Uniform(AIR) while
        // `modified` remains true (persistence tombstone).
        for idx in 0..CHUNK_VOLUME {
            chunk.voxels.set_by_index(idx, VoxelId::AIR);
        }
        chunk.compact();
        assert_eq!(chunk.voxels, ChunkVoxels::Uniform(VoxelId::AIR));
        assert!(chunk.modified, "mined-empty chunks stay modified as tombstones");
    }

    #[test]
    fn direct16_compacts_to_palette8_when_distinct_drops() {
        let mut voxels = ChunkVoxels::new_uniform(VoxelId::AIR);
        // AIR + ids 1..=256 = 257 distinct voxels force Direct16.
        for i in 1..=256u16 {
            voxels.set_by_index(i as usize, VoxelId(i));
        }
        assert!(matches!(voxels, ChunkVoxels::Direct16(_)));

        // Distinct count drops to 10 -> compaction demotes to Palette8.
        for idx in 0..CHUNK_VOLUME {
            voxels.set_by_index(idx, VoxelId((idx % 10) as u16));
        }
        voxels.compact();
        match &voxels {
            ChunkVoxels::Palette8 { palette, .. } => assert_eq!(palette.len(), 10),
            other => panic!("expected Palette8, got {other:?}"),
        }
        for idx in 0..CHUNK_VOLUME {
            assert_eq!(voxels.get_by_index(idx), VoxelId((idx % 10) as u16));
        }
    }

    #[test]
    fn palette8_compaction_remaps_dead_slots() {
        let mut voxels = ChunkVoxels::new_uniform(VoxelId::AIR);
        // palette becomes [AIR, 1, 2] with slots 1 and 2 used.
        voxels.set_by_index(0, VoxelId(1));
        voxels.set_by_index(1, VoxelId(2));
        // Kill slot 1 (VoxelId(1)); slot 2 now also appears at index 2.
        voxels.set_by_index(0, VoxelId::AIR);
        voxels.set_by_index(2, VoxelId(2));
        voxels.compact();
        match &voxels {
            ChunkVoxels::Palette8 { palette, .. } => {
                assert_eq!(palette.as_slice(), &[VoxelId::AIR, VoxelId(2)]);
            }
            other => panic!("expected Palette8, got {other:?}"),
        }
        assert_eq!(voxels.get_by_index(0), VoxelId::AIR);
        assert_eq!(voxels.get_by_index(1), VoxelId(2));
        assert_eq!(voxels.get_by_index(2), VoxelId(2));

        // All-air palette collapses to Uniform.
        voxels.set_by_index(1, VoxelId::AIR);
        voxels.set_by_index(2, VoxelId::AIR);
        voxels.compact();
        assert_eq!(voxels, ChunkVoxels::Uniform(VoxelId::AIR));
    }

    #[test]
    fn codec_roundtrips_all_variants() {
        let uniform = ChunkVoxels::new_uniform(VoxelId(7));

        let mut palette = ChunkVoxels::new_uniform(VoxelId::AIR);
        for i in 0..100u16 {
            palette.set_by_index(((i * 337) % CHUNK_VOLUME as u16) as usize, VoxelId((i % 5) + 1));
        }
        assert!(matches!(palette, ChunkVoxels::Palette8 { .. }));

        let mut direct = ChunkVoxels::new_uniform(VoxelId::AIR);
        for i in 1..=300u16 {
            direct.set_by_index(i as usize, VoxelId(i));
        }
        assert!(matches!(direct, ChunkVoxels::Direct16(_)));

        for variant in [&uniform, &palette, &direct] {
            let encoded = ChunkCodec::encode(variant).expect("encode");
            assert_eq!(encoded[0], CHUNK_CODEC_V1);
            let decoded = ChunkCodec::decode(&encoded).expect("decode");
            assert_eq!(&decoded, variant);
        }
    }

    #[test]
    fn codec_rejects_corrupt_input() {
        assert!(matches!(ChunkCodec::decode(&[]), Err(ChunkCodecError::EmptyInput)));
        assert!(matches!(
            ChunkCodec::decode(&[0, 1, 2]),
            Err(ChunkCodecError::UnsupportedVersion(0))
        ));
        assert!(matches!(
            ChunkCodec::decode(&[2, 1, 2]),
            Err(ChunkCodecError::UnsupportedVersion(2))
        ));
        assert!(ChunkCodec::decode(&[CHUNK_CODEC_V1]).is_err());

        // Truncated and malformed LZ4 payloads must error, never panic.
        let encoded = ChunkCodec::encode(&ChunkVoxels::new_uniform(VoxelId(3))).expect("encode");
        assert!(ChunkCodec::decode(&encoded[..encoded.len() / 2]).is_err());

        let mut short = vec![CHUNK_CODEC_V1];
        short.extend_from_slice(&5u32.to_le_bytes());
        short.extend_from_slice(&[0xF0, 0x11, 0x22]); // claims 15 literals, ends after 2
        assert!(ChunkCodec::decode(&short).is_err());

        // An oversized declared size is rejected before allocating.
        let mut huge = vec![CHUNK_CODEC_V1];
        huge.extend_from_slice(&u32::MAX.to_le_bytes());
        huge.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        assert!(matches!(
            ChunkCodec::decode(&huge),
            Err(ChunkCodecError::InvalidPayload)
        ));
    }
}
