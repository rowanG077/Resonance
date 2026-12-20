//! Material/image bindings needed by the common GC material pass.
use super::*;
use resonance_content::Required;

#[derive(Default)]
pub struct Materials {
    pub records: Vec<Material>,
    pub textures: Vec<Texture>,
}
#[derive(Default)]
pub struct Material {
    pub name: String,
    pub variation_flags: u16,
    /// MXD render technique, available after binding material parameters.
    pub technique: Option<u32>,
    /// Include this surface when generating a character outline.
    pub outline: bool,
    pub parameter: Option<usize>,
    pub opacity: f32,
    pub role: u8,
    /// Native MXD UV channel for each sampler. Zero is a valid channel.
    pub uv_channels: Option<[u8; 2]>,
    pub alpha_test: [u32; 2],
    pub(crate) blended: bool,
    pub(super) additive: bool,
    pub(super) texture_pass: texture_stages::Pass,
    /// ModelSymphonia samples alpha from the first stage and RGB from the second.
    pub(super) separate_alpha: bool,
    pub additive_light: bool,
    pub textures: Vec<Slot>,
}
impl Materials {
    pub fn uv_images(&self) -> BTreeMap<u8, BTreeSet<usize>> {
        let mut images = BTreeMap::<u8, BTreeSet<usize>>::new();
        for material in &self.records {
            let Some(channels) = material.uv_channels else {
                continue;
            };
            for (channel, slot) in channels.into_iter().zip(&material.textures) {
                images
                    .entry(channel)
                    .or_default()
                    .insert(usize::from(slot.texture));
            }
        }
        images
    }

    pub fn tints(&self) -> Vec<[f32; 4]> {
        map_rows(&self.records, |m| [1., 1., 1., m.opacity])
    }
}

impl Material {
    pub fn uses_character_technique(&self) -> bool {
        matches!(self.technique, Some(0x544f_5300..=0x544f_53ff))
    }

    pub fn alpha_cutoff(&self) -> Result<u8> {
        super::write::alpha_cutoff(self.alpha_test[0], self.alpha_test[1])
    }

    /// The native bindings still own their individual animation channels.
    pub fn draw_textures(&self, mesh: &Mesh) -> impl Iterator<Item = usize> {
        mesh.base_texture
            .into_iter()
            .chain(self.textures.iter().map(|s| s.texture))
            .map(usize::from)
    }
}
#[derive(Clone)]
pub struct Slot {
    pub kind: u16,
    pub texture: u16,
}
pub struct Texture {
    pub name: String,
    pub size: [u32; 2],
    pub alpha: [bool; 256],
    pub wrap: [resonance_content::TextureWrap; 2],
}

fn wrap(flags: u16) -> [resonance_content::TextureWrap; 2] {
    use resonance_content::TextureWrap;
    [0, 1].map(|axis| {
        if flags & (1 << axis) != 0 {
            TextureWrap::Mirror
        } else if flags & (4 << axis) != 0 {
            TextureWrap::Repeat
        } else {
            TextureWrap::Clamp
        }
    })
}

pub(super) fn read(source: &Reader<'_>, section: usize) -> Result<Materials> {
    source.slice(section, 80)?;
    let records = source.parallel(
        section,
        [(24, 40), (40, 20)],
        "material state count mismatch",
    )?;
    let textures = source.table(section + 72, 8)?;
    let slots = read_rows(source.table(section + 32, 6)?, |at| {
        native!(reader source; texture: u16 @ at + 2 =>
            usize::from(texture) < textures.len(), "material texture out of bounds");
        Ok(Slot {
            kind: source.half(at)?,
            texture,
        })
    })?;
    let records = read_rows(records, |[at, state]| {
        let count = source.half(at + 8)? as usize;
        let first = source.half(at + 12)? as usize;
        (count <= 8).require("too many material texture stages")?;
        let shader = source.signed(at + 18)?;
        let parameter = if shader == 0 {
            None
        } else {
            let parameter = source
                .table(at + 32, 4)?
                .nth(4)
                .context("missing material parameter binding")?;
            Some(source.word(parameter)? as usize)
        };
        // Texture count and the state table key select the pixel shader.
        // Programs 203/204 sample alpha and RGB from separate stages.
        // Programs 205/206 use the same slot kinds with a different key
        // and multiply RGB.
        let pixel_key = if shader == 3 {
            let mut key = source.table(state + 8, 4)?;
            (key.len() == 4)
                .then(|| source.words(key.next().unwrap()))
                .transpose()?
        } else {
            None
        };
        Ok(Material {
            name: source.name(state + 16)?,
            variation_flags: source.half(at + 4)?,
            outline: true,
            parameter,
            opacity: 1.,
            alpha_test: [4, 0],
            separate_alpha: count == 2 && pixel_key == Some([0, 2, 0, 0]),
            additive_light: count <= 1 && pixel_key == Some([1, 0, 0, 0]),
            textures: crate::prelude::lookup!(slots[first..first + count] => "material textures exceed directory")?
                .to_vec(),
            ..Default::default()
        })
    })?;
    let textures = read_rows(textures, |at| {
        let name = source.name(at)?;
        crate::source::validate_name(&format!("{name}.totexb_d"))?;
        Ok(Texture {
            name,
            size: [0; 2],
            alpha: [false; 256],
            wrap: wrap(source.half(at + 4)?),
        })
    })?;
    Ok(Materials { records, textures })
}
