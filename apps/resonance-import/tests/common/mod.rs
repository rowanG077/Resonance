use std::{collections::BTreeMap, fs, path::Path};

pub const SUPPLEMENT: [&str; 9] = [
    "EV/sce_084_090.afs",
    "EV/sce_091_100.afs",
    "EV/sce_101_110.afs",
    "EV/sce_111_120.afs",
    "EV/sce_121_132.afs",
    "MOV/as2.h4m",
    "MOV/as3.h4m",
    "MOV/s09.h4m",
    "MOV/s10.h4m",
];

pub fn image(path: &Path, disc: u8, files: &[&str]) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0; 0x18000];
    bytes[..6].copy_from_slice(b"GQSEAF");
    bytes[6] = disc;
    fn word(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    word(&mut bytes, 0x1c, 0xc2339f3d);
    word(&mut bytes, 0x420, 0x3000);
    word(&mut bytes, 0x424, 0x4000);
    word(&mut bytes, 0x3000, 0x100);
    word(&mut bytes, 0x3090, 4);
    let mut groups = BTreeMap::<&str, Vec<&str>>::new();
    for name in files {
        let (group, name) = name.split_once('/').unwrap_or(("", name));
        groups.entry(group).or_default().push(name);
    }
    let mut rows = vec![[0x01000000, 0, 0]];
    let mut names = vec![0];
    for (group, files) in groups {
        let directory = rows.len();
        if !group.is_empty() {
            rows.push([
                0x01000000 | names.len() as u32,
                0,
                (directory + files.len() + 1) as u32,
            ]);
            names.extend_from_slice(group.as_bytes());
            names.push(0);
        }
        for name in files {
            let data = 0x8000 + rows.len() * 4;
            word(&mut bytes, data, rows.len() as u32);
            rows.push([names.len() as u32, data as u32, 4]);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
        }
    }
    rows[0][2] = rows.len() as u32;
    let fst: Vec<u8> = rows
        .into_iter()
        .flatten()
        .flat_map(u32::to_be_bytes)
        .chain(names)
        .collect();
    word(&mut bytes, 0x428, fst.len() as u32);
    word(&mut bytes, 0x42c, fst.len() as u32);
    bytes[0x4000..0x4000 + fst.len()].copy_from_slice(&fst);
    fs::write(path, &bytes)?;
    Ok(bytes)
}
