//! A tiny TrueType face built in memory: tests that need a real outline face
//! must run on a clone without the Git LFS fonts.

const UNITS_PER_EM: u16 = 1000;

/// A face with `.notdef` (empty) and one curved glyph per entry of `widths`,
/// numbered from 1. Each glyph is a blob `width` font units wide.
pub fn face(widths: &[i16]) -> Vec<u8> {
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

    let hmtx = [600_u16, 0]
        .iter()
        .cycle()
        .take(usize::from(glyph_count) * 2)
        .flat_map(|value| value.to_be_bytes())
        .collect();

    sfnt(&[
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ])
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

/// The table directory followed by the tables, each padded to four bytes.
fn sfnt(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let count = u16::try_from(tables.len()).expect("few tables");
    let mut font = 0x0001_0000_u32.to_be_bytes().to_vec();
    font.extend(count.to_be_bytes());
    font.extend([0_u8; 6]);
    let mut offset = 12 + 16 * tables.len();
    let mut body = Vec::new();
    for (tag, table) in tables {
        font.extend(*tag);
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
