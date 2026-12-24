//! 在系统字体目录里找界面字体。按“西文在前、中文在后”排成回退链，缺字时依次往后找。

use std::sync::OnceLock;

use ab_glyph::{Font, FontVec, GlyphId};

/// 字体文件与它在合集（`.ttc`）中的序号。
type Source = (&'static str, u32);

/// 各平台的候选放在一起：只有本机存在的文件才会被读取。每一行取第一个能用的。
const REGULAR: &[&[Source]] = &[
    &[
        ("/System/Library/Fonts/SFNS.ttf", 0),
        ("/System/Library/Fonts/Helvetica.ttc", 0),
        ("/system/fonts/Roboto-Regular.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
    ],
    &[
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("/system/fonts/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ("C:/Windows/Fonts/msyh.ttc", 0),
    ],
];
const BOLD: &[&[Source]] = &[
    &[
        ("/System/Library/Fonts/Helvetica.ttc", 1),
        ("/system/fonts/Roboto-Bold.ttf", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
    ],
    &[
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 2),
        ("/system/fonts/NotoSansCJK-Bold.ttc", 2),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc", 2),
        ("C:/Windows/Fonts/msyhbd.ttc", 0),
    ],
];
const MONO: &[&[Source]] = &[&[
    ("/System/Library/Fonts/Menlo.ttc", 0),
    ("/system/fonts/DroidSansMono.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 0),
    ("C:/Windows/Fonts/consola.ttf", 0),
]];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Regular,
    Bold,
    Mono,
}

pub struct Face {
    pub font: FontVec,
    pub bold: bool,
}

fn load(rows: &[&[Source]], bold: bool) -> Vec<Face> {
    let open = |&(path, index): &Source| {
        let data = std::fs::read(path).ok()?;
        FontVec::try_from_vec_and_index(data, index).ok()
    };
    rows.iter()
        .filter_map(|row| row.iter().find_map(open))
        .map(|font| Face { font, bold })
        .collect()
}

fn regular() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| load(REGULAR, false))
}

fn bold() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| load(BOLD, true))
}

fn mono() -> &'static [Face] {
    static FACES: OnceLock<Vec<Face>> = OnceLock::new();
    FACES.get_or_init(|| load(MONO, false))
}

/// 某种用途的回退链；常规字体总在最后兜底。字体只在第一次用到时读入。
pub fn chain(role: Role) -> Vec<&'static Face> {
    let first: &[Face] = match role {
        Role::Regular => &[],
        Role::Bold => bold(),
        Role::Mono => mono(),
    };
    first.iter().chain(regular()).collect()
}

/// 找到能显示这个字的字体；都没有时用第一个字体的缺字框。
pub fn pick(chain: &[&'static Face], ch: char) -> Option<(&'static Face, GlyphId)> {
    chain
        .iter()
        .map(|face| (*face, face.font.glyph_id(ch)))
        .find(|(_, id)| id.0 != 0)
        .or_else(|| chain.first().map(|face| (*face, GlyphId(0))))
}
