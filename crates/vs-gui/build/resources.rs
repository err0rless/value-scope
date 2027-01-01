//! Writes what Windows shows of a program file, its icon and its name, as a compiled
//! resource file (.res). The linker takes that as it is, so no resource compiler is needed.

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const VERSION: u16 = 16;
/// Korean, and UTF-16.
const LANGUAGE: u16 = 0x0412;
const CODE_PAGE: u16 = 1200;

/// The resources of a program. `icon` paints it in a size as rows of RGBA pixels.
pub fn compile(
    name: &str,
    file: &str,
    version: [u16; 3],
    sizes: &[u16],
    icon: impl Fn(u16) -> Vec<u8>,
) -> Vec<u8> {
    // An empty entry tells the format from its predecessor.
    let mut all = Vec::new();
    add(&mut all, 0, 0, &[]);
    let mut group = words(&[0, 1, sizes.len() as u16]);
    for (&size, id) in sizes.iter().zip(1_u16..) {
        let image = bitmap(size, &icon(size));
        // 256 is written as 0.
        group.extend([size as u8, size as u8, 0, 0]);
        group.extend(words(&[1, 32]));
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        add(&mut all, ICON, id, &image);
    }
    add(&mut all, ICON_GROUP, 1, &group);
    add(&mut all, VERSION, 1, &about(name, file, version));
    all
}

fn add(all: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    let is_real = kind != 0;
    all.extend((data.len() as u32).to_le_bytes());
    all.extend(32_u32.to_le_bytes());
    all.extend(words(&[0xffff, kind, 0xffff, id]));
    all.extend(0_u32.to_le_bytes());
    // The flags have had no meaning since the 16-bit Windows.
    all.extend(words(&[0, if is_real { LANGUAGE } else { 0 }]));
    all.extend([0; 8]);
    all.extend(data);
    align(all);
}

fn bitmap(size: u16, rgba: &[u8]) -> Vec<u8> {
    let size = u32::from(size);
    let mut data = Vec::new();
    // The mask below the picture counts as well.
    for value in [40, size, size * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        data.extend(value.to_le_bytes());
    }
    for row in rgba.chunks_exact(size as usize * 4).rev() {
        for pixel in row.chunks_exact(4) {
            data.extend([pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }
    // The picture has its own transparency, so nothing is masked.
    let mask = size.div_ceil(32) * 4 * size;
    data.resize(data.len() + mask as usize, 0);
    data
}

fn about(name: &str, file: &str, [major, minor, patch]: [u16; 3]) -> Vec<u8> {
    let high = u32::from(major) << 16 | u32::from(minor);
    let low = u32::from(patch) << 16;
    let numbers = [
        0xfeef_04bd,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3f,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ];
    let numbers: Vec<u8> = numbers.into_iter().flat_map(u32::to_le_bytes).collect();
    let version = format!("{major}.{minor}.{patch}");
    let texts = [
        ("FileDescription", name),
        ("FileVersion", &version),
        ("InternalName", name),
        ("OriginalFilename", file),
        ("ProductName", name),
        ("ProductVersion", &version),
    ];
    let texts = texts.map(|(key, text)| {
        let text = wide(text);
        block(key, true, text.len() / 2, &text, &[])
    });
    let table = block(
        &format!("{LANGUAGE:04x}{CODE_PAGE:04x}"),
        true,
        0,
        &[],
        &texts,
    );
    let translation = words(&[LANGUAGE, CODE_PAGE]);
    let translation = block("Translation", false, translation.len(), &translation, &[]);
    let parts = [
        block("StringFileInfo", true, 0, &[], &[table]),
        block("VarFileInfo", true, 0, &[], &[translation]),
    ];
    block("VS_VERSION_INFO", false, numbers.len(), &numbers, &parts)
}

/// A named value with others below it. The length of a text counts in characters.
fn block(key: &str, is_text: bool, length: usize, value: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
    let mut data = words(&[0, length as u16, is_text.into()]);
    data.extend(wide(key));
    align(&mut data);
    data.extend(value);
    for part in parts {
        align(&mut data);
        data.extend(part);
    }
    let length = data.len() as u16;
    data[..2].copy_from_slice(&length.to_le_bytes());
    data
}

fn words(values: &[u16]) -> Vec<u8> {
    values.iter().copied().flat_map(u16::to_le_bytes).collect()
}

fn wide(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    words(&units)
}

fn align(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}
