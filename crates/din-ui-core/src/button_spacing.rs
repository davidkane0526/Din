//! 按钮间距推导层：间距不写死像素，而是由内容实测反推。
//!
//! 四条规则（数值取 Din 现有密度，不套用外部示例值）：
//! 01 按内容定宽：文字中英文都实测，宽度 = 字宽 + 左右留白（不小于设计稿 base）；
//!    通栏布局不走这里，保持原样。
//! 02 量出文字自带空白：上下内边距 = 目标视觉留白 − 行盒内字形固有空白，上下分别算
//!    （固有空白由文字层按字体 metrics 给出，见 [`crate::text::line_blank`]）。
//! 03 左右跟着字号变化：左右留白与图文间距都是字号的倍数（em），字号变大按比例跟上。
//! 04 单独量图标轮廓：图文间距按图标实际墨迹边缘算，不按图标盒算
//!    （墨迹范围由 [`measure_ink_bounds`] 离屏渲染扫描得到，换图标自动保持视觉间距）。
//!
//! 密度分三档，倍数由改造前 Din 现有数值反推（逻辑 px，scale=1）：
//! - Compact：样式弹层/popover 行（13 字号、行高 28）、样式条 pill（11.5 字号、左右各 7）；
//! - Regular：设置按钮（14 字号、高 34、左右各 12）、工具栏菜单（13 字号、图文约 7.5）；
//! - Comfortable：设置分段（14 字号、左右各 14）、历史按钮（14 字号、高 36）、侧栏（图文 11）。
//!   因此推导出的尺寸与改造前基本一致，偏差在 ±1px 量级（见各函数测试）。

use crate::surface::Surface;
use crate::text::{
    font_size_logical, ink_center_correction, line_blank, measure_text_width, TextStyle,
};
use din_core::Rgba;

/// 间距密度档位：同一档内所有留白都由字号推导，换字号自动联动。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadDensity {
    Compact,
    Regular,
    Comfortable,
}

impl PadDensity {
    /// 左右单侧留白（em）。反推：Compact 7/11.5≈0.61，Regular 12/14≈0.86，
    /// Comfortable 14/14=1.0。
    pub fn pad_x_em(self) -> f32 {
        match self {
            Self::Compact => 0.61,
            Self::Regular => 0.86,
            Self::Comfortable => 1.0,
        }
    }

    /// 上下单侧目标视觉留白（em，含文字固有空白）。
    /// 反推：Compact 行高 28/13 字号、Regular 高 34/14、Comfortable 高 36/14，
    /// 扣除约 0.88em 字形墨迹高后单侧分别约 0.64/0.78/0.85em。
    pub fn pad_y_visual_em(self) -> f32 {
        match self {
            Self::Compact => 0.64,
            Self::Regular => 0.78,
            Self::Comfortable => 0.85,
        }
    }

    /// 图文视觉间距（em，图标墨迹边缘到文字）。
    /// 反推：popup_menu 约 7/14=0.5，工具栏菜单约 7.5/13≈0.58，侧栏 11/14≈0.79。
    pub fn icon_gap_em(self) -> f32 {
        match self {
            Self::Compact => 0.5,
            Self::Regular => 0.58,
            Self::Comfortable => 0.79,
        }
    }
}

/// 左右单侧留白（物理 px）：字号的函数，DPI 缩放时与字号同比例。
pub fn pad_x(style: TextStyle, density: PadDensity, scale: f32) -> i32 {
    let s = scale.clamp(1.0, 3.0);
    (font_size_logical(style) * density.pad_x_em() * s).round() as i32
}

/// 胶囊提示单侧留白（物理 px）：胶囊比按钮更宽松，
/// 倍数由改造前 toast 胶囊反推（14 字号单侧 22，约 1.57em）。
pub fn capsule_pad_x(style: TextStyle, scale: f32) -> i32 {
    let s = scale.clamp(1.0, 3.0);
    (font_size_logical(style) * 1.57 * s).round() as i32
}

/// 图文视觉间距（物理 px）：字号的函数。
pub fn icon_gap(style: TextStyle, density: PadDensity, scale: f32) -> i32 {
    let s = scale.clamp(1.0, 3.0);
    (font_size_logical(style) * density.icon_gap_em() * s).round() as i32
}

/// 上下内边距（物理 px）：目标视觉留白减去文字固有空白，上下分别算。
/// 固有空白已超过目标时内边距为 0（不把文字挤出按钮）。
pub fn vertical_pads(style: TextStyle, density: PadDensity, scale: f32) -> (i32, i32) {
    let s = scale.clamp(1.0, 3.0);
    let target = font_size_logical(style) * density.pad_y_visual_em() * s;
    let (blank_top, blank_bottom) = line_blank(style, s);
    (
        (target - blank_top).max(0.0).round() as i32,
        (target - blank_bottom).max(0.0).round() as i32,
    )
}

/// 按目标视觉留白推导的单行高度（物理 px）：行盒高 + 上下内边距，
/// 内边距 = 目标视觉留白 − 固有空白、上下分别算（规则 02）。
/// 行盒高 = 字形墨迹高 + 上下固有空白，由文字层 metrics 推导（见 `line_blank` 文档）。
pub fn height_with_visual_pad(style: TextStyle, pad_y_visual_em: f32, scale: f32) -> i32 {
    let s = scale.clamp(1.0, 3.0);
    let target = font_size_logical(style) * pad_y_visual_em * s;
    let (blank_top, blank_bottom) = line_blank(style, s);
    let pad_top = (target - blank_top).max(0.0).round() as i32;
    let pad_bottom = (target - blank_bottom).max(0.0).round() as i32;
    // 行盒高反推：墨迹高 ≈ 字号×0.88（代表字形，见 text::line_blank），
    // 行盒 = 墨迹 + 上下固有空白。
    let ink_h = font_size_logical(style) * crate::text::GLYPH_INK_HEIGHT_EM * s;
    (ink_h + blank_top + blank_bottom).round() as i32 + pad_top + pad_bottom
}

/// 按钮高度（物理 px）：按密度档位的目标视觉留白推导。
pub fn button_height(style: TextStyle, density: PadDensity, scale: f32) -> i32 {
    height_with_visual_pad(style, density.pad_y_visual_em(), scale)
}

/// 胶囊提示高度（物理 px）：胶囊比按钮更宽松，上下目标视觉留白约 1.06em，
/// 由改造前 toast 胶囊反推（14 字号高 42，扣除约 0.88em 墨迹高后单侧约 1.06em）。
pub fn capsule_height(style: TextStyle, scale: f32) -> i32 {
    height_with_visual_pad(style, 1.06, scale)
}

/// 墨迹中心校正偏移的模型值（物理 px）：文字层按行盒段落居中绘制，
/// 代表字形墨迹中心相对行盒中心偏 (blank_top − blank_bottom) / 2，
/// 把文字矩形反向平移 (blank_bottom − blank_top) / 2 即对齐（规则 02）。
///
/// 注意这只是代表字形模型：真实字体 metrics 与具体文案（全角标点等）
/// 可让实际偏移差出 1px 且方向相反（beta.17 tooltip 实测墨迹偏下约
/// 1px，模型却给出 +0.26px 下移、取整为 0）。绘制侧应优先用
/// [`ink_center_dy`] 的实测墨迹校正，本函数只作量不到时的回退。
pub fn ink_center_offset(style: TextStyle, scale: f32) -> f32 {
    let s = scale.clamp(1.0, 3.0);
    let (blank_top, blank_bottom) = line_blank(style, s);
    (blank_bottom - blank_top) * 0.5
}

/// 绘制侧墨迹中心校正（整数物理 px）：优先按文案实测墨迹上下界
/// （见 `text::ink_center_correction`，带缓存），量不到时回退代表字形
/// 模型 [`ink_center_offset`]。取最接近居中的整数平移，残差 ≤0.5px；
/// 实测偏移达到半像素时校正非零，不再被模型小量取整吃掉。
pub fn ink_center_dy(text: &str, style: TextStyle, scale: f32, box_height: i32) -> i32 {
    let correction = ink_center_correction(text, style, scale, box_height);
    let dy = correction
        .unwrap_or_else(|| ink_center_offset(style, scale))
        .round() as i32;
    if let Ok(dir) = std::env::var("DIN_UI_SNAPSHOT_DIR") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{dir}/inkdy.txt"))
        {
            let _ = writeln!(f, "INKDY text={text} style={style:?} scale={scale} box={box_height} corr={correction:?} dy={dy}");
        }
    }
    dy
}

/// 按内容定宽（物理 px）：中英文都实测全部候选文字，取最宽 + 左右留白，
/// 不小于设计稿 `min_w`（base）。状态切换传全部候选，宽度不跳动。
pub fn text_button_width(
    labels: &[&str],
    style: TextStyle,
    density: PadDensity,
    scale: f32,
    min_w: i32,
) -> i32 {
    let text_w = labels
        .iter()
        .map(|l| measure_text_width(l, style, scale).ceil() as i32)
        .max()
        .unwrap_or(0);
    min_w.max(text_w + pad_x(style, density, scale) * 2)
}

/// 图标墨迹范围：相对图标盒的比例坐标（0..1，盒为正方形、图标居中绘制）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkBounds {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl InkBounds {
    /// 墨迹占满图标盒（量不到时的保守回退：间距按盒算，不会压字）。
    pub const FULL: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };

    /// 墨迹左右内缩（物理 px）：盒边缘到墨迹边缘的空白。
    pub fn inset_x(self, box_px: f32) -> (f32, f32) {
        (self.left * box_px, (1.0 - self.right) * box_px)
    }
}

/// 离屏渲染一个图标并扫描 alpha，量出实际墨迹范围。
/// `draw` 在 96×96 透明画布中心按盒边长 96 绘制图标（与正式绘制同比例放大，
/// 扫描精度约 1/96 盒宽）。布局热路径不要反复调用：调用方应缓存结果，
/// 图标定义变更后重新测量即自动适配（规则 04）。
pub fn measure_ink_bounds(draw: impl Fn(&mut Surface<'_>, f32, f32, f32)) -> InkBounds {
    const BOX: usize = 96;
    let mut buf = vec![0u8; BOX * BOX * 4];
    {
        let mut surface = Surface::new(BOX, BOX, &mut buf);
        surface.clear_transparent();
        draw(&mut surface, BOX as f32 * 0.5, BOX as f32 * 0.5, BOX as f32);
    }
    ink_bounds_from_alpha(&buf, BOX, BOX)
}

/// 从 BGRA 缓冲扫描墨迹范围（alpha > 8 视为有墨），返回比例坐标。
pub fn ink_bounds_from_alpha(bgra: &[u8], width: usize, height: usize) -> InkBounds {
    let (mut min_x, mut min_y) = (width, height);
    let (mut max_x, mut max_y) = (0usize, 0usize);
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            if bgra[(y * width + x) * 4 + 3] > 8 {
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return InkBounds::FULL;
    }
    InkBounds {
        left: min_x as f32 / width as f32,
        top: min_y as f32 / height as f32,
        right: (max_x + 1) as f32 / width as f32,
        bottom: (max_y + 1) as f32 / height as f32,
    }
}

/// 图文行布局偏移（相对行左边缘，物理 px）：
/// 图标墨迹左边缘落在 `pad_x` 处，文字左边缘落在图标墨迹右边缘 + 图文间距处。
/// 返回 (图标中心 x, 文字 x)。图标盒可以伸出行外（墨迹内缩大时），
/// 命中范围仍是整行矩形，不受影响。
pub fn icon_text_offsets(
    ink: InkBounds,
    box_px: f32,
    style: TextStyle,
    density: PadDensity,
    scale: f32,
) -> (f32, i32) {
    let (inset_left, inset_right) = ink.inset_x(box_px);
    let icon_cx = pad_x(style, density, scale) as f32 - inset_left + box_px * 0.5;
    let label_x = pad_x(style, density, scale)
        + (box_px - inset_left - inset_right).round() as i32
        + icon_gap(style, density, scale);
    (icon_cx, label_x)
}

/// 图文行内容宽度（物理 px）：左留白 + 图标墨迹宽 + 图文间距 + 字宽 + 右留白。
pub fn icon_text_width(
    ink: InkBounds,
    box_px: f32,
    label: &str,
    style: TextStyle,
    density: PadDensity,
    scale: f32,
) -> i32 {
    let (inset_left, inset_right) = ink.inset_x(box_px);
    let ink_w = (box_px - inset_left - inset_right).round() as i32;
    pad_x(style, density, scale) * 2
        + ink_w
        + icon_gap(style, density, scale)
        + measure_text_width(label, style, scale).ceil() as i32
}

/// 纯图标钮的墨迹留白（物理 px，左/右）：统一钮尺寸不变，
/// 用它核对各图标视觉留白是否一致（规则 04 的可计算性）。
pub fn icon_button_ink_margins(ink: InkBounds, box_px: f32, btn_size: i32) -> (f32, f32) {
    let (inset_left, inset_right) = ink.inset_x(box_px);
    let box_margin = (btn_size as f32 - box_px) * 0.5;
    (box_margin + inset_left, box_margin + inset_right)
}

/// 带缓存的墨迹测量：同一图标只量一次（布局/绘制热路径可直接调用）。
/// `key` 须能唯一标识图标（如 `format!("{action:?}")`）；图标定义变更后
/// 进程重启即重新测量，视觉间距自动跟随新轮廓。
pub fn cached_ink_bounds(key: &str, draw: impl Fn(&mut Surface<'_>, f32, f32, f32)) -> InkBounds {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, InkBounds>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(&ink) = map.get(key) {
            return ink;
        }
    }
    let ink = measure_ink_bounds(draw);
    if let Ok(mut map) = cache.lock() {
        map.insert(key.to_string(), ink);
    }
    ink
}

/// 供离屏测量用的不透明色（墨迹扫描只看 alpha）。
pub const INK_PROBE_COLOR: Rgba = Rgba::new(0, 0, 0, 0xFF);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_x_scales_with_font_size() {
        // 规则 03：同档位下字号越大左右留白越大，比例恒定。
        let caption = pad_x(TextStyle::UiCaption, PadDensity::Regular, 1.0);
        let body = pad_x(TextStyle::UiBody, PadDensity::Regular, 1.0);
        let title = pad_x(TextStyle::UiTitle, PadDensity::Regular, 1.0);
        assert!(caption < body && body < title, "{caption} {body} {title}");
        // 反推锚点：设置按钮 14 字号 Regular 左右各 12，与改造前一致。
        assert_eq!(body, 12);
        // 分段 Comfortable 14 字号左右各 14；样式 pill Compact 11.5 字号左右各 7。
        assert_eq!(pad_x(TextStyle::UiBody, PadDensity::Comfortable, 1.0), 14);
        assert_eq!(pad_x(TextStyle::UiCaption, PadDensity::Compact, 1.0), 7);
        // DPI 缩放与字号同比例。
        assert_eq!(pad_x(TextStyle::UiBody, PadDensity::Regular, 2.0), 24);
    }

    #[test]
    fn button_height_matches_existing_density() {
        // 规则 02：高度由行盒+固有空白反推，与改造前固定高偏差 ≤1px。
        // 设置按钮 34、历史按钮 36、popover 行 28、翻译复制钮 28。
        let cases = [
            (TextStyle::UiBodySemibold, PadDensity::Regular, 34),
            (TextStyle::UiBody, PadDensity::Comfortable, 36),
            (TextStyle::UiSemibold, PadDensity::Compact, 28),
            (TextStyle::UiRegular, PadDensity::Compact, 28),
        ];
        for (style, density, old) in cases {
            let h = button_height(style, density, 1.0);
            assert!(
                (h - old).abs() <= 1,
                "{style:?} {density:?}: {h} vs old {old}"
            );
        }
    }

    #[test]
    fn vertical_pads_deduct_intrinsic_blank_separately() {
        // 上下固有空白不同，内边距应分别扣除：下方空白大则下内边距小。
        let (top, bottom) = vertical_pads(TextStyle::UiBody, PadDensity::Regular, 1.0);
        let (blank_top, blank_bottom) = line_blank(TextStyle::UiBody, 1.0);
        // 固有空白大的一侧内边距小（方向随字体而定，补偿关系恒定）。
        if (blank_bottom - blank_top).abs() > 1.0 {
            assert_eq!(
                bottom < top,
                blank_bottom > blank_top,
                "pads {top} {bottom}"
            );
        }
        // 视觉留白（内边距+固有空白）上下一致（±1 取整）。
        let visual_top = top as f32 + blank_top;
        let visual_bottom = bottom as f32 + blank_bottom;
        assert!((visual_top - visual_bottom).abs() <= 1.0);
    }

    #[test]
    fn text_button_width_measures_chinese_too() {
        // 规则 01：中文也实测——长文案撑宽，短文案保持 base。
        let short = text_button_width(&["刷新"], TextStyle::UiBody, PadDensity::Regular, 1.0, 76);
        assert_eq!(short, 76);
        let long = text_button_width(
            &["恢复默认色板设置"],
            TextStyle::UiBody,
            PadDensity::Regular,
            1.0,
            76,
        );
        assert!(long > 76, "long={long}");
        // 宽度 = 字宽 + 左右留白（留白随字号，见 pad_x 测试）。
        let w = text_button_width(
            &["另存为 PNG"],
            TextStyle::UiBody,
            PadDensity::Regular,
            1.0,
            0,
        );
        let text_w = measure_text_width("另存为 PNG", TextStyle::UiBody, 1.0).ceil() as i32;
        assert_eq!(w, text_w + 24);
    }

    #[test]
    fn ink_bounds_scan_and_icon_text_offsets() {
        // 规则 04：墨迹只占盒中间一半时，图文间距按墨迹边缘算。
        let mut buf = vec![0u8; 96 * 96 * 4];
        for y in 24..72 {
            for x in 24..72 {
                buf[(y * 96 + x) * 4 + 3] = 255;
            }
        }
        let ink = ink_bounds_from_alpha(&buf, 96, 96);
        assert!((ink.left - 0.25).abs() < 0.01 && (ink.right - 0.75).abs() < 0.01);
        // 空图标回退占满盒。
        assert_eq!(ink_bounds_from_alpha(&[0u8; 16], 2, 2), InkBounds::FULL);

        let box_px = 18.0;
        let (icon_cx, label_x) =
            icon_text_offsets(ink, box_px, TextStyle::UiBody, PadDensity::Regular, 1.0);
        // 墨迹左边缘 = pad_x(12)，墨迹宽 9，图文间距 = round(14*0.58)=8。
        assert!(
            (icon_cx - box_px * 0.5 + 4.5 - 12.0).abs() < 0.01,
            "cx={icon_cx}"
        );
        assert_eq!(label_x, 12 + 9 + 8);
        // 换成占满盒的图标，文字位置随墨迹右边缘右移，视觉间距不变。
        let (_, label_full) = icon_text_offsets(
            InkBounds::FULL,
            box_px,
            TextStyle::UiBody,
            PadDensity::Regular,
            1.0,
        );
        assert_eq!(label_full, 12 + 18 + 8);
    }

    #[test]
    fn capsule_height_and_ink_center_offset() {
        // 胶囊高度由视觉留白推导，与改造前写死 42 偏差 ≤1px（14 字号）。
        let h = capsule_height(TextStyle::UiBodySemibold, 1.0);
        assert!((h - 42).abs() <= 1, "capsule h={h}");
        // 墨迹中心校正：平移后墨迹中心与行盒中心对齐（方向由固有空白差决定）。
        for style in [
            TextStyle::UiRegular,
            TextStyle::UiCaption,
            TextStyle::UiBody,
        ] {
            let (blank_top, blank_bottom) = line_blank(style, 1.0);
            let offset = ink_center_offset(style, 1.0);
            assert!((offset * 2.0 - (blank_bottom - blank_top)).abs() < 0.01);
            assert!(offset.abs() < 2.0, "{style:?} offset={offset}");
        }
        // tooltip 徽标高：目标视觉留白 0.30em 反推改造前 17（11.5 字号）。
        let key_h = height_with_visual_pad(TextStyle::UiCaption, 0.30, 1.0);
        assert!((key_h - 17).abs() <= 1, "key_h={key_h}");
    }

    #[test]
    fn ink_center_dy_measured_nonzero_each_scale() {
        // beta.17 回归：模型校正量在 scale=1 时取整为 0、方向还与实测
        // 相反，tooltip 墨迹中心偏下约 1px。实测校正整数平移后墨迹
        // 中心残差 ≤0.5px；方向随字体而定（雅黑偏下需上移，文泉驿
        // 本就接近居中）。Windows/雅黑 scale=1 必须非零向上（beta.17
        // 回归点）；其他 scale 条高奇偶不同，墨迹行留白可能本就对称
        // （如 125% 条高 36、留白 10/10），只要求不向下校正。
        let cases = [
            (
                "描边：点一下或按住滑过几块，滚轮换层",
                TextStyle::UiRegular,
                PadDensity::Compact,
            ),
            (
                "Outline: click or drag across regions, scroll to change layer",
                TextStyle::UiRegular,
                PadDensity::Compact,
            ),
        ];
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for (text, style, density) in cases {
                let box_h = button_height(style, density, scale);
                let correction =
                    ink_center_correction(text, style, scale, box_h).expect("有字体时应量到墨迹");
                let dy = ink_center_dy(text, style, scale, box_h);
                assert_eq!(dy, correction.round() as i32);
                #[cfg(windows)]
                assert!(
                    dy == -1 || scale != 1.0 && dy <= 0,
                    "scale={scale} text={text} dy={dy} correction={correction}"
                );
                assert!(
                    (correction - dy as f32).abs() <= 0.5,
                    "scale={scale} correction={correction} dy={dy}"
                );
            }
            // 徽标数字与胶囊文案同一校正路径。
            let key_h = height_with_visual_pad(TextStyle::UiCaption, 0.30, scale);
            let key_dy = ink_center_dy("7", TextStyle::UiCaption, scale, key_h);
            #[cfg(windows)]
            assert!(key_dy.abs() <= 1, "scale={scale} key_dy={key_dy}");
            let pill_h = capsule_height(TextStyle::UiBodySemibold, scale);
            let pill_dy = ink_center_dy("已复制到剪贴板", TextStyle::UiBodySemibold, scale, pill_h);
            #[cfg(windows)]
            assert!(
                pill_dy == -1 || scale != 1.0 && pill_dy <= 0,
                "scale={scale} pill_dy={pill_dy}"
            );
            // 非 Windows 字体方向不定，只要求量得到且平移量合理。
            #[cfg(not(windows))]
            assert!(key_dy.abs() <= 2 && pill_dy.abs() <= 3);
        }
    }

    #[test]
    fn measure_ink_bounds_renders_offscreen() {
        // 圆形图标墨迹不占满盒四角，左右内缩为正。
        let ink = measure_ink_bounds(|surface, cx, cy, box_px| {
            surface.fill_circle(cx, cy, box_px * 0.35, INK_PROBE_COLOR);
        });
        assert!(ink.left > 0.1 && ink.right < 0.9, "{ink:?}");
        let (l, r) = icon_button_ink_margins(ink, 18.72, 32);
        assert!(l > 6.0 && (l - r).abs() < 1.0, "margins {l} {r}");
    }
}
