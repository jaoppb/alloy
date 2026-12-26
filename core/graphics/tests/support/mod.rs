//! A tiny TrueType face built in memory: tests that need a real outline face
//! must run on a clone without the Git LFS fonts.

#![allow(dead_code)] // each test file uses its own part

const UNITS_PER_EM: u16 = 1000;

type Tables = Vec<(&'static [u8; 4], Vec<u8>)>;

/// A face with `.notdef` (empty) and one curved glyph per entry of `widths`,
/// numbered from 1. Each glyph is a blob `width` font units wide.
pub fn face(widths: &[i16]) -> Vec<u8> {
    sfnt(&tables(widths, 600), 0)
}
/// The tables of [`face`], every glyph advancing `advance` font units.
fn tables(widths: &[i16], advance: u16) -> Tables {
    let glyph_count = u16::try_from(widths.len() + 1).expect("few glyphs");
    let mut glyf = Vec::new();
    let mut loca = vec![0_u8; 4];
    for &width in widths {
        glyf.extend(blob(width));
        let end = u16::try_from(glyf.len() / 2).expect("short loca");
        loca.extend(end.to_be_bytes());
    }

    let mut head = vec![0_u8; 54];
    put(&mut head, 0, &0x0001_0000_u32.to_be_bytes());
    put(&mut head, 12, &0x5F0F_3CF5_u32.to_be_bytes());
    put(&mut head, 18, &UNITS_PER_EM.to_be_bytes());

    let mut hhea = vec![0_u8; 36];
    put(&mut hhea, 0, &0x0001_0000_u32.to_be_bytes());
    put(&mut hhea, 4, &800_i16.to_be_bytes());
    put(&mut hhea, 6, &(-200_i16).to_be_bytes());
    put(&mut hhea, 34, &glyph_count.to_be_bytes());

    let mut maxp = 0x0000_5000_u32.to_be_bytes().to_vec();
    maxp.extend(glyph_count.to_be_bytes());

    let hmtx = [advance, 0]
        .iter()
        .cycle()
        .take(usize::from(glyph_count) * 2)
        .flat_map(|value| value.to_be_bytes())
        .collect();

    vec![
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ]
}

/// One simple glyph: four on-curve points joined through four off-curve ones.
fn blob(width: i16) -> Vec<u8> {
    let half = width / 2;
    let points: [(i16, i16, bool); 8] = [
        (half, 0, true),
        (width, 0, false),
        (width, 350, true),
        (width, 700, false),
        (half, 700, true),
        (0, 700, false),
        (0, 350, true),
        (0, 0, false),
    ];
    let mut glyph = Vec::new();
    for value in [1_i16, 0, 0, width, 700] {
        glyph.extend(value.to_be_bytes());
    }
    glyph.extend(7_u16.to_be_bytes()); // last point of the only contour
    glyph.extend(0_u16.to_be_bytes()); // no instructions
    glyph.extend(points.iter().map(|&(_, _, on_curve)| u8::from(on_curve)));
    let mut previous = 0;
    for &(x, _, _) in &points {
        glyph.extend((x - previous).to_be_bytes());
        previous = x;
    }
    previous = 0;
    for &(_, y, _) in &points {
        glyph.extend((y - previous).to_be_bytes());
        previous = y;
    }
    glyph
}

fn put(table: &mut [u8], offset: usize, bytes: &[u8]) {
    table[offset..offset + bytes.len()].copy_from_slice(bytes);
}

/// The table directory followed by the tables, each padded to four bytes, of
/// a face starting `base` bytes into its file.
fn sfnt(tables: &Tables, base: usize) -> Vec<u8> {
    let count = u16::try_from(tables.len()).expect("few tables");
    let mut font = 0x0001_0000_u32.to_be_bytes().to_vec();
    font.extend(count.to_be_bytes());
    font.extend([0_u8; 6]);
    let mut offset = base + 12 + 16 * tables.len();
    let mut body = Vec::new();
    // A directory is sorted by tag, which `ttf-parser` relies on.
    let mut sorted: Vec<_> = tables.iter().collect();
    sorted.sort_by_key(|(tag, _)| **tag);
    for (tag, table) in sorted {
        font.extend(**tag);
        font.extend([0_u8; 4]);
        font.extend(u32::try_from(offset).expect("small").to_be_bytes());
        font.extend(u32::try_from(table.len()).expect("small").to_be_bytes());
        let padded = table.len().next_multiple_of(4);
        body.extend(table);
        body.resize(body.len() + padded - table.len(), 0);
        offset += padded;
    }
    font.extend(body);
    font
}

/// What the index reads of a face, and the one glyph its characters map to.
#[derive(Clone, Copy)]
pub struct Named {
    pub family: &'static str,
    pub weight: u16,
    pub width: u16,
    pub italic: bool,
    pub oblique: bool,
    /// The advance of glyph 1, in font units of 1000: what tells faces apart.
    pub advance: u16,
    pub characters: &'static [char],
    pub weight_axis: Option<(u16, u16)>,
    /// Underline position and thickness, then strike-out position and
    /// thickness, in font units as `post` and `OS/2` count them.
    pub lines: Option<[i16; 4]>,
}

impl Named {
    pub const fn new(family: &'static str, advance: u16) -> Self {
        Self {
            family,
            weight: 400,
            width: 5,
            italic: false,
            oblique: false,
            advance,
            characters: &['a'],
            weight_axis: None,
            lines: None,
        }
    }

    fn tables(self) -> Tables {
        let mut tables = tables(&[500], self.advance);
        tables.push((b"cmap", cmap(self.characters)));
        tables.push((b"name", name(self.family)));
        let mut metrics = os2(self);
        if let Some([position, thickness, strike_position, strike_thickness]) = self.lines {
            let mut post = vec![0_u8; 32];
            put(&mut post, 0, &0x0003_0000_u32.to_be_bytes());
            put(&mut post, 8, &position.to_be_bytes());
            put(&mut post, 10, &thickness.to_be_bytes());
            tables.push((b"post", post));
            put(&mut metrics, 26, &strike_thickness.to_be_bytes());
            put(&mut metrics, 28, &strike_position.to_be_bytes());
        }
        tables.push((b"OS/2", metrics));
        if let Some(axis) = self.weight_axis {
            tables.push((b"fvar", fvar(axis)));
        }
        tables
    }

    pub fn font(self) -> Vec<u8> {
        sfnt(&self.tables(), 0)
    }

    /// The same face without outlines, as a colour-bitmap font has none.
    pub fn without_outlines(self) -> Vec<u8> {
        let mut tables = self.tables();
        tables.retain(|(tag, _)| *tag != b"glyf");
        sfnt(&tables, 0)
    }
}

/// A `.ttc` holding `faces`.
pub fn collection(faces: &[Named]) -> Vec<u8> {
    let count = u32::try_from(faces.len()).expect("few faces");
    let mut file = b"ttcf".to_vec();
    file.extend(0x0001_0000_u32.to_be_bytes());
    file.extend(count.to_be_bytes());
    let header = file.len() + 4 * faces.len();
    let mut bodies = Vec::new();
    for face in faces {
        let base = header + bodies.len();
        file.extend(u32::try_from(base).expect("small").to_be_bytes());
        bodies.extend(sfnt(&face.tables(), base));
    }
    file.extend(bodies);
    file
}

/// A format 12 `cmap` giving every one of `characters` glyph 1.
fn cmap(characters: &[char]) -> Vec<u8> {
    let mut sorted = characters.to_vec();
    sorted.sort_unstable();
    let groups = u32::try_from(sorted.len()).expect("few characters");
    let mut table = Vec::new();
    for value in [0_u16, 1, 3, 10] {
        table.extend(value.to_be_bytes());
    }
    table.extend(12_u32.to_be_bytes());
    table.extend(12_u16.to_be_bytes());
    table.extend(0_u16.to_be_bytes());
    table.extend((16 + 12 * groups).to_be_bytes());
    table.extend(0_u32.to_be_bytes());
    table.extend(groups.to_be_bytes());
    for character in sorted {
        for value in [u32::from(character), u32::from(character), 1] {
            table.extend(value.to_be_bytes());
        }
    }
    table
}

/// A `name` table with `family` as the Windows Unicode family name.
fn name(family: &str) -> Vec<u8> {
    let text: Vec<u8> = family.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let length = u16::try_from(text.len()).expect("short name");
    let mut table = Vec::new();
    for value in [0_u16, 1, 18, 3, 1, 0x409, 1, length, 0] {
        table.extend(value.to_be_bytes());
    }
    table.extend(text);
    table
}

fn os2(face: Named) -> Vec<u8> {
    let mut table = vec![0_u8; 96];
    put(&mut table, 0, &4_u16.to_be_bytes());
    put(&mut table, 4, &face.weight.to_be_bytes());
    put(&mut table, 6, &face.width.to_be_bytes());
    let selection = u16::from(face.italic) | (u16::from(face.oblique) << 9);
    put(&mut table, 62, &selection.to_be_bytes());
    table
}

/// An `fvar` table with one `wght` axis from `minimum` to `maximum`.
fn fvar((minimum, maximum): (u16, u16)) -> Vec<u8> {
    let mut table = Vec::new();
    for value in [1_u16, 0, 16, 2, 1, 20, 0, 8] {
        table.extend(value.to_be_bytes());
    }
    table.extend(*b"wght");
    for value in [minimum, minimum, maximum] {
        table.extend((u32::from(value) << 16).to_be_bytes());
    }
    table.extend([0_u8; 4]);
    table
}
