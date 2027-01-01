use super::*;
use crate::prelude::map_rows;
use crate::{battle_fixtures::native_row, tests::rejects_native};
use resonance_content::observe;

fn resource(width: u32, height: u32, mips: u32, format: &[u8; 4], pixels: &[u8]) -> Vec<u8> {
    let flags = 0x1007u32 | if mips > 1 { 0x20000 } else { 0 };
    let mut bytes = native_row!(132; 8 => 124u32, 12 => flags, 16 => height, 20 => width,
        32 => mips, 80 => 32u32, 84 => 4u32, 112 => 0x1000u32)
    .to_vec();
    bytes[4..8].copy_from_slice(b"DDS ");
    bytes[88..92].copy_from_slice(format);
    bytes.extend_from_slice(pixels);
    let length = bytes.len() as u32 - 4;
    bytes[..4].copy_from_slice(&length.to_le_bytes());
    bytes
}

fn color(first: u16, second: u16, indices: u32) -> Vec<u8> {
    native_row!(8; 0 => first, 2 => second, 4 => indices).to_vec()
}

#[test]
fn descriptor_binds_its_own_payload_and_requires_matching_image_dimensions() -> Result<()> {
    let mut bytes = b"DPDF".to_vec();
    bytes.extend(
        [24u32, 1, 200, 0x00040300, 0x00010004, 0, 4]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    bytes.extend(b"Own_Image.totexp_p\0");
    let descriptor = Descriptor::read(&bytes)?;
    assert_eq!(descriptor.payload, "Own_Image.totexp_p");
    assert_eq!(descriptor.size, [4, 4]);
    let pixels = resource(4, 4, 1, b"DXT1", &color(0xf800, 0, 0));
    let expected = dds::steam(&pixels, descriptor.size)?.collect::<Vec<_>>();
    let mut single = bytes.clone();
    single[16..18].copy_from_slice(&0x100u16.to_le_bytes());
    let single = Descriptor::read(&single)?;
    assert_eq!(single.payload, descriptor.payload);
    let decoded = dds::steam(&pixels, single.size)?.collect::<Vec<_>>();
    observe!(decoded.len() => 1, lossless(&decoded)? => lossless(&expected)?);
    let wrong = resource(8, 4, 1, b"DXT1", &[0; 16]);
    assert!(dds::steam(&wrong, descriptor.size).is_err());
    rejects_native!(bytes, Descriptor::read, [bytes.len()-1];
        8 => 2u32, 12 => 201u32, 16 => 0u32, 20 => 0x00020004u32, 24 => 1u32,
    );
    Ok(())
}

fn round_trip(decoded: &[Pixels]) -> Result<()> {
    let encoded = lossless(decoded)?;
    assert_eq!(resonance_formats::texture::ktx2(&encoded)?, decoded);
    Ok(())
}

#[test]
fn bc1_keeps_transparency_block_order_and_authored_partial_mips() -> Result<()> {
    let red = color(0xf800, 0x001f, 0xe4e4e4e4);
    let transparent = color(0x001f, 0xf800, 0xe4e4e4e4);
    // Three distinct mip levels. The final 2x1 image still occupies one block.
    let pixels = [red.clone(), transparent.clone(), transparent, red].concat();
    let decoded = dds::steam(&resource(8, 4, 3, b"DXT1", &pixels), [8, 4])?.collect::<Vec<_>>();
    observe!(map_rows(&decoded, |p| (p.width, p.height)) => [(8, 4), (4, 2), (2, 1)]);
    let base = &decoded[0].rgba;
    observe!(
        &base[..16] => &[ 255, 0, 0, 255, 0, 0, 255, 255, 170, 0, 85, 255, 85, 0, 170, 255 ],
        &base[16..32] => &[0, 0, 255, 255, 255, 0, 0, 255, 127, 0, 127, 255, 0, 0, 0, 0],
        &base[..32] => &base[32..64],
        &decoded[1].rgba[12..16] => &[0, 0, 0, 0],
        decoded[2].rgba => [255, 0, 0, 255, 0, 0, 255, 255],
    );
    round_trip(&decoded)
}

fn alpha(format: &[u8; 4], mips: u32, mut block: Vec<u8>, values: [u8; 16]) -> Result<()> {
    // Ascending endpoints must still select four colors, even at zero alpha.
    block.extend(color(0x001f, 0xf800, u32::MAX));
    let decoded = dds::steam(&resource(4, 4, mips, format, &block), [4, 4])?.collect::<Vec<_>>();
    for (i, pixel) in decoded[0].rgba.chunks_exact(4).enumerate() {
        assert_eq!(pixel, [170, 0, 85, values[i]], "pixel {i} of {format:?}");
    }
    round_trip(&decoded)
}

#[test]
fn bc2_uses_explicit_alpha_without_bc1_transparency_or_premultiplication() -> Result<()> {
    let block = 0xfedcba9876543210u64.to_le_bytes().to_vec();
    alpha(b"DXT3", 0, block, std::array::from_fn(|i| i as u8 * 17))
}

#[test]
fn bc3_keeps_both_alpha_interpolation_modes_and_pixel_positions() -> Result<()> {
    let indices = (0..16).fold(0u64, |v, i| v | ((i % 8) << (3 * i)));
    for (first, second, expected) in [
        (255, 0, [255, 0, 219, 182, 146, 109, 73, 36]),
        (0, 255, [0, 255, 51, 102, 153, 204, 0, 255]),
        (100, 100, [100, 100, 100, 100, 100, 100, 0, 255]),
    ] {
        let mut block = vec![first, second];
        block.extend(&indices.to_le_bytes()[..6]);
        alpha(b"DXT5", 1, block, std::array::from_fn(|i| expected[i % 8]))?;
    }
    Ok(())
}

#[test]
fn dds_rejects_bad_extents_formats_and_surface_counts_before_decode() -> Result<()> {
    let bytes = resource(4, 4, 1, b"DXT1", &color(0xf800, 0, 0));
    let decode = |bytes: &[u8]| dds::steam(bytes, [4, 4]).map(drop);
    rejects_native!(bytes, decode, 0..bytes.len();
        0 => 1u32, 8 => 128u32, 12 => 0u32, 16 => 0u32,
        20 => u32::MAX, 28 => 1u32, 32 => 2u32, 80 => 0u32, 84 => 0u32,
        88 => u32::from_le_bytes(*b"DX10"), 88 => u32::from_le_bytes(*b"DXT2"),
        92 => 32u32, 112 => 0u32, 116 => 0x200u32,
    );
    assert!(decode(&resource(4, 4, 4, b"DXT1", &[0; 32])).is_err());
    assert!(decode(&resource(4, 4, 1, b"DXT1", &[0; 16])).is_err());
    let mut bad = bytes;
    native_row!(mut bad; 12 => 0x81007u32, 24 => 7u32);
    assert!(decode(&bad).is_err());
    Ok(())
}
