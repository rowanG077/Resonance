//! Material/image bindings needed by the common GC material pass.
use super::*;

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
        self.records
            .iter()
            .map(|m| [1., 1., 1., m.opacity])
            .collect()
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
    let records = source.table(section + 24, 40)?;
    let assignments = source.table(section + 32, 6)?;
    let states = source.table(section + 40, 20)?;
    let textures = source.table(section + 72, 8)?;
    ensure!(
        records.count == states.count,
        "material state count mismatch"
    );
    let slots = assignments.read(|at| {
        let texture = source.half(at + 2)?;
        ensure!(
            usize::from(texture) < textures.count,
            "material texture out of bounds"
        );
        Ok(Slot {
            kind: source.half(at)?,
            texture,
        })
    })?;
    let records = (0..records.count)
        .map(|i| {
            let at = records.at(i);
            let count = source.half(at + 8)? as usize;
            let first = source.half(at + 12)? as usize;
            ensure!(count <= 8, "too many material texture stages");
            let shader = source.signed(at + 18)?;
            let parameter = if shader == 0 {
                None
            } else {
                let parameters = source.table(at + 32, 4)?;
                ensure!(parameters.count >= 5, "missing material parameter binding");
                Some(source.word(parameters.at(4))? as usize)
            };
            // Steam selects its pixel shader by texture count and the state
            // table's key (0x601493, 0x5fefbc). ModelSymphonia programs 203/204
            // use separate channels. The same slot kinds also occur on 205/206,
            // which multiply RGB and have a different key.
            let pixel_key = if shader == 3 {
                let key = source.table(states.at(i) + 8, 4)?;
                (key.count == 4)
                    .then(|| source.words(key.start))
                    .transpose()?
            } else {
                None
            };
            Ok(Material {
                name: source.name(states.at(i) + 16)?,
                variation_flags: source.half(at + 4)?,
                outline: true,
                parameter,
                opacity: 1.,
                alpha_test: [4, 0],
                separate_alpha: count == 2 && pixel_key == Some([0, 2, 0, 0]),
                additive_light: count <= 1 && pixel_key == Some([1, 0, 0, 0]),
                textures: slots
                    .get(first..first + count)
                    .context("material textures exceed directory")?
                    .to_vec(),
                ..Default::default()
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let textures = textures.read(|at| {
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
