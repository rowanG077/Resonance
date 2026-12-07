use super::*;

#[test]
fn converter_levels_survive_png_publication_without_filtering() -> Result<()> {
    let levels = vec![
        Pixels::new(3, 2, (0..24).map(|i| i * 7).collect()),
        Pixels::new(1, 1, vec![231, 19, 88, 0]),
    ];
    let bytes = crate::ktx2::encode_levels(3, 2, &payloads(&levels))?;
    let restored = ktx2(&bytes)?;
    assert_eq!(restored, levels);
    for (original, restored) in levels.iter().zip(restored) {
        assert_eq!(&png(&restored.png()?)?, original);
    }
    Ok(())
}

#[test]
fn malformed_dimensions_and_precision_are_rejected() -> Result<()> {
    validate_mip_layout(8192, 8192, 1)?;
    assert!(validate_mip_layout(8192, 8192, 2).is_err());
    assert!(validate_mip_layout(1, MAX_DIMENSION + 1, 1).is_err());
    for (width, bytes) in [(0, 0), (2, 4)] {
        assert!(
            Pixels::new(width, 1, vec![0; bytes]).png().is_err(),
            "width {width}"
        );
    }
    let missing = [
        Pixels::new(4, 4, vec![0; 64]),
        Pixels::new(1, 1, vec![0; 4]),
    ];
    assert!(validate_levels(&missing).is_err());
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes).write_image(
        &[0x12, 0x34],
        1,
        1,
        image::ExtendedColorType::L16,
    )?;
    assert!(
        png(&bytes).is_err(),
        "sixteen-bit replacements must not be silently truncated"
    );
    let valid = Pixels::new(1, 1, vec![1, 2, 3, 4]).png()?;
    assert!(png(&valid[..valid.len() / 2]).is_err());
    Ok(())
}
